use super::*;

type CascadePreflightHandles = (
    Vec<crate::archive::PublicationLock>,
    Vec<crate::archive::CascadeTargetHandles>,
    Vec<crate::queue_store::CascadeManagedCopyHandles>,
    HeldOriginal,
);

impl ImportRuntime {
    pub(in crate::worker_ipc) fn retry_cascade_removal(
        &mut self,
        operation: whisper_core::ports::OperationIdentity,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let id = (operation.job_id, operation.generation);
        let result = (|| {
            self.ensure_cascade_process_guard()?;
            let mut plan = self.load_cascade_plan(operation)?;
            if !plan.source_bindings_captured {
                return self.block_cascade_plan(
                    plan,
                    "CascadeMigrationRequired: ce plan ancien ne prouve pas les snapshots source à retirer".into(),
                    events,
                );
            }
            if !matches!(
                plan.view.stage,
                whisper_core::ports::CascadeRemovalStage::InProgress
                    | whisper_core::ports::CascadeRemovalStage::Blocked
            ) || !plan.confirmed
            {
                return Err(
                    "Cette opération ne possède pas de confirmation durable reprenable".into(),
                );
            }
            if let Err(error) = self.revalidate_remaining_targets(&mut plan) {
                return self.block_cascade_plan(plan, error, events);
            }
            let root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
                "SourceProvenanceUnavailable: registre settings non configuré".to_owned()
            })?;
            let new_operation = reserve_operation_identity(root)?;
            plan.view.operation = new_operation;
            plan.view.stage = whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation;
            plan.view.can_resume = false;
            plan.view.reason = Some(
                "Portée restante revalidée ; confirmez explicitement avant de poursuivre le retrait.".into(),
            );
            plan.resume_confirmation = true;
            self.persist_cascade_plan(&plan)?;
            events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
            Ok(())
        })();
        result.map_err(|error| (id.0, id.1, error))
    }

    pub(super) fn revalidate_remaining_targets(
        &self,
        plan: &mut CascadePlan,
    ) -> Result<(), String> {
        if !plan.source_bindings_captured {
            return Err(
                "CascadeMigrationRequired: portée des snapshots source non attestée".into(),
            );
        }
        for target in plan.treatments.iter_mut().skip(plan.next_target) {
            let destination = target.treatment.destination.clone();
            crate::archive::ArchiveStore::verify_cascade_target(Path::new(&destination), target)?;
        }
        for target in plan.queued.iter().skip(plan.next_queue_target) {
            let entries = crate::queue_store::QueueStore::inspect_read_only(&target.destination)?;
            if entries.iter().any(|entry| {
                entry.request.job_id == target.job_id
                    && entry.request.generation == target.generation
                    && entry.status == whisper_core::ports::ImportQueueStatus::Running
            }) {
                return Err("Portée en cours d’utilisation : une transcription est active".into());
            }
        }
        if !plan.original_deleted {
            let path = plan
                .view
                .original_path
                .as_deref()
                .ok_or_else(|| "CascadeCorrupt: chemin de l’original absent".to_owned())?;
            match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    plan.original_deleted = true;
                    plan.view.original_present = false;
                    plan.view.original_will_be_removed = false;
                }
                Err(error) => {
                    return Err(format!("SourceUnavailable: revalider l’original: {error}"));
                }
                Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                    let expected = plan.source_file_identity.as_deref().ok_or_else(|| {
                        "CascadeCorrupt: identité de l’original absente".to_owned()
                    })?;
                    #[cfg(windows)]
                    {
                        let actual = crate::windows_file_identity::inspect(Path::new(path), false)?;
                        let actual_text = format!(
                            "{:016x}:{}",
                            actual.volume_serial,
                            hex_identity(&actual.file_id)
                        );
                        if actual_text != expected {
                            return Err("CleanupIdentityChanged: l’original a été remplacé depuis l’interruption".into());
                        }
                        let mut verified = crate::windows_file_identity::VerifiedFile::open(
                            Path::new(path),
                            false,
                        )?;
                        verified.verify(&actual)?;
                        if Some(verified.sha256()?) != plan.original_sha256 {
                            return Err(
                                "CleanupIdentityChanged: l’original a changé depuis l’interruption"
                                    .into(),
                            );
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = expected;
                        return Err("Unsupported: revalider l’original requiert Windows".into());
                    }
                }
                Ok(_) => {
                    return Err(
                        "CleanupIdentityChanged: l’original n’est plus un fichier régulier".into(),
                    );
                }
            }
        }
        update_cascade_progress(plan);
        self.persist_cascade_plan(plan)
    }

    pub(super) fn execute_cascade_plan(
        &mut self,
        mut plan: CascadePlan,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        let (publication_locks, mut held_targets, mut held_copies, mut held_original) =
            match self.preflight_cascade_plan(&mut plan) {
                Ok(handles) => handles,
                Err(error) => return self.block_cascade_plan(plan, error, events),
            };
        while plan.next_target < plan.treatments.len() {
            if let Err(error) = self.remove_current_treatment(&mut plan, &mut held_targets, events)
            {
                return self.block_cascade_plan(plan, error, events);
            }
        }
        // Archive targets are closed before queue compaction. In particular,
        // a verified handle on `transcriptions` opened without write sharing
        // would prevent Windows from atomically replacing queue.jsonl.
        crate::archive::ArchiveStore::release_cascade_ancestor_handles(&mut held_targets);
        while plan.next_queue_target < plan.queued.len() {
            if let Err(error) =
                self.remove_current_queued_treatment(&mut plan, &mut held_copies, events)
            {
                return self.block_cascade_plan(plan, error, events);
            }
        }
        while plan.next_source_binding < plan.source_bindings.len() {
            let binding = plan.source_bindings[plan.next_source_binding].clone();
            plan.source_binding_intent = true;
            self.persist_cascade_plan(&plan)?;
            if let Err(error) = self.release_source_binding_inner(
                binding.job_id,
                binding.generation,
                Path::new(&binding.destination),
            ) {
                return self.block_cascade_plan(plan, error, events);
            }
            plan.source_binding_intent = false;
            plan.next_source_binding += 1;
            self.persist_cascade_plan(&plan)?;
            events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        }
        if !plan.original_deleted {
            plan.original_delete_intent = true;
            self.persist_cascade_plan(&plan)?;
            if let Err(error) = delete_original_source(&plan, held_original.take()) {
                return self.block_cascade_plan(plan, error, events);
            }
            plan.original_deleted = true;
            plan.original_delete_intent = false;
            update_cascade_progress(&mut plan);
            self.persist_cascade_plan(&plan)?;
            events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        }
        drop((held_targets, held_copies, held_original.take()));
        if let Err(error) = verify_cascade_plan_absent(&plan) {
            return self.block_cascade_plan(plan, error, events);
        }
        if let (Some(root), Some(file_identity)) = (
            self.snapshot_registry_root.as_deref(),
            plan.source_file_identity.as_deref(),
        ) {
            crate::source_provenance::remove_identity_admissions(root, file_identity)?;
        }
        self.complete_cascade_plan(&mut plan)?;
        if let Some(root) = self.snapshot_registry_root.as_deref() {
            remove_cascade_plan_at(root, plan.journal_operation())?;
        }
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        drop(publication_locks);
        self.refresh_cascade_destinations(&plan, events);
        self.cascade_process_guard = None;
        Ok(())
    }

    fn preflight_cascade_plan(
        &self,
        plan: &mut CascadePlan,
    ) -> Result<CascadePreflightHandles, String> {
        let mut destinations = plan
            .treatments
            .iter()
            .map(|target| target.treatment.destination.clone())
            .collect::<std::collections::BTreeSet<_>>();
        destinations.extend(plan.queued.iter().map(|target| target.destination.clone()));
        let publication_locks = destinations
            .iter()
            .map(|destination| {
                crate::archive::ArchiveStore::lock_publications(Path::new(destination))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut held_copies = Vec::with_capacity(plan.queued.len());
        for target in &plan.queued {
            held_copies.push(
                crate::queue_store::QueueStore::preflight_managed_copy_for_cascade_locked(
                    Path::new(&target.destination),
                    target.job_id,
                    target.generation,
                )?,
            );
        }
        let mut held_targets = Vec::with_capacity(plan.treatments.len());
        for target in &mut plan.treatments {
            let destination = target.treatment.destination.clone();
            held_targets.push(crate::archive::ArchiveStore::preflight_cascade_target(
                Path::new(&destination),
                target,
            )?);
        }
        let held_original = preflight_original_source(plan)?;
        Ok((publication_locks, held_targets, held_copies, held_original))
    }

    fn remove_current_treatment(
        &self,
        plan: &mut CascadePlan,
        held_targets: &mut [crate::archive::CascadeTargetHandles],
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        let target_index = plan.next_target;
        for directories in [false, true] {
            for object_index in 0..plan.treatments[target_index].objects.len() {
                let object = &plan.treatments[target_index].objects[object_index];
                if !object.owned || object.removed || object.identity.is_directory != directories {
                    continue;
                }
                plan.treatments[target_index].objects[object_index].removal_intent = true;
                self.persist_cascade_plan(plan)?;
                let destination = plan.treatments[target_index].treatment.destination.clone();
                crate::archive::ArchiveStore::delete_cascade_object(
                    Path::new(&destination),
                    &mut plan.treatments[target_index],
                    object_index,
                    &mut held_targets[target_index],
                )?;
                self.persist_cascade_plan(plan)?;
                events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
            }
        }
        if plan.treatments[target_index]
            .container
            .as_ref()
            .is_some_and(|container| container.owned && !container.removed)
        {
            plan.treatments[target_index]
                .container
                .as_mut()
                .unwrap()
                .removal_intent = true;
            self.persist_cascade_plan(plan)?;
            let destination = plan.treatments[target_index].treatment.destination.clone();
            crate::archive::ArchiveStore::delete_cascade_container(
                Path::new(&destination),
                &mut plan.treatments[target_index],
                &mut held_targets[target_index],
            )?;
            self.persist_cascade_plan(plan)?;
            events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        }
        let target = &plan.treatments[target_index];
        let destination = target.treatment.destination.clone();
        let job_id = target.treatment.job_id;
        let generation = target.treatment.generation;
        let source_sha256 = target.source_sha256.clone();
        let root = Path::new(&destination);
        crate::archive::ArchiveStore::compact_cascade_publication_locked(
            root,
            job_id,
            generation,
            &source_sha256,
        )?;
        crate::archive::ArchiveStore::remove_history_treatment_metadata_locked(
            root,
            job_id,
            generation,
            &source_sha256,
        )?;
        plan.next_target += 1;
        update_cascade_progress(plan);
        self.persist_cascade_plan(plan)?;
        self.project_cascade_progress(plan, &destination, job_id, generation, events);
        Ok(())
    }

    fn remove_current_queued_treatment(
        &mut self,
        plan: &mut CascadePlan,
        held_copies: &mut [crate::queue_store::CascadeManagedCopyHandles],
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        self.persist_cascade_plan(plan)?;
        let target = plan.queued[plan.next_queue_target].clone();
        let destination = Path::new(&target.destination);
        plan.queue_remove_intent = true;
        self.persist_cascade_plan(plan)?;
        let entries = crate::queue_store::QueueStore::inspect_read_only(destination)?;
        if let Some(entry) = entries.iter().find(|entry| {
            entry.request.job_id == target.job_id && entry.request.generation == target.generation
        }) {
            if entry.status == whisper_core::ports::ImportQueueStatus::Running {
                return Err("Une transcription est devenue active pendant le retrait".into());
            }
            crate::queue_store::QueueStore::open(destination)?
                .remove(target.job_id, target.generation)?;
        }
        crate::queue_store::QueueStore::purge_managed_copy_for_cascade_locked(
            destination,
            target.job_id,
            target.generation,
            &mut held_copies[plan.next_queue_target],
        )?;
        crate::queue_store::QueueStore::verify_managed_copy_absent_for_cascade_locked(
            destination,
            target.job_id,
            target.generation,
        )?;
        crate::queue_store::QueueStore::compact_after_cascade_removal_locked(
            destination,
            target.job_id,
            target.generation,
        )?;
        plan.queue_remove_intent = false;
        plan.next_queue_target += 1;
        update_cascade_progress(plan);
        self.persist_cascade_plan(plan)?;
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        let entries = crate::queue_store::QueueStore::inspect_read_only(destination)?;
        events.push_back(ImportEvent::QueueForDestination {
            destination: target.destination,
            queue: entries,
        });
        Ok(())
    }

    fn complete_cascade_plan(&self, plan: &mut CascadePlan) -> Result<(), String> {
        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Complete;
        plan.view.completed_targets =
            plan.next_target + plan.next_queue_target + usize::from(plan.original_deleted);
        plan.view.remaining_targets = 0;
        plan.view.reason = Some(
            "Traitements retirés ; l’audio original a été effacé ou était déjà absent.".into(),
        );
        self.persist_cascade_plan(plan)?;
        if let Some(root) = self.snapshot_registry_root.as_deref() {
            crate::source_provenance::release_reservation(root, plan.journal_operation())?;
        }
        Ok(())
    }

    fn refresh_cascade_destinations(&self, plan: &CascadePlan, events: &mut VecDeque<ImportEvent>) {
        for destination in &plan.view.destinations {
            events.push_back(ImportEvent::HistoryForDestination {
                destination: destination.clone(),
                history: scan_archive_history_read_only(Path::new(destination)),
            });
        }
    }

    fn project_cascade_progress(
        &self,
        plan: &CascadePlan,
        destination: &str,
        job_id: JobId,
        generation: Generation,
        events: &mut VecDeque<ImportEvent>,
    ) {
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view.clone()));
        events.push_back(ImportEvent::HistoryTreatmentRemoved {
            destination: destination.to_owned(),
            job_id,
            generation,
        });
    }
    pub(super) fn block_cascade_plan(
        &self,
        mut plan: CascadePlan,
        reason: String,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
        plan.view.can_resume = plan.confirmed;
        plan.view.reason = Some(format!(
            "Retrait interrompu ; les cibles restantes sont conservées : {reason}"
        ));
        update_cascade_progress(&mut plan);
        self.persist_cascade_plan(&plan)?;
        if !plan.confirmed
            && let Some(root) = self.snapshot_registry_root.as_deref()
        {
            crate::source_provenance::release_reservation(root, plan.journal_operation())?;
        }
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
        Ok(())
    }

    pub(super) fn block_preview_plan(
        &self,
        mut plan: CascadePlan,
        reason: String,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
        plan.view.can_resume = false;
        plan.view.reason = Some(reason);
        self.persist_cascade_plan(&plan)?;
        if let Some(root) = self.snapshot_registry_root.as_deref() {
            crate::source_provenance::release_reservation(root, plan.journal_operation())?;
        }
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
        Ok(())
    }

    pub(super) fn persist_cascade_plan(&self, plan: &CascadePlan) -> Result<(), String> {
        let root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
            "SourceProvenanceUnavailable: registre settings non configuré".to_owned()
        })?;
        persist_cascade_plan_at(root, plan)
    }

    pub(super) fn load_cascade_plan(
        &self,
        operation: whisper_core::ports::OperationIdentity,
    ) -> Result<CascadePlan, String> {
        let root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
            "SourceProvenanceUnavailable: registre settings non configuré".to_owned()
        })?;
        let directory = root.join("cascade-removals");
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("CascadeUnavailable: lire les plans durables: {error}"))?;
        for entry in entries {
            let entry = entry
                .map_err(|error| format!("CascadeUnavailable: parcourir les plans: {error}"))?;
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("CascadeUnavailable: lire le plan durable: {error}"))?;
            let plan: CascadePlan = serde_json::from_slice(&bytes)
                .map_err(|error| format!("CascadeCorrupt: lire le plan durable: {error}"))?;
            if plan.view.operation == operation {
                super::recovery::validate_cascade_plan_path(&path, &plan)?;
                return Ok(plan);
            }
        }
        Err("CascadeUnavailable: opération de confirmation inconnue ou expirée".into())
    }
}

pub(super) fn verify_cascade_plan_absent(plan: &CascadePlan) -> Result<(), String> {
    if !plan.source_bindings_captured
        || plan.source_binding_intent
        || plan.next_source_binding != plan.source_bindings.len()
        || plan.queue_remove_intent
    {
        return Err(
            "CascadeRescanFailed: snapshots source encore présents ou leur portée est incertaine"
                .into(),
        );
    }
    let mut seen = std::collections::HashSet::new();
    for target in &plan.treatments {
        if let Some(container) = &target.container
            && container.owned
            && !container.removed
        {
            let path = Path::new(&target.treatment.destination).join(&container.relative_path);
            match std::fs::symlink_metadata(path) {
                Ok(_) => {
                    return Err("CascadeRescanFailed: conteneur ciblé toujours présent".into());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "CascadeRescanFailed: vérifier le conteneur ciblé: {error}"
                    ));
                }
            }
        }
        let identity = (
            target.treatment.destination.clone(),
            target.treatment.job_id,
            target.treatment.generation,
            target.source_sha256.clone(),
        );
        if !seen.insert(identity.clone()) {
            continue;
        }
        let destination = Path::new(&identity.0);
        if crate::archive::ArchiveStore::scan_read_only(destination)?
            .iter()
            .any(|entry| entry.job_id == identity.1 && entry.generation == identity.2)
        {
            return Err("CascadeRescanFailed: archive ciblée toujours présente".into());
        }
        if crate::archive::ArchiveStore::verify_history_treatment_metadata_absent(
            destination,
            identity.1,
            identity.2,
            &identity.3,
        )
        .is_err()
        {
            return Err(
                "CascadeRescanFailed: métadonnées du traitement toujours présentes ou illisibles"
                    .into(),
            );
        }
    }
    for target in &plan.queued {
        if crate::queue_store::QueueStore::inspect_read_only(Path::new(&target.destination))?
            .iter()
            .any(|entry| {
                entry.request.job_id == target.job_id
                    && entry.request.generation == target.generation
            })
        {
            return Err("CascadeRescanFailed: entrée de file toujours présente".into());
        }
    }
    Ok(())
}

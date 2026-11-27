use super::*;

pub(super) mod scope;
use scope::{source_path_matches, verify_destination_scope};

struct CascadeSourceScope {
    file_identity: String,
    original_path: String,
    original_sha256: Option<String>,
    original_present: bool,
    related: Vec<crate::source_provenance::SourceAdmission>,
}

type CapturedCascadeTargets = (
    Vec<crate::archive::CleanupTarget>,
    Vec<whisper_core::ports::TreatmentIdentity>,
);

pub(super) fn inspect_original_source(
    original_path: &str,
    expected_file_identity: &str,
) -> Result<(bool, Option<String>), String> {
    let current_identity = match std::fs::symlink_metadata(original_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            #[cfg(windows)]
            {
                let live = crate::windows_file_identity::inspect(Path::new(original_path), false)?;
                Some(format!(
                    "{:016x}:{}",
                    live.volume_serial,
                    hex_identity(&live.file_id)
                ))
            }
            #[cfg(not(windows))]
            {
                let _ = metadata;
                return Err(
                    "Portée incertaine : suppression par identité Windows indisponible".into(),
                );
            }
        }
        Ok(_) => {
            return Err(
                "Portée incertaine : le chemin audio ne désigne pas un fichier régulier".into(),
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(format!(
                "Portée incertaine : accès à l’audio refusé ({error})"
            ));
        }
    };
    if current_identity
        .as_deref()
        .is_some_and(|actual| actual != expected_file_identity)
    {
        return Err("Portée incertaine : l’audio a été remplacé au même chemin".into());
    }
    let sha256 = if current_identity.is_some() {
        #[cfg(windows)]
        {
            use crate::windows_file_identity::{VerifiedFile, inspect};
            let identity = inspect(Path::new(original_path), false)?;
            let identity_text = format!(
                "{:016x}:{}",
                identity.volume_serial,
                hex_identity(&identity.file_id)
            );
            if identity_text != expected_file_identity {
                return Err("Portée incertaine : FileId de l’audio divergent".into());
            }
            let mut verified = VerifiedFile::open(Path::new(original_path), false)?;
            verified.verify(&identity)?;
            Some(verified.sha256()?)
        }
        #[cfg(not(windows))]
        {
            return Err("Portée incertaine : SHA par handle Windows indisponible".into());
        }
    } else {
        None
    };
    Ok((current_identity.is_some(), sha256))
}

fn capture_cascade_targets(
    related: &[crate::source_provenance::SourceAdmission],
) -> Result<CapturedCascadeTargets, String> {
    let mut treatments = Vec::new();
    let mut queued = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in related {
        let treatment = whisper_core::ports::TreatmentIdentity {
            destination: item.destination.clone(),
            job_id: item.job_id,
            generation: item.generation,
        };
        if !seen.insert((item.destination.clone(), item.job_id, item.generation)) {
            return Err("Index de source incohérent : admission dupliquée".into());
        }
        let root = Path::new(&item.destination);
        let archive = crate::archive::ArchiveStore::scan_read_only(root)?;
        let archive_entry = archive.iter().find(|entry| {
            entry.job_id == item.job_id
                && entry.generation == item.generation
                && entry
                    .source_sha256
                    .eq_ignore_ascii_case(&item.source_sha256)
                && !entry.publication_recovery
        });
        let mut found_reference = false;
        if let Some(entry) = archive_entry.filter(|entry| entry.complete) {
            let candidate = whisper_core::ports::PublishedImport {
                job_id: entry.job_id,
                generation: entry.generation,
                source_sha256: entry.source_sha256.clone(),
                export_basename: entry.export_basename.clone(),
                active: true,
                success_ordinal: None,
                verified_present: true,
            };
            treatments.push(crate::archive::ArchiveStore::capture_cascade_target(
                root, &candidate,
            )?);
            found_reference = true;
        } else if let Some(entry) = archive_entry {
            treatments.push(
                crate::archive::ArchiveStore::capture_incomplete_cascade_target(root, entry)?,
            );
            found_reference = true;
        }
        let queue = crate::queue_store::QueueStore::inspect_read_only(root)?;
        if let Some(entry) = queue.iter().find(|entry| {
            entry.request.job_id == item.job_id && entry.request.generation == item.generation
        }) {
            if matches!(
                entry.status,
                whisper_core::ports::ImportQueueStatus::Running
                    | whisper_core::ports::ImportQueueStatus::Cancelling
            ) {
                return Err("Portée en cours d’utilisation : une transcription est active".into());
            }
            queued.push(treatment);
            found_reference = true;
        }
        if !found_reference {
            return Err(format!(
                "Portée incertaine : la référence job {:032x}, génération {} n’est ni publiée ni dans la file",
                item.job_id.0,
                item.generation.get()
            ));
        }
    }
    attach_cascade_container_proofs(&mut treatments)?;
    Ok((treatments, queued))
}

fn attach_cascade_container_proofs(
    treatments: &mut [crate::archive::CleanupTarget],
) -> Result<(), String> {
    let destinations = treatments
        .iter()
        .map(|target| target.treatment.destination.clone())
        .collect::<std::collections::BTreeSet<_>>();
    for destination in destinations {
        let indices = treatments
            .iter()
            .enumerate()
            .filter(|(_, target)| target.treatment.destination == destination)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let selected = indices
            .iter()
            .map(|index| treatments[*index].treatment.clone())
            .collect::<Vec<_>>();
        let mut scoped = indices
            .iter()
            .map(|index| treatments[*index].clone())
            .collect::<Vec<_>>();
        let catalog = crate::archive::ArchiveStore::scan_read_only(Path::new(&destination))?
            .into_iter()
            .filter(|entry| {
                !entry.publication_recovery
                    && entry.source_path.is_some()
                    && entry.source_sha256.len() == 64
            })
            .map(|entry| whisper_core::ports::PublishedImport {
                job_id: entry.job_id,
                generation: entry.generation,
                source_sha256: entry.source_sha256,
                export_basename: entry.export_basename,
                active: true,
                success_ordinal: None,
                verified_present: true,
            })
            .collect::<Vec<_>>();
        crate::archive::ArchiveStore::attach_cascade_container_proofs(
            Path::new(&destination),
            &catalog,
            &selected,
            &mut scoped,
        )?;
        for (index, target) in indices.into_iter().zip(scoped) {
            treatments[index] = target;
        }
    }
    Ok(())
}

impl ImportRuntime {
    pub(in crate::worker_ipc) fn prepare_cascade_removal(
        &mut self,
        request: whisper_core::ports::CascadeRemovalRequest,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let target = request.target.clone();
        match self.prepare_cascade_removal_inner(request, events) {
            Ok(()) => Ok(()),
            Err((_, _, reason)) => {
                events.push_back(ImportEvent::CascadeRemovalPreparationFailed { target, reason });
                Ok(())
            }
        }
    }

    fn prepare_cascade_removal_inner(
        &mut self,
        request: whisper_core::ports::CascadeRemovalRequest,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let target_id = (request.target.job_id, request.target.generation);
        self.ensure_cascade_process_guard()
            .map_err(|error| (target_id.0, target_id.1, error))?;
        let registry_root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
            (
                request.target.job_id,
                request.target.generation,
                "SourceProvenanceUnavailable: registre settings non configuré".to_owned(),
            )
        })?;
        if let Err(error) = ensure_no_pending_cascade_plan(registry_root) {
            return Err((request.target.job_id, request.target.generation, error));
        }
        let operation = match reserve_operation_identity(registry_root) {
            Ok(operation) => operation,
            Err(error) => return Err((request.target.job_id, request.target.generation, error)),
        };
        let identity = (operation.job_id, operation.generation);
        let plan = self
            .build_cascade_plan(request.clone(), operation)
            .unwrap_or_else(|reason| blocked_plan(request.clone(), operation, reason));
        if let Err(error) = self.persist_cascade_plan(&plan) {
            let _ = crate::source_provenance::release_reservation(registry_root, operation);
            return Err((identity.0, identity.1, error));
        }
        if plan.view.stage == whisper_core::ports::CascadeRemovalStage::Blocked {
            let _ = crate::source_provenance::release_reservation(registry_root, operation);
        }
        events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
        Ok(())
    }

    fn build_cascade_plan(
        &self,
        request: whisper_core::ports::CascadeRemovalRequest,
        operation: whisper_core::ports::OperationIdentity,
    ) -> Result<CascadePlan, String> {
        let registry_root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
            "Portée incertaine : index durable des sources indisponible".to_owned()
        })?;
        let scope = self.resolve_cascade_scope(registry_root, &request, operation)?;
        let destinations = scope
            .related
            .iter()
            .map(|item| item.destination.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let (treatments, queued) = capture_cascade_targets(&scope.related)?;
        let mut source_bindings = scope
            .related
            .iter()
            .map(|item| whisper_core::ports::TreatmentIdentity {
                destination: item.destination.clone(),
                job_id: item.job_id,
                generation: item.generation,
            })
            .collect::<Vec<_>>();
        source_bindings.sort_by(|left, right| {
            left.destination
                .cmp(&right.destination)
                .then(left.job_id.0.cmp(&right.job_id.0))
                .then(left.generation.cmp(&right.generation))
        });
        source_bindings.dedup();
        let view = whisper_core::ports::CascadeRemovalView {
            operation,
            stage: whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation,
            original_path: Some(scope.original_path),
            original_will_be_removed: scope.original_present,
            original_present: scope.original_present,
            treatment_count: treatments
                .iter()
                .map(|target| {
                    (
                        target.treatment.destination.clone(),
                        target.treatment.job_id,
                        target.treatment.generation,
                    )
                })
                .chain(queued.iter().map(|target| {
                    (target.destination.clone(), target.job_id, target.generation)
                }))
                .collect::<std::collections::HashSet<_>>()
                .len(),
            destinations,
            completed_targets: 0,
            remaining_targets: treatments.len()
                + queued.len()
                + usize::from(scope.original_present),
            can_resume: false,
            reason: (!scope.original_present).then(|| {
                "L’audio original est déjà absent ; seuls les traitements dont la portée est attestée seront retirés.".into()
            }),
        };
        Ok(CascadePlan {
            version: CASCADE_PLAN_VERSION,
            journal_operation: Some(operation),
            request,
            view,
            source_file_identity: Some(scope.file_identity),
            original_sha256: scope.original_sha256,
            treatments,
            queued,
            source_bindings,
            next_source_binding: 0,
            source_binding_intent: false,
            source_bindings_captured: true,
            next_target: 0,
            next_queue_target: 0,
            queue_remove_intent: false,
            confirmed: false,
            original_delete_intent: false,
            original_deleted: !scope.original_present,
            resume_confirmation: false,
        })
    }

    fn resolve_cascade_scope(
        &self,
        registry_root: &Path,
        request: &whisper_core::ports::CascadeRemovalRequest,
        operation: whisper_core::ports::OperationIdentity,
    ) -> Result<CascadeSourceScope, String> {
        if let Some(error) = &self.source_provenance_error {
            return Err(format!(
                "Portée incertaine : index source indisponible ({error})"
            ));
        }
        if !crate::source_provenance::profile_coverage_complete(registry_root)? {
            return Err(
                "Suppression bloquée : l’index ne garantit pas que tous les traitements de cet audio sont connus"
                    .into(),
            );
        }
        let admission = crate::source_provenance::admission_for_treatment(
            registry_root,
            &request.target.destination,
            request.target.job_id,
            request.target.generation,
            &request.expected_source_sha256,
        )?
        .ok_or_else(|| {
            "Portée incertaine : ce traitement ancien ne possède pas de preuve de source L6"
                .to_owned()
        })?;
        let file_identity = admission.file_identity.as_deref().ok_or_else(|| {
            "Portée incertaine : l’identité Windows de l’audio n’est pas attestée".to_owned()
        })?;
        crate::source_provenance::reserve_identity(registry_root, file_identity, operation)?;
        let (known_destinations, all_admissions) =
            crate::source_provenance::all_admissions(registry_root)?;
        let related =
            crate::source_provenance::admissions_for_identity(registry_root, file_identity)?;
        if related.is_empty()
            || related
                .iter()
                .any(|item| !known_destinations.contains(&item.destination))
        {
            return Err(
                "Portée incertaine : les références ou destinations ne sont pas toutes couvertes"
                    .into(),
            );
        }
        if related.iter().any(|item| item.source_file_sha256.is_none()) {
            return Err(
                "Portée incertaine : une admission ne distingue pas la preuve des octets source de l’empreinte logique du traitement".into(),
            );
        }
        crate::source_provenance::reserve_cascade_scope(
            registry_root,
            file_identity,
            &known_destinations,
            operation,
        )?;
        verify_destination_scope(&known_destinations, &all_admissions)?;
        if self.source_identity_is_active(file_identity) {
            return Err(
                "Portée en cours d’utilisation : une transcription ou capture liée est active"
                    .into(),
            );
        }
        let source_paths = related
            .iter()
            .map(|item| item.source_path.as_str())
            .collect::<std::collections::HashSet<_>>();
        if source_paths.len() != 1 {
            return Err(
                "Portée incertaine : plusieurs chemins désignent la même identité audio".into(),
            );
        }
        let original_path = admission.source_path;
        if request
            .source_path
            .as_deref()
            .is_some_and(|path| !source_path_matches(path, &original_path))
        {
            return Err("Portée incertaine : le chemin audio de la ligne a changé".into());
        }
        let (original_present, original_sha256) =
            inspect_original_source(&original_path, file_identity)?;
        if let Some(sha256) = &original_sha256 {
            if related
                .iter()
                .any(|item| item.source_file_sha256.as_deref() != Some(sha256.as_str()))
            {
                return Err(
                    "Portée incertaine : le fichier audio a changé depuis une admission attestée"
                        .into(),
                );
            }
        }
        Ok(CascadeSourceScope {
            file_identity: file_identity.to_owned(),
            original_path,
            original_sha256,
            original_present,
            related,
        })
    }

    fn source_identity_is_active(&self, file_identity: &str) -> bool {
        self.active.as_ref().is_some_and(|active| {
            self.source_bindings
                .get(&(active.job_id, active.generation.get()))
                .and_then(|binding| binding.original_file_identity())
                == Some(file_identity)
        }) || self.unified_sessions.keys().any(|session| {
            self.source_bindings
                .get(&(session.job_id, session.generation.get()))
                .and_then(|binding| binding.original_file_identity())
                == Some(file_identity)
        })
    }
    pub(in crate::worker_ipc) fn cancel_cascade_removal(
        &mut self,
        operation: whisper_core::ports::OperationIdentity,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let id = (operation.job_id, operation.generation);
        let result = (|| {
            self.ensure_cascade_process_guard()?;
            let mut plan = self.load_cascade_plan(operation)?;
            if plan.view.stage != whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
                && !(plan.view.stage == whisper_core::ports::CascadeRemovalStage::Blocked
                    && !plan.confirmed)
            {
                return Err("InvalidInput: cette suppression n’attend pas de confirmation".into());
            }
            if plan.resume_confirmation {
                plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
                plan.view.can_resume = true;
                plan.view.reason = Some(
                    "Reprise annulée ; les éléments déjà retirés restent retirés. La portée restante est conservée pour un nouvel aperçu.".into(),
                );
                plan.resume_confirmation = false;
                self.persist_cascade_plan(&plan)?;
                events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
                return Ok(());
            }
            plan.view.stage = whisper_core::ports::CascadeRemovalStage::Cancelled;
            plan.view.reason = Some("Suppression annulée ; aucun fichier n’a été effacé.".into());
            plan.treatments.clear();
            plan.queued.clear();
            self.persist_cascade_plan(&plan)?;
            if let Some(root) = self.snapshot_registry_root.as_deref() {
                let journal_operation = plan.journal_operation();
                crate::source_provenance::release_reservation(root, journal_operation)?;
                remove_cascade_plan_at(root, journal_operation)?;
            }
            self.cascade_process_guard = None;
            events.push_back(ImportEvent::CascadeRemovalUpdated(plan.view));
            Ok(())
        })();
        result.map_err(|error| (id.0, id.1, error))
    }

    pub(in crate::worker_ipc) fn confirm_cascade_removal(
        &mut self,
        operation: whisper_core::ports::OperationIdentity,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let id = (operation.job_id, operation.generation);
        let result = (|| {
            self.ensure_cascade_process_guard()?;
            let mut plan = self.load_cascade_plan(operation)?;
            if plan.view.stage != whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation {
                return Err("InvalidInput: cette suppression n’attend pas de confirmation".into());
            }
            if plan.resume_confirmation {
                if let Err(reason) = self.revalidate_remaining_targets(&mut plan) {
                    return self.block_cascade_plan(plan, reason, events);
                }
                plan.resume_confirmation = false;
                plan.view.stage = whisper_core::ports::CascadeRemovalStage::InProgress;
                plan.view.reason = None;
                plan.confirmed = true;
                self.persist_cascade_plan(&plan)?;
                return self.execute_cascade_plan(plan, events);
            }
            match self.build_cascade_plan(plan.request.clone(), operation) {
                Ok(current)
                    if current.source_file_identity == plan.source_file_identity
                        && original_source_scope_matches(&plan, &current)
                        && current.treatments == plan.treatments
                        && current.queued == plan.queued
                        && current.source_bindings == plan.source_bindings =>
                {
                    plan.view.original_present = current.view.original_present;
                    plan.view.original_will_be_removed = current.view.original_present;
                    if !current.view.original_present {
                        plan.view.reason = Some(
                            "L’audio original est déjà absent ; retrait des références attestées."
                                .into(),
                        );
                        plan.original_deleted = true;
                    }
                }
                Ok(_) => {
                    return self.block_preview_plan(
                        plan,
                        "La portée a changé depuis sa préparation ; aucune cible n’a été effacée."
                            .into(),
                        events,
                    );
                }
                Err(reason) => {
                    return self.block_preview_plan(
                        plan,
                        format!("Nouvelle vérification échouée avant tout effacement : {reason}"),
                        events,
                    );
                }
            }
            plan.view.stage = whisper_core::ports::CascadeRemovalStage::InProgress;
            plan.view.reason = None;
            plan.confirmed = true;
            self.persist_cascade_plan(&plan)?;
            self.execute_cascade_plan(plan, events)
        })();
        result.map_err(|error| (id.0, id.1, error))
    }
}

fn original_source_scope_matches(preview: &CascadePlan, current: &CascadePlan) -> bool {
    current.original_sha256 == preview.original_sha256
        || (preview.view.original_present
            && !current.view.original_present
            && preview.original_sha256.is_some()
            && current.original_sha256.is_none())
}

fn ensure_no_pending_cascade_plan(registry_root: &Path) -> Result<(), String> {
    let directory = registry_root.join("cascade-removals");
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: lire les plans cascade: {error}"
            ));
        }
    };
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("StorageUnavailable: lister les plans: {error}"))?;
        if entry
            .path()
            .extension()
            .and_then(|extension| extension.to_str())
            != Some("json")
        {
            continue;
        }
        let bytes = std::fs::read(entry.path())
            .map_err(|error| format!("StorageUnavailable: lire un plan: {error}"))?;
        let plan: CascadePlan = serde_json::from_slice(&bytes)
            .map_err(|error| format!("CascadeCorrupt: plan durable invalide: {error}"))?;
        if plan.view.stage == whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
            || plan.view.stage == whisper_core::ports::CascadeRemovalStage::InProgress
            || (plan.view.stage == whisper_core::ports::CascadeRemovalStage::Blocked
                && plan.confirmed
                && plan.view.can_resume)
        {
            return Err(
                "Busy: un retrait en cascade attend encore une confirmation ou une reprise".into(),
            );
        }
    }
    Ok(())
}

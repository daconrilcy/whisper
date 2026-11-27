use super::*;

type RecoveredPlans = (
    Vec<ImportEvent>,
    std::collections::HashSet<(JobId, Generation)>,
);

fn collect_recovered_plans(
    registry_root: &Path,
    entries: std::fs::ReadDir,
) -> Result<RecoveredPlans, String> {
    let mut active = Vec::new();
    let mut known = std::collections::HashSet::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| format!("StorageUnavailable: parcourir les plans cascade: {error}"))?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let (operation, event) = ImportRuntime::recover_cascade_plan(registry_root, &path)?;
        known.insert((operation.job_id, operation.generation));
        active.extend(event);
    }
    Ok((active, known))
}

fn release_orphan_reservations(
    registry_root: &Path,
    known: &std::collections::HashSet<(JobId, Generation)>,
) -> Result<(), String> {
    for operation in crate::source_provenance::reservations(registry_root)? {
        if !known.contains(&(operation.job_id, operation.generation)) {
            crate::source_provenance::release_reservation(registry_root, operation)?;
        }
    }
    Ok(())
}

pub(super) fn load_cascade_plan(path: &Path) -> Result<CascadePlan, String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("StorageUnavailable: inspecter un plan cascade: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("CascadeUnsafePath: un plan durable n’est pas un fichier régulier".into());
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("StorageUnavailable: lire un plan cascade: {error}"))?;
    let plan: CascadePlan = serde_json::from_slice(&bytes)
        .map_err(|error| format!("CascadeCorrupt: plan durable invalide: {error}"))?;
    validate_cascade_plan_path(path, &plan)?;
    Ok(plan)
}

pub(super) fn validate_cascade_plan_path(path: &Path, plan: &CascadePlan) -> Result<(), String> {
    let expected_name = format!(
        "{:032x}-{}.json",
        plan.journal_operation().job_id.0,
        plan.journal_operation().generation.get()
    );
    if plan.version != CASCADE_PLAN_VERSION
        || path.file_name().and_then(|name| name.to_str()) != Some(expected_name.as_str())
    {
        return Err("CascadeCorrupt: version ou identité du plan invalide".into());
    }
    Ok(())
}

fn abandon_unconfirmed_plan(registry_root: &Path, plan: &mut CascadePlan) -> Result<(), String> {
    plan.view.stage = whisper_core::ports::CascadeRemovalStage::Abandoned;
    plan.view.reason =
        Some("Confirmation abandonnée après fermeture ; aucun fichier n’a été effacé.".into());
    plan.treatments.clear();
    plan.queued.clear();
    persist_cascade_plan_at(registry_root, plan)?;
    remove_abandoned_plan(registry_root, plan.journal_operation())
}

fn remove_abandoned_plan(
    registry_root: &Path,
    operation: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    crate::source_provenance::release_reservation(registry_root, operation)?;
    remove_cascade_plan_at(registry_root, operation)
}

fn finish_completed_plan(registry_root: &Path, plan: &CascadePlan) -> Result<(), String> {
    if !plan.source_bindings_captured
        || plan.source_binding_intent
        || plan.next_source_binding != plan.source_bindings.len()
        || plan.queue_remove_intent
    {
        return Err(
            "CascadeRescanFailed: opération complète avec références source ou file en attente"
                .into(),
        );
    }
    if let Some(identity) = plan.source_file_identity.as_deref() {
        crate::source_provenance::remove_identity_admissions(registry_root, identity)?;
    }
    crate::source_provenance::release_reservation(registry_root, plan.journal_operation())
}

fn block_interrupted_plan(
    registry_root: &Path,
    plan: &mut CascadePlan,
) -> Result<Option<ImportEvent>, String> {
    plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
    plan.view.can_resume = plan.confirmed;
    plan.view.reason = Some(if plan.confirmed {
        "Application fermée pendant le retrait ; vérifiez les cibles restantes et reprenez explicitement.".into()
    } else {
        "Retrait interrompu avant confirmation ; aucune cible ne sera reprise.".into()
    });
    persist_cascade_plan_at(registry_root, plan)?;
    Ok(plan
        .confirmed
        .then(|| ImportEvent::CascadeRemovalUpdated(plan.view.clone())))
}

fn reconcile_interrupted_plan(plan: &mut CascadePlan) -> Result<(), String> {
    for target in plan.treatments.iter_mut().skip(plan.next_target) {
        let destination = target.treatment.destination.clone();
        crate::archive::ArchiveStore::verify_cascade_target(Path::new(&destination), target)?;
    }
    while let Some(target) = plan.queued.get(plan.next_queue_target) {
        let entries = crate::queue_store::QueueStore::inspect_read_only(&target.destination)?;
        let entry = entries.iter().find(|entry| {
            entry.request.job_id == target.job_id && entry.request.generation == target.generation
        });
        let Some(entry) = entry else {
            if !plan.queue_remove_intent {
                return Err(
                    "CleanupIdentityChanged: entrée de file absente sans intention durable de retrait"
                        .into(),
                );
            }
            break;
        };
        let expected_path =
            plan.request.source_path.as_deref().ok_or_else(|| {
                "CascadeCorrupt: chemin source absent du plan de reprise".to_owned()
            })?;
        let source_sha256 = entry.request.source_sha256.map(|sha| {
            sha.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        });
        if !super::admission::scope::source_path_matches(&entry.request.source_path, expected_path)
            || !source_sha256
                .as_deref()
                .is_some_and(|sha| sha.eq_ignore_ascii_case(&plan.request.expected_source_sha256))
        {
            return Err(
                "CleanupIdentityChanged: entrée de file remplacée depuis l’interruption".into(),
            );
        }
        if matches!(
            entry.status,
            whisper_core::ports::ImportQueueStatus::Running
                | whisper_core::ports::ImportQueueStatus::Cancelling
        ) {
            return Err("Portée en cours d’utilisation : une transcription est active".into());
        }
        break;
    }
    if plan.original_delete_intent {
        let path = plan
            .view
            .original_path
            .as_deref()
            .ok_or_else(|| "CascadeCorrupt: chemin de l’original absent".to_owned())?;
        let identity = plan
            .source_file_identity
            .as_deref()
            .ok_or_else(|| "CascadeCorrupt: identité de l’original absente".to_owned())?;
        let (present, sha256) = super::admission::inspect_original_source(path, identity)?;
        if present && sha256 != plan.original_sha256 {
            return Err("CleanupIdentityChanged: original modifié depuis l’interruption".into());
        }
        plan.original_deleted = !present;
        plan.original_delete_intent = false;
        plan.view.original_present = present;
        plan.view.original_will_be_removed = present;
    }
    update_cascade_progress(plan);
    Ok(())
}

impl ImportRuntime {
    pub(in crate::worker_ipc::runtime) fn recover_cascade_removal(
        registry_root: &Path,
    ) -> Result<Vec<ImportEvent>, String> {
        let _guard = super::acquire_cascade_process_guard(registry_root)?;
        Self::recover_cascade_removal_locked(registry_root)
    }

    pub(in crate::worker_ipc::runtime) fn recover_cascade_removal_locked(
        registry_root: &Path,
    ) -> Result<Vec<ImportEvent>, String> {
        let directory = registry_root.join("cascade-removals");
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(format!(
                    "StorageUnavailable: lire les plans cascade: {error}"
                ));
            }
        };
        let (active, known) = collect_recovered_plans(registry_root, entries)?;
        if active.len() > 1 {
            return Err(
                "CascadeConflict: plusieurs retraits durables attendent une reprise".into(),
            );
        }
        release_orphan_reservations(registry_root, &known)?;
        Ok(active)
    }

    fn recover_cascade_plan(
        registry_root: &Path,
        path: &Path,
    ) -> Result<(whisper_core::ports::OperationIdentity, Option<ImportEvent>), String> {
        let mut plan = load_cascade_plan(path)?;
        let journal_operation = plan.journal_operation();
        let event = match plan.view.stage {
            whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation => {
                if plan.resume_confirmation && plan.confirmed {
                    if let Err(error) = reconcile_interrupted_plan(&mut plan) {
                        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
                        plan.view.can_resume = false;
                        plan.view.reason = Some(format!(
                            "Aperçu de reprise invalide après redémarrage ; aucune cible restante n’a été touchée : {error}"
                        ));
                    } else {
                        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
                        plan.view.can_resume = true;
                        plan.view.reason = Some(
                            "Reprise interrompue avant confirmation ; vérifiez la portée restante et confirmez à nouveau.".into(),
                        );
                    }
                    plan.resume_confirmation = false;
                    persist_cascade_plan_at(registry_root, &plan)?;
                    Some(ImportEvent::CascadeRemovalUpdated(plan.view))
                } else {
                    abandon_unconfirmed_plan(registry_root, &mut plan)?;
                    None
                }
            }
            whisper_core::ports::CascadeRemovalStage::Cancelled
            | whisper_core::ports::CascadeRemovalStage::Abandoned => {
                remove_abandoned_plan(registry_root, journal_operation)?;
                None
            }
            whisper_core::ports::CascadeRemovalStage::Complete => {
                match super::execution::verify_cascade_plan_absent(&plan) {
                    Ok(()) => {
                        finish_completed_plan(registry_root, &plan)?;
                        remove_cascade_plan_at(registry_root, journal_operation)?;
                        None
                    }
                    Err(error) => {
                        plan.view.stage = whisper_core::ports::CascadeRemovalStage::Blocked;
                        plan.view.can_resume = false;
                        plan.view.reason = Some(format!(
                            "Vérification finale incomplète ; aucune suppression supplémentaire : {error}"
                        ));
                        persist_cascade_plan_at(registry_root, &plan)?;
                        Some(ImportEvent::CascadeRemovalUpdated(plan.view))
                    }
                }
            }
            whisper_core::ports::CascadeRemovalStage::InProgress => {
                if let Err(error) = reconcile_interrupted_plan(&mut plan) {
                    plan.view.can_resume = false;
                    plan.view.reason = Some(format!(
                        "Reprise bloquée ; aucune cible restante n’a été touchée : {error}"
                    ));
                    persist_cascade_plan_at(registry_root, &plan)?;
                    return Ok((
                        journal_operation,
                        Some(ImportEvent::CascadeRemovalUpdated(plan.view)),
                    ));
                }
                block_interrupted_plan(registry_root, &mut plan)?
            }
            whisper_core::ports::CascadeRemovalStage::Blocked
                if plan.confirmed && plan.view.can_resume =>
            {
                Some(ImportEvent::CascadeRemovalUpdated(plan.view))
            }
            _ => None,
        };
        Ok((journal_operation, event))
    }
}

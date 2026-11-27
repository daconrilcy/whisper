use super::*;

impl ImportRuntime {
    pub(super) fn recover_failed_resume(
        &mut self,
        previous: &ImportRequest,
        resumed: &ImportRequest,
        side_effects: ResumeSideEffects,
        events: &mut VecDeque<ImportEvent>,
        error: String,
    ) -> String {
        let error = match generation_resume_evidence(previous, resumed) {
            Ok(true) => return self.persist_recoverable_resume(previous, resumed, events, error),
            Ok(false) => error,
            Err(conflict) => format!("{error}; {conflict}"),
        };
        if !self.restore_interrupted_queue(previous, resumed, events) {
            return format!(
                "{error}; the queue changed concurrently, so resumed provenance was retained"
            );
        }
        let mut rollback_errors = Vec::new();
        let binding_restored = if side_effects.source_binding_transferred {
            match self.restore_resume_source_binding(previous, resumed) {
                Ok(()) => true,
                Err(rollback_error) => {
                    rollback_errors
                        .push(format!("source binding rollback failed: {rollback_error}"));
                    false
                }
            }
        } else {
            true
        };
        if binding_restored
            && side_effects.admission_added
            && let Some(registry_root) = self.snapshot_registry_root.as_deref()
            && let Some(source_sha256) = resumed.source_sha256
        {
            let source_sha256 = format_sha256(&source_sha256);
            if let Err(rollback_error) = crate::source_provenance::remove_treatment_admission(
                registry_root,
                &resumed.destination,
                resumed.job_id,
                resumed.generation,
                &source_sha256,
            ) {
                rollback_errors.push(format!(
                    "source admission rollback failed: {rollback_error}"
                ));
            }
        }
        append_rollback_errors(error, rollback_errors)
    }

    fn persist_recoverable_resume(
        &mut self,
        previous: &ImportRequest,
        resumed: &ImportRequest,
        events: &mut VecDeque<ImportEvent>,
        error: String,
    ) -> String {
        let queue_result =
            crate::queue_store::QueueStore::open(&resumed.destination).and_then(|mut queue| {
                let updated = queue.recover_interrupted_resume(
                    previous.job_id,
                    previous.generation,
                    resumed.clone(),
                )?;
                Ok(updated.map(|_| queue.entries()))
            });
        match queue_result {
            Ok(Some(queue)) => {
                events.push_back(ImportEvent::QueueForDestination {
                    destination: resumed.destination.clone(),
                    queue,
                });
                format!("{error}; resume was retained as an interrupted generation")
            }
            Ok(None) => format!("{error}; queue changed concurrently; resume state was retained"),
            Err(queue_error) => format!(
                "{error}; resume has durable effects but queue recovery failed: {queue_error}"
            ),
        }
    }

    fn restore_interrupted_queue(
        &mut self,
        previous: &ImportRequest,
        resumed: &ImportRequest,
        events: &mut VecDeque<ImportEvent>,
    ) -> bool {
        let queue_result =
            crate::queue_store::QueueStore::open(&previous.destination).and_then(|mut queue| {
                let restored = queue.refuse_interrupted_resume(
                    previous.job_id,
                    previous.generation,
                    resumed.generation,
                )?;
                Ok(restored.map(|_| queue.entries()))
            });
        match queue_result {
            Ok(Some(queue)) => {
                events.push_back(ImportEvent::QueueForDestination {
                    destination: previous.destination.clone(),
                    queue,
                });
                true
            }
            Ok(None) => false,
            Err(error) => {
                events.push_back(ImportEvent::Failed {
                    job_id: resumed.job_id,
                    generation: resumed.generation,
                    message: format!(
                        "could not restore interrupted queue after resume failure: {error}"
                    ),
                });
                false
            }
        }
    }
}

fn generation_resume_evidence(
    previous: &ImportRequest,
    request: &ImportRequest,
) -> Result<bool, String> {
    match crate::archive::ArchiveStore::verify_resume_generation(previous, request) {
        Ok(crate::archive::ResumeGenerationEvidence::Attested) => Ok(true),
        Ok(crate::archive::ResumeGenerationEvidence::Absent) => Ok(false),
        Err(error) => Err(format!(
            "N+1 checkpoint could not be verified; previous checkpoint restored: {error}"
        )),
    }
}

fn append_rollback_errors(error: String, rollback_errors: Vec<String>) -> String {
    if rollback_errors.is_empty() {
        error
    } else {
        format!("{error}; {}", rollback_errors.join("; "))
    }
}

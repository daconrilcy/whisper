use super::*;

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn submit_reprocess_history_treatment(
        &mut self,
        operation: crate::ports::ReprocessHistoryTreatment,
    ) -> Result<(), ApplicationError> {
        let identity = CommandIdentity {
            job_id: operation.request.job_id,
            generation: operation.request.generation,
        };
        if !self.history_operation_is_current(
            &operation.request.destination,
            operation.target.job_id,
            operation.target.generation,
            &operation.expected_source_sha256,
            operation.request.source_path.as_str(),
        ) || operation.target.destination != operation.request.destination
        {
            return Err(ApplicationError::InvalidCommand);
        }
        self.io
            .submit(ImportEffect::ReprocessHistoryTreatment(operation))
            .map_err(|error| self.fail(error))?;
        self.pending_enqueues.push(identity);
        self.pending_admission_acks.push(identity);
        self.view.pending_queue_intents.push((
            identity.job_id,
            identity.generation,
            crate::ports::ImportQueueIntent::Transcribe,
        ));
        self.view.message =
            Some("Vérification de la transcription choisie et retraitement en cours…".into());
        Ok(())
    }

    pub(super) fn submit_duplicate_history_audio(
        &mut self,
        operation: crate::ports::DuplicateHistoryAudio,
    ) -> Result<(), ApplicationError> {
        let identity = CommandIdentity {
            job_id: operation.request.job_id,
            generation: operation.request.generation,
        };
        if !self.history_operation_is_current(
            &operation.request.destination,
            operation.source_job_id,
            operation.source_generation,
            &operation.expected_source_sha256,
            &operation.source_path,
        ) || operation.request.source_path != operation.source_path
        {
            return Err(ApplicationError::InvalidCommand);
        }
        self.io
            .submit(ImportEffect::DuplicateHistoryAudio(operation))
            .map_err(|error| self.fail(error))?;
        self.pending_enqueues.push(identity);
        self.view.message = Some("Copie gérée de l’audio et ajout à la file en cours…".into());
        Ok(())
    }

    pub(super) fn submit_duplicate_import_confirmation(
        &mut self,
        prompt: Box<crate::ports::DuplicateImportPrompt>,
        choice: crate::ports::DuplicateImportChoice,
    ) -> Result<(), ApplicationError> {
        if self.active.is_some() && prompt.resume_from.is_some() {
            return Err(ApplicationError::InvalidCommand);
        }
        let identity = CommandIdentity {
            job_id: prompt.request.job_id,
            generation: prompt.request.generation,
        };
        if self.view.duplicate_import_prompt.as_ref() != Some(prompt.as_ref()) {
            return Err(ApplicationError::InvalidCommand);
        }
        let is_resume_confirmation = prompt.resume_from.is_some();
        let confirmed_request = prompt.request.clone();
        let intent = self.view.duplicate_import_intent;
        self.io
            .submit(ImportEffect::ConfirmDuplicateImport {
                prompt,
                choice,
                intent,
            })
            .map_err(|error| self.fail(error))?;
        self.finish_duplicate_import_confirmation(
            identity,
            is_resume_confirmation,
            confirmed_request,
        );
        Ok(())
    }

    fn finish_duplicate_import_confirmation(
        &mut self,
        identity: CommandIdentity,
        is_resume_confirmation: bool,
        confirmed_request: crate::ports::ImportRequest,
    ) {
        if is_resume_confirmation {
            self.request = Some(confirmed_request);
            self.active = Some(identity);
            self.stopping = None;
            self.next_sequence = 1;
            self.pending_persistence = 0;
            self.ended_at = None;
            self.max_segment_offset = 0;
            self.final_source_samples = None;
            self.view.active_job = Some((identity.job_id, JobState::Queued));
            self.view.active_generation = Some(identity.generation);
            self.view.progress = None;
        } else {
            self.pending_enqueues.push(identity);
        }
        self.view.duplicate_import_prompt = None;
        self.view.duplicate_import_intent = None;
        self.view.message = Some(if is_resume_confirmation {
            "Confirmation de reprise en cours…".into()
        } else {
            "Confirmation en cours…".into()
        });
    }
}

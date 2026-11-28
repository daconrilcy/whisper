use super::*;

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn handle_event(&mut self, event: ImportEvent) -> Result<(), ApplicationError> {
        let event_identity = event.identity();
        if matches!(
            &event,
            ImportEvent::UnifiedDocumentPage { .. }
                | ImportEvent::UnifiedAudioPartsPage { .. }
                | ImportEvent::UnifiedPublicationArtifacts { .. }
        ) {
            return self.handle_unified_capture_event(event);
        }
        if self.unified_captures.contains_key(&event_identity) {
            return self.handle_unified_capture_event(event);
        }
        self.track_parakeet_capture_event(&event);
        if let ImportEvent::DuplicateImportFound(prompt) = &event
            && let Some(identity) = self.automatic_final_identity
            && identity.job_id == prompt.request.job_id
            && identity.generation == prompt.request.generation
        {
            self.mark_automatic_final_failed(
                identity,
                "Import final automatique déjà présent ; aucune sortie n'a été écrasée".into(),
            );
            return Ok(());
        }
        if self.handle_queue_event(&event)? {
            return Ok(());
        }
        let (job_id, generation) = event.identity();
        let identity = CommandIdentity { job_id, generation };
        if matches!(
            &event,
            ImportEvent::Published { .. }
                | ImportEvent::Failed { .. }
                | ImportEvent::Stopped { .. }
        ) {
            self.gpu_candidates.remove(&(job_id, generation.get()));
        }
        self.invalidate_microphone_acquisition(&event, identity);
        if self.automatic_final_identity == Some(identity) && self.active != Some(identity) {
            return self.handle_automatic_final_event(event, identity);
        }
        let enqueue_failed = matches!(
            &event,
            ImportEvent::Failed { .. } if self.pending_enqueues.contains(&identity)
        );
        if self.active != Some(identity)
            && !(matches!(
                event,
                ImportEvent::Stopped { .. } | ImportEvent::Failed { .. }
            ) && self.stopping == Some(identity))
            && !enqueue_failed
        {
            return Ok(());
        }
        self.project_unified_import_event(&event, identity);
        if self.stopping == Some(identity)
            && self.request.is_some()
            && matches!(event, ImportEvent::Segment(_))
        {
            return Ok(());
        }
        self.route_active_event(event, identity)
    }

    fn route_active_event(
        &mut self,
        event: ImportEvent,
        identity: CommandIdentity,
    ) -> Result<(), ApplicationError> {
        match event {
            event @ (ImportEvent::MicrophoneGainApplied { .. }
            | ImportEvent::MicrophoneGainRejected { .. }
            | ImportEvent::MicrophoneTestStarted { .. }
            | ImportEvent::MicrophoneMeter(_)
            | ImportEvent::MicrophoneSpectrum(_)
            | ImportEvent::MicrophoneTestStopped { .. }) => {
                return self.handle_microphone_event(event, identity);
            }
            event @ (ImportEvent::DirectCaptureActive { .. }
            | ImportEvent::DirectConfirmed(_)
            | ImportEvent::DirectPublished { .. }
            | ImportEvent::Diagnostic { .. }
            | ImportEvent::LiveProvisional { .. }
            | ImportEvent::ParakeetLiveStarted { .. }
            | ImportEvent::ParakeetInferenceReady { .. }
            | ImportEvent::ParakeetHypothesis { .. }
            | ImportEvent::ParakeetConfirmed { .. }
            | ImportEvent::ParakeetUnresolved { .. }
            | ImportEvent::ParakeetResolved { .. }
            | ImportEvent::ParakeetCaptureProgress { .. }
            | ImportEvent::ParakeetInferenceUnavailable { .. }
            | ImportEvent::ParakeetAudioUnusable { .. }
            | ImportEvent::ParakeetCaptureStopped { .. }
            | ImportEvent::LiveCounters { .. }
            | ImportEvent::LiveFinalizing { .. }
            | ImportEvent::AwaitingCpuChoice { .. }
            | ImportEvent::LiveAttemptReset { .. }
            | ImportEvent::LiveAttemptStarting { .. }
            | ImportEvent::LiveRetryingOnCpu { .. }
            | ImportEvent::WindowFinished { .. }) => {
                return self.handle_live_event(event, identity);
            }
            ImportEvent::UnifiedDocumentPage { .. }
            | ImportEvent::UnifiedAudioPartsPage { .. }
            | ImportEvent::UnifiedPublicationArtifacts { .. } => {}
            ImportEvent::History(_)
            | ImportEvent::HistoryForDestination { .. }
            | ImportEvent::HistoryTreatmentRemoved { .. }
            | ImportEvent::HistoryScanCompleted { .. }
            | ImportEvent::CascadeRemovalUpdated(_)
            | ImportEvent::CascadeRemovalPreparationFailed { .. }
            | ImportEvent::HistoryDisplayNameUpdated { .. } => {
                unreachable!("non-lifecycle events are handled before job admission")
            }
            ImportEvent::Queue(_)
            | ImportEvent::QueueForDestination { .. }
            | ImportEvent::QueueAdmission { .. }
            | ImportEvent::DuplicateImportFound(_)
            | ImportEvent::SourceSnapshotRecoveryInspected(_)
            | ImportEvent::SourceSnapshotRecoveryCompleted { .. } => {
                unreachable!("queue/admission events are handled before job admission")
            }
            event @ (ImportEvent::ResumeCheckpoint { .. }
            | ImportEvent::Prepared(_)
            | ImportEvent::Ready { .. }
            | ImportEvent::Progress { .. }
            | ImportEvent::Segment(_)
            | ImportEvent::Persisted { .. }
            | ImportEvent::End { .. }
            | ImportEvent::Published { .. }
            | ImportEvent::Failed { .. }
            | ImportEvent::Stopped { .. }) => {
                return self.handle_import_event(event, identity);
            }
            // Handled before the job-identity gate above; it is a background
            // archive-history update and does not belong to an active import.
            ImportEvent::ReplacementCleanups(_) => return Ok(()),
        }
        Ok(())
    }
}

fn queue_failure_notice(message: &str, request_is_model_unbound: bool) -> String {
    match message.split_once(':').map(|(code, _)| code) {
        Some("ModelUnknown" | "ModelMissing") if request_is_model_unbound => {
            "Aucun moteur n’était associé à cette tentative. L’audio est conservé; choisissez un moteur puis relancez depuis l’historique.".into()
        }
        Some("ModelUnknown" | "ModelMissing" | "ModelNotQualified") => {
            "Le moteur choisi n’est pas disponible pour ce traitement. Vérifiez le moteur puis relancez depuis l’historique.".into()
        }
        Some("SourceChanged") => {
            "Le fichier audio a changé depuis l’envoi dans la file. Vérifiez la source avant de relancer.".into()
        }
        Some("StorageUnavailable") => {
            "Whisper n’a pas pu enregistrer l’avancement. Vérifiez l’espace disque et le dossier de sortie.".into()
        }
        Some("StorageUnsafePath") => {
            "Un fichier du traitement a changé ou ne peut plus être vérifié. Aucune suppression automatique n’a été effectuée.".into()
        }
        Some("WorkerUnavailable" | "WorkerStartFailed") => {
            "Le moteur n’a pas pu démarrer. Vérifiez sa disponibilité puis relancez le traitement.".into()
        }
        _ => "Le traitement a échoué. Le détail n’est pas disponible; le résultat déjà publié reste conservé.".into(),
    }
}

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn handle_import_terminal(
        &mut self,
        event: ImportEvent,
        identity: CommandIdentity,
    ) -> Result<(), ApplicationError> {
        if self.published_waiting_queue_ack == Some(identity)
            && !matches!(&event, ImportEvent::Published { .. })
        {
            if let ImportEvent::Failed { message, .. } = event {
                self.view.message = Some(format!(
                    "Résultat publié, mais la mise à jour durable de la file a échoué : {message}"
                ));
            }
            return Ok(());
        }
        let job_id = identity.job_id;
        let terminal_status = match &event {
            ImportEvent::Published { .. } => Some(crate::ports::ImportQueueStatus::Published),
            ImportEvent::Failed { .. } => Some(crate::ports::ImportQueueStatus::Failed),
            ImportEvent::Stopped { .. } => Some(crate::ports::ImportQueueStatus::Cancelled),
            _ => None,
        };
        let terminal_status_pending = self.active == Some(identity)
            && self.request.is_some()
            && self.automatic_final_identity != Some(identity)
            && self.view.queue.iter().any(|entry| {
                entry.request.job_id == identity.job_id
                    && entry.request.generation == identity.generation
            });
        if let Some(status) = terminal_status.filter(|_| self.active == Some(identity)) {
            if status == crate::ports::ImportQueueStatus::Published && terminal_status_pending {
                self.published_waiting_queue_ack = Some(identity);
            }
            self.persist_queue_terminal_status(identity, status)?;
        }
        if matches!(&event, ImportEvent::Published { .. })
            && self.automatic_final_identity == Some(identity)
        {
            return self.handle_automatic_final_published(identity);
        }
        match event {
            ImportEvent::Published { .. } => {
                self.view.active_job = Some((job_id, JobState::Complete));
                self.view.last_result = Some("Transcription publiée et vérifiée".into());
                self.view.message = None;
                if !terminal_status_pending {
                    self.active = None;
                    self.stopping = None;
                }
                self.view.provisional_text = None;
                self.view.provisional_sequence = None;
                self.view.provisional_range = None;
                self.view.provisional_captured_at_unix_ms = None;
                self.view.provisional_available_at_unix_ms = None;
            }
            ImportEvent::Failed { message, .. } => {
                if self.handle_import_failed(identity, message, terminal_status_pending)? {
                    return Ok(());
                }
            }
            ImportEvent::Stopped { .. } => {
                if self.automatic_final_identity == Some(identity) {
                    self.mark_automatic_final_failed(
                        identity,
                        "Import final automatique arrêté".into(),
                    );
                    self.schedule_next_queue_intent()?;
                    return Ok(());
                }
                self.view.active_job = Some((job_id, JobState::Cancelled));
                self.view.message =
                    Some("Arrêt confirmé ; la source et l’archive pending sont conservées.".into());
                if !terminal_status_pending {
                    self.active = None;
                    self.stopping = None;
                }
                self.ended_at = None;
                self.pending_persistence = 0;
            }
            _ => unreachable!("import event group already selected"),
        }
        if !terminal_status_pending {
            self.schedule_next_queue_intent()?;
        }
        Ok(())
    }

    fn handle_automatic_final_published(
        &mut self,
        identity: CommandIdentity,
    ) -> Result<(), ApplicationError> {
        self.schedule_automatic_final_history_refresh(identity)?;
        if let Some(final_view) = self.view.automatic_final_transcription.as_mut() {
            final_view.status = crate::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified;
            final_view.diagnostic = None;
        }
        self.view.active_job = Some((identity.job_id, JobState::Complete));
        self.view.last_result =
            Some("Transcription automatique finale produite — non vérifiée".into());
        if !self.view.message.as_deref().is_some_and(|message| {
            message.starts_with("Transcription publiée ; actualisation de l’historique")
        }) {
            self.view.message = Some(
                "Brouillon final automatique enregistré séparément ; texte non vérifié".into(),
            );
        }
        self.active = None;
        self.request = None;
        self.stopping = None;
        self.automatic_final_identity = None;
        self.automatic_final_state = None;
        self.start_next_automatic_final()?;
        self.schedule_next_queue_intent()?;
        Ok(())
    }

    fn handle_import_failed(
        &mut self,
        identity: CommandIdentity,
        message: String,
        terminal_status_pending: bool,
    ) -> Result<bool, ApplicationError> {
        if self.automatic_final_identity == Some(identity) {
            self.mark_automatic_final_failed(identity, message);
            self.schedule_next_queue_intent()?;
            return Ok(true);
        }
        if self.view.microphone_test_active {
            self.view.microphone_test_active = false;
            self.view.microphone_meter = None;
            self.view.microphone_source_identity = None;
            self.view.microphone_gain_db = 0;
            self.view.microphone_gain_revision = 0;
            self.view.active_generation = None;
            self.view.message = Some(format!("Test microphone arrêté : {message}"));
            self.active = None;
            self.request = None;
            self.stopping = None;
            self.direct_live = false;
            self.schedule_next_queue_intent()?;
            return Ok(true);
        }
        if self.direct_live {
            self.view.direct_capture_phase = Some(DirectCapturePhase::Failed);
            self.view.direct_engine_phase = Some(DirectEnginePhase::Failed);
        }
        if self.pending_enqueues.contains(&identity) {
            self.pending_enqueues.retain(|pending| *pending != identity);
            self.pending_admission_acks
                .retain(|pending| *pending != identity);
            self.view
                .pending_queue_intents
                .retain(|(job, generation, _)| {
                    *job != identity.job_id || *generation != identity.generation
                });
            if message.starts_with("SourceSnapshotCapacity:") {
                self.view.source_snapshot_recovery_available = true;
            }
            self.view.message = Some(message);
        } else if self.stopping == Some(identity) && self.request.is_some() {
            self.view.active_job = Some((identity.job_id, JobState::Cancelled));
            self.view.message = Some(format!("Arrêt confirmé; archive conservée ({message})."));
            if !terminal_status_pending {
                self.active = None;
                self.stopping = None;
            }
        } else {
            self.view.active_job = Some((identity.job_id, JobState::Recoverable));
            if self.view.queue.iter().any(|entry| {
                entry.request.job_id == identity.job_id
                    && entry.request.generation == identity.generation
            }) {
                self.remember_queue_failure(identity, &message);
            }
            self.view.message = Some(message);
            if !terminal_status_pending {
                self.active = None;
                self.stopping = None;
            }
            self.direct_live = false;
        }
        Ok(false)
    }

    fn remember_queue_failure(&mut self, identity: CommandIdentity, message: &str) {
        let request_is_model_unbound = self.view.queue.iter().any(|entry| {
            entry.request.job_id == identity.job_id
                && entry.request.generation == identity.generation
                && entry.request.is_model_unbound()
        });
        let notice = crate::application::QueueFailureNotice {
            job_id: identity.job_id,
            generation: identity.generation,
            message: queue_failure_notice(message, request_is_model_unbound),
        };
        self.view.recent_queue_failures.retain(|existing| {
            existing.job_id != identity.job_id || existing.generation != identity.generation
        });
        self.view.recent_queue_failures.push(notice);
        if self.view.recent_queue_failures.len() > 16 {
            self.view.recent_queue_failures.remove(0);
        }
    }

    fn persist_queue_terminal_status(
        &mut self,
        identity: CommandIdentity,
        status: crate::ports::ImportQueueStatus,
    ) -> Result<(), ApplicationError> {
        let Some(entry) = self.view.queue.iter().find(|entry| {
            entry.request.job_id == identity.job_id
                && entry.request.generation == identity.generation
        }) else {
            return Ok(());
        };
        self.io
            .submit(ImportEffect::SetQueueStatus {
                job_id: identity.job_id,
                generation: identity.generation,
                destination: entry.request.destination.clone(),
                status,
            })
            .map_err(|error| self.fail(error))
    }
}

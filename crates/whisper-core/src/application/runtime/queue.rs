use super::*;

mod history;
mod history_actions;
mod scheduling;

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn handle_queue_event(
        &mut self,
        event: &ImportEvent,
    ) -> Result<bool, ApplicationError> {
        match event {
            ImportEvent::History(_)
            | ImportEvent::HistoryForDestination { .. }
            | ImportEvent::HistoryTreatmentRemoved { .. }
            | ImportEvent::HistoryScanCompleted { .. }
            | ImportEvent::HistoryDisplayNameUpdated { .. }
            | ImportEvent::CascadeRemovalUpdated(_)
            | ImportEvent::CascadeRemovalPreparationFailed { .. }
            | ImportEvent::ReplacementCleanups(_)
            | ImportEvent::SourceSnapshotRecoveryInspected(_)
            | ImportEvent::SourceSnapshotRecoveryCompleted { .. } => {
                self.handle_history_event(event)
            }
            ImportEvent::Queue(_)
            | ImportEvent::QueueAdmission { .. }
            | ImportEvent::QueueForDestination { .. } => self.handle_queue_admission_event(event),
            ImportEvent::DuplicateImportFound(prompt) => {
                self.handle_duplicate_event(prompt);
                Ok(true)
            }
            ImportEvent::Failed { .. } => self.handle_queue_failure_event(event),
            _ => Ok(false),
        }
    }

    fn handle_queue_admission_event(
        &mut self,
        event: &ImportEvent,
    ) -> Result<bool, ApplicationError> {
        match event {
            ImportEvent::Queue(queue) => {
                self.view.queue_scan_pending = false;
                let acknowledged_terminal = self.acknowledge_terminal_queue_status(queue);
                let acknowledged_intent =
                    self.view
                        .pending_queue_intents
                        .iter()
                        .any(|(job_id, generation, intent)| {
                            !self.pending_admission_acks.contains(&CommandIdentity {
                                job_id: *job_id,
                                generation: *generation,
                            }) && queue.iter().any(|entry| {
                                entry.request.job_id == *job_id
                                    && entry.request.generation == *generation
                                    && entry.status == ImportQueueStatus::Waiting
                                    && entry.intent == Some(*intent)
                            })
                        });
                let acknowledged = self
                    .pending_enqueues
                    .iter()
                    .filter(|identity| {
                        !self.pending_admission_acks.contains(identity)
                            && queue.iter().any(|entry| {
                                entry.request.job_id == identity.job_id
                                    && entry.request.generation == identity.generation
                            })
                    })
                    .count();
                self.pending_enqueues.retain(|identity| {
                    self.pending_admission_acks.contains(identity)
                        || !queue.iter().any(|entry| {
                            entry.request.job_id == identity.job_id
                                && entry.request.generation == identity.generation
                        })
                });
                self.view
                    .pending_queue_intents
                    .retain(|(job_id, generation, _)| {
                        self.pending_admission_acks.contains(&CommandIdentity {
                            job_id: *job_id,
                            generation: *generation,
                        }) || !queue.iter().any(|entry| {
                            entry.request.job_id == *job_id
                                && entry.request.generation == *generation
                        })
                    });
                if acknowledged > 0 {
                    self.view.message = Some(format!(
                        "File durable mise à jour ({acknowledged} demande(s) confirmée(s))."
                    ));
                }
                self.view.queued_jobs = queue.len();
                self.view.queue = queue.clone();
                self.close_queue_removals.retain(|identity| {
                    queue.iter().any(|entry| {
                        entry.request.job_id == identity.job_id
                            && entry.request.generation == identity.generation
                            && entry.status == ImportQueueStatus::Waiting
                            && entry.intent.is_some()
                    })
                });
                self.drive_close_queue_removals()?;
                if acknowledged_intent || acknowledged_terminal {
                    self.schedule_next_queue_intent()?;
                }
                return Ok(true);
            }
            ImportEvent::QueueForDestination { destination, queue } => {
                if self
                    .queue_destination
                    .as_deref()
                    .is_some_and(|selected| history::same_destination(selected, destination))
                {
                    return self.handle_queue_admission_event(&ImportEvent::Queue(queue.clone()));
                }
                return Ok(true);
            }
            ImportEvent::QueueAdmission {
                submitted_job_id,
                submitted_generation,
                admitted_job_id,
                admitted_generation,
                queue,
            } => self.handle_queue_admission_ack(
                *submitted_job_id,
                *submitted_generation,
                *admitted_job_id,
                *admitted_generation,
                queue,
            ),
            _ => Ok(false),
        }
    }

    fn handle_queue_admission_ack(
        &mut self,
        submitted_job_id: crate::domain::JobId,
        submitted_generation: crate::domain::Generation,
        admitted_job_id: crate::domain::JobId,
        admitted_generation: crate::domain::Generation,
        queue: &Vec<crate::ports::ImportQueueEntry>,
    ) -> Result<bool, ApplicationError> {
        self.view.queue_scan_pending = false;
        let submitted = CommandIdentity {
            job_id: submitted_job_id,
            generation: submitted_generation,
        };
        let acknowledged = self.pending_enqueues.contains(&submitted);
        let submitted_intent = self
            .view
            .pending_queue_intents
            .iter()
            .find(|(job_id, generation, _)| {
                *job_id == submitted.job_id && *generation == submitted.generation
            })
            .map(|(_, _, intent)| *intent);
        let admitted = CommandIdentity {
            job_id: admitted_job_id,
            generation: admitted_generation,
        };
        let admitted_present = queue.iter().any(|entry| {
            entry.request.job_id == admitted.job_id
                && entry.request.generation == admitted.generation
        });
        let acknowledged = acknowledged && admitted_present;
        let acknowledged_intent = acknowledged
            && submitted_intent.is_some_and(|intent| {
                queue.iter().any(|entry| {
                    entry.request.job_id == admitted.job_id
                        && entry.request.generation == admitted.generation
                        && entry.status == ImportQueueStatus::Waiting
                        && entry.intent == Some(intent)
                })
            });
        if acknowledged {
            self.pending_enqueues
                .retain(|identity| *identity != submitted);
            self.pending_admission_acks
                .retain(|identity| *identity != submitted);
            self.view
                .pending_queue_intents
                .retain(|(job_id, generation, _)| {
                    *job_id != submitted.job_id || *generation != submitted.generation
                });
            self.view.message = Some(if submitted == admitted {
                "Demande ajoutée à la file durable.".into()
            } else {
                "Demande ajoutée à la file durable sous un nouvel identifiant disponible.".into()
            });
        }
        self.view.queued_jobs = queue.len();
        self.view.queue = queue.clone();
        self.close_queue_removals.retain(|identity| {
            queue.iter().any(|entry| {
                entry.request.job_id == identity.job_id
                    && entry.request.generation == identity.generation
                    && entry.status == ImportQueueStatus::Waiting
                    && entry.intent.is_some()
            })
        });
        self.drive_close_queue_removals()?;
        if acknowledged_intent {
            self.schedule_next_queue_intent()?;
        }
        Ok(true)
    }

    fn acknowledge_terminal_queue_status(
        &mut self,
        queue: &[crate::ports::ImportQueueEntry],
    ) -> bool {
        let Some(identity) = self.active else {
            return false;
        };
        let expected_statuses = match self.view.active_job {
            Some((job_id, crate::domain::JobState::Complete)) if job_id == identity.job_id => {
                &[crate::ports::ImportQueueStatus::Published][..]
            }
            Some((job_id, crate::domain::JobState::Recoverable)) if job_id == identity.job_id => {
                &[crate::ports::ImportQueueStatus::Failed][..]
            }
            Some((job_id, crate::domain::JobState::Cancelled)) if job_id == identity.job_id => &[
                crate::ports::ImportQueueStatus::Cancelled,
                crate::ports::ImportQueueStatus::Failed,
            ][..],
            _ => return false,
        };
        let acknowledged = queue.iter().any(|entry| {
            entry.request.job_id == identity.job_id
                && entry.request.generation == identity.generation
                && expected_statuses.contains(&entry.status)
        });
        if acknowledged {
            self.active = None;
            self.request = None;
            self.stopping = None;
            self.published_waiting_queue_ack = None;
        }
        acknowledged
    }

    fn handle_duplicate_event(&mut self, prompt: &crate::ports::DuplicateImportPrompt) {
        self.pending_enqueues.retain(|identity| {
            *identity
                != CommandIdentity {
                    job_id: prompt.request.job_id,
                    generation: prompt.request.generation,
                }
        });
        if prompt.resume_from.is_some() {
            self.active = None;
            self.request = None;
            self.stopping = None;
            self.view.active_job = None;
            self.view.active_generation = None;
            self.view.progress = None;
        }
        self.view.duplicate_import_prompt = Some(prompt.clone());
        self.view.duplicate_import_intent = self
            .view
            .pending_queue_intents
            .iter()
            .find(|(job_id, generation, _)| {
                *job_id == prompt.request.job_id && *generation == prompt.request.generation
            })
            .map(|(_, _, intent)| *intent);
        self.view.message = None;
    }

    fn handle_queue_failure_event(
        &mut self,
        event: &ImportEvent,
    ) -> Result<bool, ApplicationError> {
        match event {
            ImportEvent::Failed {
                job_id, message, ..
            } if *job_id == JobId(0) && self.view.queue_scan_pending => {
                self.view.queue_scan_pending = false;
                self.view.message = Some(format!("File durable indisponible : {message}"));
                return Ok(true);
            }
            ImportEvent::Failed {
                job_id,
                generation,
                message,
            } => {
                let identity = CommandIdentity {
                    job_id: *job_id,
                    generation: *generation,
                };
                if self.close_queue_removals.contains(&identity) {
                    self.close_queue_removals
                        .retain(|pending| *pending != identity);
                    self.view.message = Some(format!(
                        "Suspension de l’import {} impossible : {message}. L’intention est conservée.",
                        job_id.0
                    ));
                    self.update_close_ready();
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    pub(super) fn handle_queue_command(
        &mut self,
        command: AppCommand,
    ) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::ScanHistory { .. }
            | AppCommand::ScanQueue { .. }
            | AppCommand::SetHistoryDisplayName { .. }
            | AppCommand::InspectSourceSnapshotRecovery
            | AppCommand::ConfirmSourceSnapshotRecovery
            | AppCommand::CancelSourceSnapshotRecovery => self.handle_history_command(command),
            AppCommand::ResolveLivePublication { .. } | AppCommand::RemoveQueued { .. } => {
                self.handle_queue_removal_command(command)
            }
            AppCommand::PrepareCascadeRemoval { .. }
            | AppCommand::ConfirmCascadeRemoval { .. }
            | AppCommand::CancelCascadeRemoval { .. }
            | AppCommand::RetryCascadeRemoval { .. } => {
                self.handle_cascade_removal_command(command)
            }
            AppCommand::EnqueueImport { .. }
            | AppCommand::ReprocessHistoryTreatment { .. }
            | AppCommand::DuplicateHistoryAudio { .. }
            | AppCommand::ResolveDuplicateImport { .. } => self.handle_enqueue_command(command),
            AppCommand::CancelDuplicateImport
            | AppCommand::ResolveImportPublication { .. }
            | AppCommand::ResumeReplacementCleanup { .. } => {
                self.handle_queue_resolution_command(command)
            }
            _ => unreachable!("only queue commands are routed here"),
        }
    }

    fn handle_history_command(&mut self, command: AppCommand) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::ScanHistory { destination } => {
                let destination_changed = !self
                    .history_destination
                    .as_deref()
                    .is_some_and(|selected| history::same_destination(selected, &destination));
                self.submit_history_scan(&destination)
                    .map_err(|e| self.fail(e))?;
                if destination_changed {
                    self.view.history.clear();
                    self.view.replacement_cleanups.clear();
                }
                self.history_destination = Some(destination.clone());
                self.refresh_history_scan_state(&destination);
            }
            AppCommand::ScanQueue { destination } => {
                self.io
                    .submit(ImportEffect::ScanQueue {
                        destination: destination.clone(),
                    })
                    .map_err(|error| self.fail(error))?;
                if !self
                    .queue_destination
                    .as_deref()
                    .is_some_and(|selected| history::same_destination(selected, &destination))
                {
                    self.view.queue.clear();
                    self.view.queued_jobs = 0;
                }
                self.queue_destination = Some(destination);
                self.view.queue_scan_pending = true;
            }
            AppCommand::SetHistoryDisplayName {
                destination,
                job_id,
                generation,
                source_sha256,
                display_name,
            } => {
                if destination.trim().is_empty()
                    || display_name.trim().is_empty()
                    || !self
                        .history_destination
                        .as_deref()
                        .is_some_and(|selected| history::same_destination(selected, &destination))
                {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::SetHistoryDisplayName {
                        destination,
                        job_id,
                        generation,
                        source_sha256,
                        display_name,
                    })
                    .map_err(|error| self.fail(error))?;
                self.view.history_scan_pending = true;
            }
            AppCommand::InspectSourceSnapshotRecovery => {
                self.io
                    .submit(ImportEffect::InspectSourceSnapshotRecovery)
                    .map_err(|error| self.fail(error))?;
                self.view.source_snapshot_recovery = None;
            }
            AppCommand::ConfirmSourceSnapshotRecovery => {
                if self
                    .view
                    .source_snapshot_recovery
                    .as_ref()
                    .is_none_or(|candidates| {
                        !candidates.iter().any(|candidate| candidate.recoverable)
                    })
                {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::ConfirmSourceSnapshotRecovery)
                    .map_err(|error| self.fail(error))?;
                self.view.source_snapshot_recovery = None;
                self.view.message =
                    Some("Nouvelle vérification de sécurité avant récupération…".into());
            }
            AppCommand::CancelSourceSnapshotRecovery => {
                self.view.source_snapshot_recovery = None;
            }
            _ => unreachable!("queue command group already selected"),
        }
        Ok(self.view.clone())
    }

    fn handle_cascade_removal_command(
        &mut self,
        command: AppCommand,
    ) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::PrepareCascadeRemoval { request } => {
                if self.active.is_some()
                    || !self.history_destination.as_deref().is_some_and(|selected| {
                        history::same_destination(selected, &request.target.destination)
                    })
                    || !self.view.history.iter().any(|item| {
                        item.job_id == request.target.job_id
                            && item.generation == request.target.generation
                            && item
                                .source_sha256
                                .eq_ignore_ascii_case(&request.expected_source_sha256)
                    })
                {
                    return Err(ApplicationError::InvalidCommand);
                }
                let target = request.target.clone();
                self.io
                    .submit(ImportEffect::PrepareCascadeRemoval(*request))
                    .map_err(|error| self.fail(error))?;
                self.view.cascade_removal = None;
                self.view.cascade_removal_prepare_target = Some(target);
                self.view.cascade_removal_prepare_error = None;
                self.view.message = Some(
                    "Vérification de la portée et préparation durable de la suppression…".into(),
                );
            }
            AppCommand::ConfirmCascadeRemoval { operation } => {
                if self.view.cascade_removal.as_ref().is_none_or(|view| {
                    view.operation != operation
                        || view.stage != crate::ports::CascadeRemovalStage::AwaitingConfirmation
                }) {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::ConfirmCascadeRemoval(operation))
                    .map_err(|error| self.fail(error))?;
            }
            AppCommand::CancelCascadeRemoval { operation } => {
                if self.view.cascade_removal.as_ref().is_none_or(|view| {
                    view.operation != operation
                        || (view.stage != crate::ports::CascadeRemovalStage::AwaitingConfirmation
                            && !(view.stage == crate::ports::CascadeRemovalStage::Blocked
                                && !view.can_resume))
                }) {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::CancelCascadeRemoval(operation))
                    .map_err(|error| self.fail(error))?;
            }
            AppCommand::RetryCascadeRemoval { operation } => {
                if self.view.cascade_removal.as_ref().is_none_or(|view| {
                    view.operation != operation
                        || !matches!(
                            view.stage,
                            crate::ports::CascadeRemovalStage::Blocked
                                | crate::ports::CascadeRemovalStage::InProgress
                        )
                        || !view.can_resume
                }) {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::RetryCascadeRemoval(operation))
                    .map_err(|error| self.fail(error))?;
            }
            _ => unreachable!("cascade command group already selected"),
        }
        Ok(self.view.clone())
    }

    fn handle_queue_removal_command(
        &mut self,
        command: AppCommand,
    ) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::ResolveLivePublication { request } => {
                if self.active.is_some() || request.destination.trim().is_empty() {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::ResolveLivePublication(request))
                    .map_err(|error| self.fail(error))?;
                self.view.history_scan_pending = true;
                self.view.message = Some(
                    "Vérification du passage récupérable et résolution explicite en cours…".into(),
                );
            }
            AppCommand::RemoveQueued { job_id, generation } => {
                self.io
                    .submit(ImportEffect::RemoveQueued {
                        job_id,
                        generation,
                        destination: self
                            .view
                            .queue
                            .iter()
                            .find(|item| {
                                item.request.job_id == job_id
                                    && item.request.generation == generation
                            })
                            .map(|item| item.request.destination.clone())
                            .ok_or(ApplicationError::InvalidCommand)?,
                    })
                    .map_err(|e| self.fail(e))?;
                if self.view.close_requested {
                    let identity = CommandIdentity { job_id, generation };
                    if !self.close_queue_removals.contains(&identity) {
                        self.close_queue_removals.push(identity);
                    }
                }
            }
            _ => unreachable!("queue command group already selected"),
        }
        Ok(self.view.clone())
    }

    fn handle_enqueue_command(&mut self, command: AppCommand) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::EnqueueImport { request } => {
                let identity = CommandIdentity {
                    job_id: request.job_id,
                    generation: request.generation,
                };
                self.io
                    .submit(ImportEffect::Enqueue(request))
                    .map_err(|e| self.fail(e))?;
                self.pending_enqueues.push(identity);
                self.view.message =
                    Some("Vérification de la source et ajout à la file durable en cours…".into());
            }
            AppCommand::ReprocessHistoryTreatment { operation } => {
                self.submit_reprocess_history_treatment(*operation)?;
            }
            AppCommand::DuplicateHistoryAudio { operation } => {
                self.submit_duplicate_history_audio(*operation)?;
            }
            AppCommand::ResolveDuplicateImport { prompt, choice } => {
                self.submit_duplicate_import_confirmation(prompt, choice)?;
            }
            _ => unreachable!("queue command group already selected"),
        }
        Ok(self.view.clone())
    }

    fn history_operation_is_current(
        &self,
        destination: &str,
        job_id: crate::domain::JobId,
        generation: crate::domain::Generation,
        source_sha256: &str,
        source_path: &str,
    ) -> bool {
        self.history_destination
            .as_deref()
            .is_some_and(|selected| history::same_destination(selected, destination))
            && self.view.history.iter().any(|item| {
                item.complete
                    && item.job_id == job_id
                    && item.generation == generation
                    && item.source_sha256.eq_ignore_ascii_case(source_sha256)
                    && item.source_path.as_deref() == Some(source_path)
            })
    }

    fn handle_queue_resolution_command(
        &mut self,
        command: AppCommand,
    ) -> Result<AppView, ApplicationError> {
        match command {
            AppCommand::CancelDuplicateImport => {
                if let Some(prompt) = self.view.duplicate_import_prompt.clone() {
                    self.io
                        .submit(ImportEffect::ReleaseSourceBinding {
                            job_id: prompt.request.job_id,
                            generation: prompt.request.generation,
                            destination: prompt.request.destination.clone(),
                        })
                        .map_err(|error| self.fail(error))?;
                    self.view.duplicate_import_prompt = None;
                    self.view.duplicate_import_intent = None;
                }
                self.view.message = Some("Nouvelle transcription annulée.".into());
            }
            AppCommand::ResolveImportPublication {
                destination,
                job_id,
                generation,
            } => {
                if self.active.is_some() || destination.trim().is_empty() {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::ResolveImportPublication {
                        destination,
                        job_id,
                        generation,
                    })
                    .map_err(|error| self.fail(error))?;
                self.view.history_scan_pending = true;
                self.view.message =
                    Some("Vérification et récupération de la publication interrompue…".into());
            }
            AppCommand::ResumeReplacementCleanup {
                destination,
                cleanup_id,
            } => {
                if self.active.is_some() || destination.trim().is_empty() || cleanup_id.is_empty() {
                    return Err(ApplicationError::InvalidCommand);
                }
                self.io
                    .submit(ImportEffect::ResumeReplacementCleanup {
                        destination,
                        cleanup_id,
                    })
                    .map_err(|error| self.fail(error))?;
                self.view.message =
                    Some("Vérification des éléments restants et reprise demandée…".into());
            }
            _ => unreachable!("queue command group already selected"),
        }
        Ok(self.view.clone())
    }

    pub(super) fn schedule_next_queue_intent(&mut self) -> Result<(), ApplicationError> {
        self.schedule_next_queue_intent_impl()
    }
}

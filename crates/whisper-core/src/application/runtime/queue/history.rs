use super::super::*;

pub(super) fn same_destination(left: &str, right: &str) -> bool {
    normalize_windows_destination(left) == normalize_windows_destination(right)
}

fn normalize_windows_destination(path: &str) -> String {
    let path = path.replace('/', "\\");
    let unc_prefix = "\\\\?\\UNC\\";
    let path = if path
        .get(..unc_prefix.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(unc_prefix))
    {
        let unc = &path[unc_prefix.len()..];
        format!("\\\\{unc}")
    } else {
        path.strip_prefix("\\\\?\\").unwrap_or(&path).to_owned()
    };
    let bytes = path.as_bytes();
    let is_drive_path =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if !is_drive_path && !path.starts_with("\\\\") {
        return path;
    }
    let mut normalized = path;
    if is_drive_path {
        let drive = char::from(normalized.as_bytes()[0].to_ascii_uppercase());
        normalized.replace_range(..1, &drive.to_string());
    }
    if normalized.len() > 3 || !is_drive_path {
        normalized.trim_end_matches('\\').to_owned()
    } else {
        normalized
    }
}

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn handle_history_event(
        &mut self,
        event: &ImportEvent,
    ) -> Result<bool, ApplicationError> {
        if self.handle_cascade_removal_history_event(event) {
            return Ok(true);
        }
        match event {
            ImportEvent::History(history) => {
                if let Some(destination) = self.history_scan_order.pop_front() {
                    self.settle_history_scan_count(&destination);
                    if self
                        .history_destination
                        .as_deref()
                        .is_some_and(|selected| same_destination(selected, &destination))
                    {
                        self.view.history = history.clone();
                    }
                    self.refresh_history_scan_state(&destination);
                } else if self.history_scan_order.is_empty()
                    && self.pending_history_refresh_retry.is_empty()
                    && self.history_scans_in_flight.is_empty()
                {
                    self.view.history = history.clone();
                    self.view.history_scan_pending = false;
                    self.view.history_refresh_work_pending = false;
                }
                return Ok(true);
            }
            ImportEvent::HistoryForDestination {
                destination,
                history,
            } => {
                if self
                    .history_destination
                    .as_deref()
                    .is_some_and(|selected| same_destination(selected, destination))
                {
                    self.view.history = history.clone();
                }
                return Ok(true);
            }
            ImportEvent::HistoryTreatmentRemoved {
                destination,
                job_id,
                generation,
            } => {
                if self
                    .history_destination
                    .as_deref()
                    .is_some_and(|selected| same_destination(selected, destination))
                {
                    self.view
                        .history
                        .retain(|row| row.job_id != *job_id || row.generation != *generation);
                }
                return Ok(true);
            }
            ImportEvent::HistoryScanCompleted {
                destination,
                history,
            } => {
                self.history_scan_settled(destination);
                if self
                    .history_destination
                    .as_deref()
                    .is_some_and(|selected| same_destination(selected, destination))
                {
                    self.view.history = history.clone();
                }
                return Ok(true);
            }
            ImportEvent::HistoryDisplayNameUpdated {
                destination,
                job_id,
                generation,
                source_sha256,
                display_name,
                result,
            } => {
                self.apply_history_display_name_result(
                    destination,
                    *job_id,
                    *generation,
                    source_sha256,
                    display_name,
                    result,
                );
                return Ok(true);
            }
            ImportEvent::ReplacementCleanups(cleanups) => {
                self.view.replacement_cleanups = cleanups.clone();
                return Ok(true);
            }
            ImportEvent::SourceSnapshotRecoveryInspected(_)
            | ImportEvent::SourceSnapshotRecoveryCompleted { .. } => {
                return Ok(self.handle_source_snapshot_event(event));
            }
            _ => {}
        }
        Ok(false)
    }

    fn handle_cascade_removal_history_event(&mut self, event: &ImportEvent) -> bool {
        match event {
            ImportEvent::CascadeRemovalUpdated(view) => {
                self.view.cascade_removal = Some(view.clone());
                self.view.cascade_removal_prepare_target = None;
                self.view.cascade_removal_prepare_error = None;
                self.view.message = view.reason.clone().or_else(|| {
                    Some(match view.stage {
                        crate::ports::CascadeRemovalStage::AwaitingConfirmation => {
                            "Portée de suppression vérifiée ; confirmation requise.".into()
                        }
                        crate::ports::CascadeRemovalStage::InProgress => {
                            "Suppression en cascade en cours.".into()
                        }
                        crate::ports::CascadeRemovalStage::Complete => {
                            "Suppression en cascade terminée.".into()
                        }
                        crate::ports::CascadeRemovalStage::Cancelled => {
                            "Suppression en cascade annulée ; aucun fichier n’a été effacé.".into()
                        }
                        crate::ports::CascadeRemovalStage::Abandoned => {
                            "Confirmation abandonnée ; aucun fichier n’a été effacé.".into()
                        }
                        crate::ports::CascadeRemovalStage::Blocked => {
                            "Suppression bloquée avant tout effacement.".into()
                        }
                    })
                });
                true
            }
            ImportEvent::CascadeRemovalPreparationFailed { target, reason } => {
                if self.view.cascade_removal_prepare_target.as_ref() == Some(target) {
                    self.view.cascade_removal_prepare_target = None;
                    self.view.cascade_removal_prepare_error = Some(reason.clone());
                    self.view.message = Some(format!(
                        "Préparation de la suppression impossible ; aucun fichier n’a été effacé : {reason}"
                    ));
                }
                true
            }
            _ => false,
        }
    }

    pub(in crate::application::runtime) fn history_scan_submitted(&mut self, destination: &str) {
        let count = self
            .history_scans_in_flight
            .entry(destination.to_owned())
            .or_default();
        *count = count.saturating_add(1);
        self.history_scan_order.push_back(destination.to_owned());
        self.refresh_history_scan_state(destination);
    }

    pub(in crate::application::runtime) fn submit_history_scan(
        &mut self,
        destination: &str,
    ) -> Result<(), crate::ports::PortError> {
        self.io.submit(ImportEffect::ScanHistory {
            destination: destination.to_owned(),
        })?;
        self.history_scan_submitted(destination);
        Ok(())
    }

    pub(in crate::application::runtime) fn history_scan_settled(&mut self, destination: &str) {
        let submitted_destination = self
            .history_scan_order
            .iter()
            .position(|submitted| same_destination(submitted, destination))
            .and_then(|position| self.history_scan_order.remove(position));
        self.settle_history_scan_count(submitted_destination.as_deref().unwrap_or(destination));
        self.refresh_history_scan_state(destination);
    }

    fn settle_history_scan_count(&mut self, destination: &str) {
        let key = self
            .history_scans_in_flight
            .keys()
            .find(|pending| same_destination(pending, destination))
            .cloned();
        if let Some(key) = key
            && let Some(count) = self.history_scans_in_flight.get_mut(&key)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.history_scans_in_flight.remove(&key);
            }
        }
    }

    pub(in crate::application::runtime) fn refresh_history_scan_state(
        &mut self,
        destination: &str,
    ) {
        self.view.history_refresh_work_pending = !self.history_scans_in_flight.is_empty()
            || !self.pending_history_refresh_retry.is_empty();
        if self
            .history_destination
            .as_deref()
            .is_some_and(|selected| same_destination(selected, destination))
        {
            self.view.history_scan_pending = self
                .history_scans_in_flight
                .iter()
                .find(|(pending, _)| same_destination(pending, destination))
                .map(|(_, count)| count)
                .is_some_and(|count| *count > 0)
                || self
                    .pending_history_refresh_retry
                    .iter()
                    .any(|pending| same_destination(pending, destination));
        }
    }

    fn handle_source_snapshot_event(&mut self, event: &ImportEvent) -> bool {
        match event {
            ImportEvent::SourceSnapshotRecoveryInspected(candidates) => {
                self.view.source_snapshot_recovery =
                    (!candidates.is_empty()).then(|| candidates.clone());
                self.view.message = Some(if candidates.is_empty() {
                    "Inspection terminée : aucune copie audio retenue récupérable.".into()
                } else {
                    "Inspection terminée : vérifiez les copies conservées avant toute récupération."
                        .into()
                });
            }
            ImportEvent::SourceSnapshotRecoveryCompleted {
                freed,
                candidates,
                error,
            } => {
                self.view.source_snapshot_recovery = None;
                self.view.source_snapshot_recovery_available = false;
                self.view.message = Some(source_snapshot_completion_message(
                    *freed, candidates, error,
                ));
            }
            _ => return false,
        }
        true
    }

    fn apply_history_display_name_result(
        &mut self,
        destination: &str,
        job_id: JobId,
        generation: Generation,
        source_sha256: &str,
        display_name: &str,
        result: &Result<(), String>,
    ) {
        let current_destination = self
            .history_destination
            .as_deref()
            .is_some_and(|selected| same_destination(selected, destination));
        if let Err(error) = result {
            let message = format!("Nom d’affichage non enregistré : {error}");
            self.view.message = Some(match self.view.message.take() {
                Some(previous) => format!("{previous} · {message}"),
                None => message.clone(),
            });
            if current_destination
                && let Some(item) = self.view.history.iter_mut().find(|item| {
                    item.job_id == job_id
                        && item.generation == generation
                        && item.source_sha256.eq_ignore_ascii_case(source_sha256)
                })
            {
                item.diagnostic = Some(match item.diagnostic.take() {
                    Some(previous) => format!("{previous} · {message}"),
                    None => message,
                });
            }
            if current_destination {
                self.view.history_scan_pending = false;
            }
            return;
        }
        if !current_destination {
            return;
        }
        if let Some(item) = self.view.history.iter_mut().find(|item| {
            item.job_id == job_id
                && item.generation == generation
                && item.source_sha256.eq_ignore_ascii_case(source_sha256)
        }) {
            item.display_name = Some(display_name.to_owned());
            self.view.history_scan_pending = false;
        } else {
            self.view.history_scan_pending = false;
            self.view.message = Some(
                "Le traitement a changé pendant l’enregistrement du nom; actualisez l’historique."
                    .into(),
            );
        }
    }
}

fn source_snapshot_completion_message(
    freed: usize,
    candidates: &[crate::ports::SourceSnapshotRecoveryCandidate],
    error: &Option<String>,
) -> String {
    let mut message = if let Some(error) = error {
        format!("La récupération a échoué : {error}")
    } else if freed > 0 {
        format!("{freed} copie(s) audio retenue(s) récupérée(s). Vous pouvez relancer l’import.")
    } else if candidates.is_empty() {
        "Aucune copie audio retenue récupérable.".into()
    } else {
        "Aucune copie sûre n’a été libérée.".into()
    };
    append_protected_snapshots(&mut message, candidates);
    message
}

fn append_protected_snapshots(
    message: &mut String,
    candidates: &[crate::ports::SourceSnapshotRecoveryCandidate],
) {
    let protected_count = candidates
        .iter()
        .filter(|candidate| !candidate.recoverable)
        .count();
    let protected = candidates
        .iter()
        .filter(|candidate| !candidate.recoverable)
        .take(4)
        .map(|candidate| {
            candidate.reason.as_deref().map_or_else(
                || {
                    format!(
                        "Job {:032x}/génération {} : protégé",
                        candidate.job_id.0,
                        candidate.generation.get()
                    )
                },
                |reason| {
                    format!(
                        "Job {:032x}/génération {} : {reason}",
                        candidate.job_id.0,
                        candidate.generation.get()
                    )
                },
            )
        })
        .collect::<Vec<_>>();
    if protected.is_empty() {
        return;
    }
    message.push_str(" Copies protégées conservées : ");
    message.push_str(&protected.join(" ; "));
    let omitted = protected_count.saturating_sub(protected.len());
    if omitted > 0 {
        message.push_str(&format!(" ; et {omitted} autre(s) copie(s) protégée(s)"));
    }
}

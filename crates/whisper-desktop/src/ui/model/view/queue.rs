use super::*;

#[cfg(test)]
#[path = "queue/tests.rs"]
mod tests;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn queue_ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        #[cfg(test)]
        self.test_ui.queue_process_button_rects.clear();
        #[cfg(test)]
        self.test_ui.queue_cancel_button_rects.clear();
        if self.view.queue.is_empty() {
            ui.horizontal(|ui| {
                ui.strong("File d’import");
                egui::Frame::new()
                    .fill(ViewPalette::for_mode(ui.visuals().dark_mode).history_row)
                    .corner_radius(egui::CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| ui.label("0 élément"));
            });
            return;
        }
        ui.heading(format!(
            "File d’import · {} élément(s)",
            self.view.queue.len()
        ));
        let queued = self.view.queue.clone();
        for entry in queued {
            self.queue_entry_ui(ui, entry, busy);
        }
    }

    fn queue_entry_ui(
        &mut self,
        ui: &mut egui::Ui,
        entry: whisper_core::ports::ImportQueueEntry,
        busy: bool,
    ) {
        let identity = (entry.request.job_id, entry.request.generation);
        ui.horizontal(|ui| {
            ui.label(format!("{} —", queue_status_label(&entry)));
            if entry.status == whisper_core::ports::ImportQueueStatus::Imported {
                let source_path = entry.request.source_path.as_str();
                let source_name = queue_source_name(source_path);
                if ui.link(source_name).clicked() {
                    self.path_notice = super::history::open_file_parent(
                        self.folder_opener.as_deref(),
                        source_path,
                    )
                    .err();
                }
            } else {
                ui.label(queue_source_name(&entry.request.source_path));
            }
            self.queue_process_ui(ui, &entry, identity, busy);
            self.queue_resume_ui(ui, &entry, identity, busy);
            self.queue_cancel_ui(ui, &entry);
        });
        if self.resume_confirmation == Some(identity) {
            ui.label(
                "Le calcul repart du début et vérifie chaque segment déjà confirmé avant de continuer.",
            );
        }
        if entry.status == whisper_core::ports::ImportQueueStatus::Failed {
            let detail = queue_failure_for(&self.view.recent_queue_failures, identity)
                .or_else(|| queue_status_detail(&entry));
            if let Some(detail) = detail {
                ui.small(detail);
            }
        } else if let Some(detail) = queue_status_detail(&entry) {
            ui.small(detail);
        }
    }

    fn queue_process_ui(
        &mut self,
        ui: &mut egui::Ui,
        entry: &whisper_core::ports::ImportQueueEntry,
        identity: (whisper_core::JobId, whisper_core::Generation),
        busy: bool,
    ) {
        if !matches!(
            entry.status,
            whisper_core::ports::ImportQueueStatus::Queued
                | whisper_core::ports::ImportQueueStatus::AwaitingChoice
                | whisper_core::ports::ImportQueueStatus::Imported
        ) {
            return;
        }
        let identity_pending =
            self.view
                .pending_queue_intents
                .iter()
                .any(|(job_id, generation, intent)| {
                    *job_id == identity.0
                        && *generation == identity.1
                        && *intent == whisper_core::ports::ImportQueueIntent::Transcribe
                });
        let can_confirm_while_busy = entry.status
            == whisper_core::ports::ImportQueueStatus::Imported
            && !self.view.close_requested
            && !identity_pending;
        let process = ui.add_enabled(
            !busy || can_confirm_while_busy,
            egui::Button::new("Traiter"),
        );
        #[cfg(test)]
        self.test_ui
            .queue_process_button_rects
            .push((identity.0, process.rect, process.enabled()));
        if process.clicked() {
            if !busy {
                self.active_identity = Some(identity);
            }
            if let Some(request) =
                crate::ui::model::controller::queued_request_for_processing(self, &entry.request)
            {
                self.dispatch(AppCommand::ProcessQueued { request });
            }
        }
    }

    fn queue_resume_ui(
        &mut self,
        ui: &mut egui::Ui,
        entry: &whisper_core::ports::ImportQueueEntry,
        identity: (whisper_core::JobId, whisper_core::Generation),
        busy: bool,
    ) {
        if entry.status != whisper_core::ports::ImportQueueStatus::Interrupted {
            return;
        }
        if self.resume_confirmation == Some(identity) {
            if ui
                .add_enabled(!busy, egui::Button::new("Confirmer la reprise"))
                .clicked()
            {
                self.active_identity = Some((
                    entry.request.job_id,
                    entry
                        .request
                        .generation
                        .next()
                        .unwrap_or(entry.request.generation),
                ));
                self.resume_confirmation = None;
                self.dispatch(AppCommand::ResumeInterrupted {
                    request: entry.request.clone(),
                });
            }
            if ui.button("Annuler").clicked() {
                self.resume_confirmation = None;
            }
        } else if ui
            .add_enabled(!busy, egui::Button::new("Reprendre…"))
            .clicked()
        {
            self.resume_confirmation = Some(identity);
        }
    }

    fn queue_cancel_ui(
        &mut self,
        ui: &mut egui::Ui,
        entry: &whisper_core::ports::ImportQueueEntry,
    ) {
        let identity = (entry.request.job_id, entry.request.generation);
        let retry_release = self.failed_queue_removals.contains(&identity);
        if !queue_cancel_enabled(entry.status, retry_release) {
            return;
        }
        let cancel = ui.button(queue_cancel_label(entry.status, retry_release));
        #[cfg(test)]
        if entry.status == whisper_core::ports::ImportQueueStatus::Interrupted {
            self.test_ui.interrupted_queue_cancel_rect = Some(cancel.rect);
        }
        #[cfg(test)]
        if entry.status == whisper_core::ports::ImportQueueStatus::Failed {
            self.test_ui
                .queue_cancel_button_rects
                .push((entry.request.job_id, cancel.rect));
        }
        if cancel.clicked() {
            let succeeded = self.dispatch(AppCommand::RemoveQueued {
                job_id: entry.request.job_id,
                generation: entry.request.generation,
            });
            if succeeded {
                self.failed_queue_removals.remove(&identity);
            } else {
                self.failed_queue_removals.insert(identity);
            }
        }
    }
}

fn queue_cancel_enabled(
    status: whisper_core::ports::ImportQueueStatus,
    retry_release: bool,
) -> bool {
    matches!(
        status,
        whisper_core::ports::ImportQueueStatus::Queued
            | whisper_core::ports::ImportQueueStatus::AwaitingChoice
            | whisper_core::ports::ImportQueueStatus::Imported
            | whisper_core::ports::ImportQueueStatus::Waiting
            | whisper_core::ports::ImportQueueStatus::Interrupted
            | whisper_core::ports::ImportQueueStatus::Failed
    ) || (status == whisper_core::ports::ImportQueueStatus::Cancelled && retry_release)
}

fn queue_cancel_label(
    status: whisper_core::ports::ImportQueueStatus,
    retry_release: bool,
) -> &'static str {
    if status == whisper_core::ports::ImportQueueStatus::Failed {
        "Retirer l’échec"
    } else if status == whisper_core::ports::ImportQueueStatus::Cancelled && retry_release {
        "Finaliser le retrait"
    } else {
        "Annuler"
    }
}

fn queue_failure_for(
    notices: &[whisper_core::application::QueueFailureNotice],
    identity: (whisper_core::JobId, whisper_core::Generation),
) -> Option<&str> {
    notices
        .iter()
        .find(|notice| notice.job_id == identity.0 && notice.generation == identity.1)
        .map(|notice| notice.message.as_str())
}

fn queue_status_label(entry: &whisper_core::ports::ImportQueueEntry) -> &'static str {
    use whisper_core::ports::ImportQueueStatus as Status;
    match entry.status {
        Status::Queued | Status::AwaitingChoice | Status::Imported
            if entry.request.is_model_unbound() =>
        {
            "Audio prêt — choisissez un moteur"
        }
        Status::Queued | Status::AwaitingChoice | Status::Imported => "Audio prêt à traiter",
        Status::Waiting if entry.request.is_model_unbound() => "En attente — moteur à choisir",
        Status::Waiting => "Moteur choisi — en attente dans la file",
        Status::Running => "Transcription en cours",
        Status::Cancelling => "Arrêt en cours",
        Status::Published => "Transcription publiée",
        Status::Cancelled => "Traitement annulé",
        Status::Failed => "Échec — aucun résultat publié pour cette tentative",
        Status::Interrupted => "Interrompue — reprise à vérifier",
    }
}

fn queue_status_detail(entry: &whisper_core::ports::ImportQueueEntry) -> Option<&'static str> {
    use whisper_core::ports::ImportQueueStatus as Status;
    match entry.status {
        Status::Failed => Some(
            "Le détail de cette ancienne erreur n’est pas conservé. Les transcriptions déjà publiées restent dans l’historique.",
        ),
        Status::Interrupted => Some(
            "Cette tentative ne redémarre pas automatiquement. « Reprendre… » vérifie les données sauvegardées. Pour créer un nouveau retraitement, annulez cette ligne puis choisissez « Retraiter » dans l’historique; le résultat déjà publié reste conservé.",
        ),
        _ => None,
    }
}

fn queue_source_name(source_path: &str) -> &str {
    std::path::Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(source_path)
}

#[cfg(test)]
fn queue_failure_detail(message: &str, request_is_model_unbound: bool) -> Option<&'static str> {
    if request_is_model_unbound
        && (message.starts_with("ModelUnknown:") || message.starts_with("ModelMissing:"))
    {
        return Some(
            "Aucun moteur n’était associé à cette tentative. L’audio est conservé; créez une nouvelle copie depuis l’historique pour réessayer.",
        );
    }
    match message.split_once(':').map(|(code, _)| code) {
        Some("SourceChanged") => Some(
            "Le fichier audio ne correspond plus à celui de la demande. Vérifiez la source dans l’historique avant de relancer.",
        ),
        Some("ModelUnknown" | "ModelMissing" | "ModelNotQualified") => Some(
            "Le moteur choisi n’est plus disponible pour ce traitement. Vérifiez le moteur puis créez un nouvel essai depuis l’historique.",
        ),
        Some("StorageUnavailable") => Some(
            "Whisper n’a pas pu enregistrer l’avancement. Vérifiez l’espace disque et le dossier de sortie.",
        ),
        Some("StorageUnsafePath") => Some(
            "Un fichier de traitement a changé ou ne peut plus être vérifié. Aucune suppression automatique n’a été effectuée.",
        ),
        _ => None,
    }
}

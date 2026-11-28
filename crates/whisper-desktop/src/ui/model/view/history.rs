use super::super::HistoryOpenTarget;
#[cfg(test)]
use super::super::history_open::{open_audio_file, open_results_directory};
use super::*;

#[cfg(test)]
#[path = "../../tests/history_links.rs"]
mod history_links;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn history_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        destination: String,
        destination_scan_pending: bool,
    ) {
        if destination_scan_pending {
            if self.dispatch(AppCommand::ScanHistory {
                destination: destination.clone(),
            }) {
                self.scanned_destination = Some(destination.clone());
            }
        }
        if self.queue_scanned_destination.as_deref() != Some(destination.as_str())
            && self.dispatch(AppCommand::ScanQueue {
                destination: destination.clone(),
            })
        {
            self.queue_scanned_destination = Some(destination.clone());
        }
        let destination_ready = !destination_scan_pending
            && !self.view.history_scan_pending
            && !self.view.queue_scan_pending
            && self.scanned_destination.as_deref() == Some(destination.as_str())
            && self.queue_scanned_destination.as_deref() == Some(destination.as_str());
        ui.horizontal(|ui| {
            ui.heading("Historique récent");
            if self.view.queue.is_empty() {
                egui::Frame::new()
                    .fill(ViewPalette::for_mode(ui.visuals().dark_mode).history_row)
                    .corner_radius(egui::CornerRadius::same(9))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| ui.label("File d’import · 0 élément"));
            }
        });
        self.replacement_cleanup_ui(ui, busy || !destination_ready, &destination);
        self.cascade_removal_dialog(ui.ctx());
        self.history_entries_ui(ui, busy, destination_scan_pending, destination);
    }

    fn replacement_cleanup_ui(&mut self, ui: &mut egui::Ui, busy: bool, destination: &str) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        if self.cascade_dialog_dismissed
            && self.view.cascade_removal.as_ref().is_some_and(|view| {
                matches!(
                    view.stage,
                    whisper_core::ports::CascadeRemovalStage::Blocked
                        | whisper_core::ports::CascadeRemovalStage::Cancelled
                        | whisper_core::ports::CascadeRemovalStage::Abandoned
                        | whisper_core::ports::CascadeRemovalStage::Complete
                )
            })
            && ui.button("Afficher l’état du retrait en cascade").clicked()
        {
            self.cascade_dialog_dismissed = false;
        }
        for cleanup in self.view.replacement_cleanups.clone() {
            if cleanup.successor.destination.trim() != destination.trim() {
                continue;
            }
            ui.group(|ui| {
                ui.label(format!(
                    "Le nouveau traitement job {:032x}, génération {} est publié. Des anciens éléments restent à vérifier ou à retirer.",
                    cleanup.successor.job_id.0,
                    cleanup.successor.generation.get(),
                ));
                for path in &cleanup.remaining {
                    ui.label(path);
                }
                for path in &cleanup.preserved {
                    ui.label(format!("Conservé car sa propriété n'est pas vérifiée : {path}"));
                }
                if let Some(error) = &cleanup.last_error {
                    ui.colored_label(palette.warning, format!("Nettoyage interrompu : {error}"));
                }
                if cleanup.cleanup_id != "unavailable"
                    && !busy
                    && !cleanup.remaining.is_empty()
                    && ui.button("Reprendre le retrait des anciens traitements").clicked()
                {
                    self.dispatch(AppCommand::ResumeReplacementCleanup {
                        destination: destination.to_owned(),
                        cleanup_id: cleanup.cleanup_id.clone(),
                    });
                }
            });
        }
    }

    fn history_entries_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        destination_scan_pending: bool,
        destination: String,
    ) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        let destination_ready = !busy
            && !destination_scan_pending
            && !self.view.history_scan_pending
            && !self.view.queue_scan_pending
            && self.scanned_destination.as_deref() == Some(destination.as_str())
            && self.queue_scanned_destination.as_deref() == Some(destination.as_str());
        if self.view.history.is_empty() {
            ui.label("Aucune transcription publiée dans ce dossier.");
        }
        let history = self.view.history.clone();
        for item in history {
            self.history_entry_ui(ui, busy, destination_ready, &destination, item, palette);
        }
    }

    fn history_entry_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        destination_ready: bool,
        destination: &str,
        item: whisper_core::application::ArchiveHistoryItem,
        palette: ViewPalette,
    ) {
        let dark = ui.visuals().dark_mode;
        let state = if item.complete {
            (
                "Publiée",
                palette.success,
                if dark {
                    egui::Color32::from_rgb(0, 76, 63)
                } else {
                    egui::Color32::from_rgb(223, 244, 236)
                },
            )
        } else {
            (
                "Récupérable",
                palette.warning,
                if dark {
                    egui::Color32::from_rgb(105, 72, 24)
                } else {
                    egui::Color32::from_rgb(255, 239, 211)
                },
            )
        };
        let row_width = ui.available_width();
        let row = egui::Frame::new()
            .fill(palette.history_row)
            .corner_radius(egui::CornerRadius::same(9))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_min_width((row_width - 20.0).max(1.0));
                ui.horizontal(|ui| {
                    self.history_display_name_ui(
                        ui,
                        &item,
                        destination,
                        row_width,
                        destination_ready && item.complete && valid_history_identity(&item),
                    );
                    egui::Frame::new()
                        .fill(state.2)
                        .corner_radius(egui::CornerRadius::same(9))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| ui.colored_label(state.1, state.0));
                    self.history_entry_actions_ui(
                        ui,
                        &item,
                        destination,
                        destination_ready && item.complete,
                    );
                });
                if let Some(preview) = item.first_sentence_preview.as_deref() {
                    ui.add(egui::Label::new(preview).truncate());
                }
                self.history_entry_details_ui(
                    ui,
                    busy || !destination_ready,
                    destination,
                    item,
                    palette,
                );
            });
        ui.painter().hline(
            row.response.rect.x_range(),
            row.response.rect.bottom(),
            egui::Stroke::new(1.0, palette.border),
        );
    }

    fn history_display_name_ui(
        &mut self,
        ui: &mut egui::Ui,
        item: &whisper_core::application::ArchiveHistoryItem,
        destination: &str,
        row_width: f32,
        enabled: bool,
    ) {
        let derived_name = item.source_path.as_deref().map(history_file_name);
        let default_name = item
            .display_name
            .as_deref()
            .or(derived_name.as_deref())
            .unwrap_or("Transcription");
        let id = ui.make_persistent_id((
            "history-display-name",
            destination,
            item.job_id,
            item.generation,
            item.source_sha256.as_str(),
        ));
        let mut draft = ui
            .ctx()
            .data_mut(|data| data.get_temp::<String>(id))
            .unwrap_or_else(|| default_name.to_owned());
        let response = ui.add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                [row_width * 0.30, 30.0],
                egui::TextEdit::singleline(&mut draft).hint_text(default_name),
            )
        });
        if response.inner.changed() {
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, draft.clone()));
        }
        if ui
            .add_enabled(enabled, egui::Button::new("Enregistrer"))
            .clicked()
        {
            if draft.trim().is_empty() {
                self.path_notice = Some("Le nom d’affichage ne peut pas être vide.".into());
                return;
            }
            ui.ctx().data_mut(|data| data.remove::<String>(id));
            self.dispatch(AppCommand::SetHistoryDisplayName {
                destination: destination.to_owned(),
                job_id: item.job_id,
                generation: item.generation,
                source_sha256: item.source_sha256.clone(),
                display_name: draft.trim().to_owned(),
            });
        }
    }

    fn history_entry_actions_ui(
        &mut self,
        ui: &mut egui::Ui,
        item: &whisper_core::application::ArchiveHistoryItem,
        destination: &str,
        enabled: bool,
    ) {
        if let Some(source_path) = item.source_path.as_deref()
            && ui
                .add_enabled(enabled, egui::Button::new("Ouvrir le fichier audio"))
                .clicked()
        {
            self.open_audio_file(source_path, &item.source_sha256, ui.ctx());
        }
        if let Some(output_directory) = item.output_directory.as_deref()
            && ui
                .add_enabled(
                    enabled,
                    egui::Button::new("Ouvrir le dossier des résultats"),
                )
                .clicked()
        {
            self.open_results_directory(output_directory, ui.ctx());
        }
        let reprocess = ui
            .add_enabled(enabled, egui::Button::new("Retraiter"))
            .on_hover_text(
                "Crée une nouvelle tentative avec le moteur choisi. Le traitement déjà publié reste consultable.",
            );
        if reprocess.clicked() {
            self.reprocess_history_treatment(item, destination);
        }
        let duplicate = ui
            .add_enabled(enabled, egui::Button::new("Dupliquer"))
            .on_hover_text(
                "Copie l’audio dans la file sans transcription. Choisissez ensuite un moteur avec « Traiter ».",
            );
        if duplicate.clicked() {
            self.duplicate_history_audio(item, destination);
        }
        let delete = ui
            .add_enabled(
                enabled && valid_history_identity(item),
                egui::Button::new("Supprimer"),
            )
            .on_hover_text("Supprime les traitements liés et l’audio original après confirmation.");
        if delete.clicked() {
            self.cascade_dialog_dismissed = false;
            self.dispatch(AppCommand::PrepareCascadeRemoval {
                request: Box::new(whisper_core::ports::CascadeRemovalRequest {
                    target: whisper_core::ports::TreatmentIdentity {
                        destination: destination.to_owned(),
                        job_id: item.job_id,
                        generation: item.generation,
                    },
                    expected_source_sha256: item.source_sha256.clone(),
                    source_path: item.source_path.clone(),
                }),
            });
        }
    }

    fn cascade_removal_dialog(&mut self, context: &egui::Context) {
        let Some(view) = self.view.cascade_removal.clone() else {
            return;
        };
        if self.cascade_dialog_dismissed {
            return;
        }
        let mut open = true;
        egui::Window::new("Suppression en cascade")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                match view.stage {
                    whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation => {
                        ui.label("Cette action supprimera tous les traitements attestés et l’audio original.");
                        if let Some(path) = &view.original_path {
                            ui.label(format!("Audio original : {path}"));
                        }
                        if !view.original_present {
                            ui.colored_label(
                                egui::Color32::YELLOW,
                                "L’audio original est déjà absent ; les références attestées seront tout de même retirées.",
                            );
                        }
                        ui.label(format!("Traitements : {}", view.treatment_count));
                        for destination in &view.destinations {
                            ui.label(destination);
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Confirmer et effacer l’audio original").clicked() {
                                self.dispatch(AppCommand::ConfirmCascadeRemoval {
                                    operation: view.operation,
                                });
                            }
                            if ui.button("Annuler").clicked() {
                                self.dispatch(AppCommand::CancelCascadeRemoval {
                                    operation: view.operation,
                                });
                            }
                        });
                    }
                    whisper_core::ports::CascadeRemovalStage::InProgress
                    | whisper_core::ports::CascadeRemovalStage::Blocked => {
                        ui.label(format!(
                            "Terminé : {} · restant : {}",
                            view.completed_targets, view.remaining_targets
                        ));
                        if let Some(reason) = &view.reason {
                            ui.colored_label(
                                egui::Color32::YELLOW,
                                reason,
                            );
                        }
                        if view.can_resume
                            && ui.button("Revalider et reprendre").clicked()
                        {
                            self.dispatch(AppCommand::RetryCascadeRemoval {
                                operation: view.operation,
                            });
                        }
                        if ui.button("Fermer cette fenêtre").clicked() {
                            if !view.can_resume
                                && view.stage == whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
                            {
                                self.dispatch(AppCommand::CancelCascadeRemoval {
                                    operation: view.operation,
                                });
                            } else {
                                self.cascade_dialog_dismissed = true;
                            }
                        }
                    }
                    whisper_core::ports::CascadeRemovalStage::Cancelled
                    | whisper_core::ports::CascadeRemovalStage::Abandoned
                    | whisper_core::ports::CascadeRemovalStage::Complete => {
                        ui.label(view.reason.as_deref().unwrap_or("Opération terminée."));
                        if ui.button("Fermer cette fenêtre").clicked() {
                            self.cascade_dialog_dismissed = true;
                        }
                    }
                }
            });
        if !open {
            match view.stage {
                whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation => {
                    self.dispatch(AppCommand::CancelCascadeRemoval {
                        operation: view.operation,
                    });
                }
                _ => self.cascade_dialog_dismissed = true,
            }
        }
    }

    fn history_entry_details_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        destination: &str,
        item: whisper_core::application::ArchiveHistoryItem,
        palette: ViewPalette,
    ) {
        if let Some(diagnostic) = &item.diagnostic {
            if diagnostic.starts_with("Recoverable: publication R11") {
                ui.label(diagnostic);
                if !busy
                    && ui
                        .button("Reprendre l'activation de cette transcription")
                        .clicked()
                {
                    self.dispatch(AppCommand::ResolveImportPublication {
                        destination: destination.to_owned(),
                        job_id: item.job_id,
                        generation: item.generation,
                    });
                }
            } else {
                ui.colored_label(palette.error, diagnostic);
            }
        }
        if let Some(recovery) = item.live_recovery {
            self.live_recovery_history_ui(ui, busy, destination, recovery);
        }
    }
    fn live_recovery_history_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        destination: &str,
        recovery: whisper_core::ports::LiveRecoveryInfo,
    ) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        ui.label(format!(
            "Audio durable : {} échantillons ; audio confirmé : {} échantillons.",
            recovery.durable_samples, recovery.confirmed_samples
        ));
        if recovery.confirmed_samples < recovery.durable_samples {
            ui.colored_label(
                palette.error,
                format!(
                    "{} échantillons durables restent non confirmés ; le nouveau passage attend la reprise du passage en cours.",
                    recovery.durable_samples - recovery.confirmed_samples
                ),
            );
        } else if recovery.confirmed_samples > recovery.durable_samples {
            ui.colored_label(
                palette.error,
                "Couverture confirmée incohérente avec l'audio durable ; reprise indisponible.",
            );
        } else if recovery.request.destination.trim() != destination {
            ui.colored_label(
                palette.error,
                "La destination enregistrée diffère du dossier consulté ; reprise indisponible.",
            );
        } else if recovery.publication_ready && recovery.request.destination.trim() != destination {
            ui.colored_label(
                palette.error,
                "La destination enregistrée diffère du dossier consulté ; publication indisponible.",
            );
        } else if !IMPORT_CPU_MVP
            && recovery.publication_ready
            && !busy
            && self.view.active_job.is_none()
            && ui
                .button("Publier explicitement le passage récupérable")
                .clicked()
        {
            self.dispatch(AppCommand::ResolveLivePublication {
                request: recovery.request,
            });
        } else if !recovery.publication_ready {
            ui.colored_label(
                palette.warning,
                format!(
                    "Le passage {} reste récupérable ; réconciliez son point durable avant de démarrer le passage suivant.",
                    recovery.request.generation.get()
                ),
            );
        }
    }

    fn open_audio_file(&mut self, file_path: &str, expected_sha256: &str, context: &egui::Context) {
        self.request_history_open(
            HistoryOpenTarget::AudioFile {
                path: file_path.to_owned(),
                expected_sha256: expected_sha256.to_owned(),
            },
            context,
        );
    }

    fn open_results_directory(&mut self, directory: &str, context: &egui::Context) {
        self.request_history_open(
            HistoryOpenTarget::ResultsDirectory(directory.to_owned()),
            context,
        );
    }

    fn request_history_open(&mut self, target: HistoryOpenTarget, context: &egui::Context) {
        self.path_notice = self.history_open_worker.as_mut().map_or_else(
            || Some("Ouverture asynchrone indisponible.".into()),
            |worker| worker.submit(target, context.clone()).err(),
        );
    }

    pub(super) fn poll_history_open(&mut self) {
        if let Some(result) = self
            .history_open_worker
            .as_mut()
            .and_then(|worker| worker.poll())
        {
            self.path_notice = result.err();
        }
    }
}

fn history_file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_owned()
}

fn valid_history_identity(item: &whisper_core::application::ArchiveHistoryItem) -> bool {
    item.source_sha256.len() == 64
        && item
            .source_sha256
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

pub(super) fn open_file_parent(
    opener: Option<&dyn whisper_core::ports::FolderOpenerPort>,
    file_path: &str,
) -> Result<(), String> {
    let file = std::path::Path::new(file_path);
    let parent = file
        .is_file()
        .then(|| file.parent())
        .flatten()
        .filter(|path| path.is_dir())
        .ok_or_else(|| format!("Dossier parent introuvable : {file_path}"))?;
    opener
        .ok_or_else(|| "Ouverture de dossier indisponible.".to_owned())?
        .open_folder(&parent.to_string_lossy())
}

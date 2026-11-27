use super::*;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn published_result(&self) -> Option<&str> {
        self.view
            .active_job
            .filter(|(_, state)| *state == JobState::Complete)
            .and(self.view.last_result.as_deref())
    }

    pub(in crate::ui::model) fn notices_ui(&mut self, ui: &mut egui::Ui) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        if !self.has_visible_notice() {
            return;
        }
        egui::Frame::new()
            .fill(palette.history_row)
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| self.notice_contents_ui(ui, palette));
    }

    fn has_visible_notice(&self) -> bool {
        self.view.message.is_some()
            || self.startup_message.is_some()
            || self.path_notice.is_some()
            || self.microphone_notice.is_some()
            || !path_save_status_label(self.paths.save_status()).is_empty()
            || self.view.diagnostics_degraded
            || self.published_result().is_some()
            || self.gpu_inventory.as_ref().is_some_and(|inventory| {
                matches!(
                    inventory.state(),
                    GpuInventoryState::Partial(_) | GpuInventoryState::Failed(_)
                ) || matches!(
                    inventory.qualified_state(),
                    whisper_core::gpu_inventory_app::GpuQualifiedInventoryState::Partial(_)
                        | whisper_core::gpu_inventory_app::GpuQualifiedInventoryState::Failed(_)
                )
            })
    }

    fn notice_contents_ui(&self, ui: &mut egui::Ui, palette: ViewPalette) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("ⓘ");
            if let Some(message) = &self.view.message {
                let microphone_status_color = match message.as_str() {
                    "Ouverture du test microphone…" | "Test microphone actif" => {
                        Some(palette.signal)
                    }
                    "Arrêt du micro en cours"
                    | "Arrêt du test microphone…"
                    | "Test microphone arrêté"
                    | "Test microphone arrêté. Cliquez de nouveau pour démarrer la transcription." => {
                        Some(palette.muted)
                    }
                    _ => None,
                };
                let visible_message = if message.starts_with("ModelMissing:") {
                    "Modèle local introuvable. Vérifiez le chemin dans « Modèle local ». Pour cet import déjà en file, choisissez « Retirer », puis ajoutez de nouveau le fichier audio."
                } else {
                    message
                };
                let message_color = if let Some(status_color) = microphone_status_color {
                    status_color
                } else if visible_message.contains("CPU prend le relais") {
                    palette.warning
                } else {
                    palette.error
                };
                ui.colored_label(message_color, visible_message);
            }
            let worker_error = self
                .startup_message
                .as_deref()
                .filter(|message| message.starts_with("GPU indisponible :"));
            if let Some(message) = worker_error {
                ui.colored_label(
                    palette.warning,
                    "GPU indisponible pour la transcription ; le CPU reste proposé.",
                );
                ui.small(message);
            } else if let Some(message) = self.startup_message.as_deref() {
                ui.colored_label(palette.warning, message);
            } else if self.gpu_inventory.as_ref().is_some_and(|inventory| {
                matches!(
                    inventory.state(),
                    GpuInventoryState::Partial(_) | GpuInventoryState::Failed(_)
                ) || matches!(
                    inventory.qualified_state(),
                    whisper_core::gpu_inventory_app::GpuQualifiedInventoryState::Partial(_)
                        | whisper_core::gpu_inventory_app::GpuQualifiedInventoryState::Failed(_)
                )
            }) {
                ui.colored_label(
                    palette.warning,
                    "La disponibilité du GPU n’a pas pu être confirmée ; le CPU reste proposé.",
                );
            }
            if let Some(message) = &self.path_notice {
                ui.colored_label(palette.warning, message);
            }
            let save_status = path_save_status_label(self.paths.save_status());
            if !save_status.is_empty() {
                ui.colored_label(palette.muted, save_status);
            }
            if let Some(message) = &self.microphone_notice {
                ui.colored_label(palette.warning, message);
            }
            if self.view.diagnostics_degraded {
                ui.colored_label(
                    palette.error,
                    "Les diagnostics locaux sont indisponibles ; l’opération continue.",
                );
            }
            if let Some(result) = self.published_result() {
                ui.colored_label(palette.success, result);
            }
        });
    }
}

use super::*;

#[derive(Clone, Debug)]
enum LivePrimaryAction {
    Start,
    Stop {
        command: AppCommand,
        label: &'static str,
    },
    Pending,
}
impl<A: Application> DesktopApp<A> {
    pub(super) fn live_start_action_ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        let unified_selected = self.unified_candidate_enabled
            && self.selection.model == Some(ModelId::ParakeetTdt06BV3);
        let action = self.live_primary_action(unified_selected);
        let is_start_action = matches!(&action, LivePrimaryAction::Start);
        let unavailable_reason = if is_start_action {
            self.live_start_unavailable_reason(busy, unified_selected)
        } else {
            None
        };
        let (label, enabled) = match &action {
            LivePrimaryAction::Start => ("🎙  Démarrer le micro", unavailable_reason.is_none()),
            LivePrimaryAction::Stop { label, .. } => (*label, true),
            LivePrimaryAction::Pending => ("Arrêt en cours", false),
        };
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        let available = ui.available_width();
        let response = ui
            .with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.add_sized(
                        [available.min(232.0).max(190.0), 53.0],
                        egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                            .fill(palette.live_action)
                            .corner_radius(egui::CornerRadius::same(27)),
                    )
                })
                .inner
            })
            .inner;
        #[cfg(test)]
        {
            self.test_ui.live_start_button_rect = Some(response.rect);
            self.test_ui.live_start_button_enabled = Some(response.enabled());
        }
        if response.enabled() {
            ui.painter().rect_stroke(
                response.rect.expand(4.0),
                egui::CornerRadius::same(31),
                egui::Stroke::new(
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(
                        palette.live_action.r(),
                        palette.live_action.g(),
                        palette.live_action.b(),
                        80,
                    ),
                ),
                egui::StrokeKind::Outside,
            );
        }
        if response.clicked() {
            match action {
                LivePrimaryAction::Start => self.start_live(Generation::first()),
                LivePrimaryAction::Stop { command, .. } => {
                    self.dispatch(command);
                }
                LivePrimaryAction::Pending => {}
            }
        }
        if is_start_action {
            if !model_supports_live(self.selection.model) {
                ui.label("Le microphone n'est pas qualifié pour ce modèle.");
            } else if self.selection.model == Some(ModelId::ParakeetTdt06BV3)
                && self.selection.manual_language.is_some()
            {
                ui.label("Le microphone Parakeet requiert la détection automatique de la langue.");
            } else if let Some(reason) = unavailable_reason {
                ui.colored_label(palette.warning, reason);
            }
        }
    }

    fn live_primary_action(&self, unified_selected: bool) -> LivePrimaryAction {
        if let Some(action) = self.unified_capture_stop_action() {
            return action;
        }
        if let Some(action) = self.direct_capture_stop_action() {
            return action;
        }
        if self.unified_finalization_blocks_start(unified_selected) {
            return LivePrimaryAction::Pending;
        }
        LivePrimaryAction::Start
    }

    fn unified_capture_stop_action(&self) -> Option<LivePrimaryAction> {
        let session = self
            .view
            .unified_parakeet_sessions
            .iter()
            .rev()
            .find(|session| {
                session.microphone_capture
                    && matches!(
                        session.phase,
                        whisper_core::ports::UnifiedSessionPhase::Starting
                            | whisper_core::ports::UnifiedSessionPhase::Capturing
                    )
            })?;
        let (label, command) =
            if session.phase == whisper_core::ports::UnifiedSessionPhase::Starting {
                (
                    "Annuler / arrêter",
                    AppCommand::StopUnifiedLive {
                        job_id: session.job_id,
                        generation: session.generation,
                    },
                )
            } else {
                (
                    "Arrêter le micro",
                    AppCommand::StopUnifiedLive {
                        job_id: session.job_id,
                        generation: session.generation,
                    },
                )
            };
        Some(LivePrimaryAction::Stop { command, label })
    }

    fn direct_capture_stop_action(&self) -> Option<LivePrimaryAction> {
        let (job_id, state) = self.view.active_job?;
        let generation = self.view.active_generation?;
        let request = self.live_request.as_ref()?;
        let phase = self.view.direct_capture_phase?;
        if request.job_id != job_id || request.generation != generation {
            return None;
        }
        if matches!(
            state,
            JobState::Draining | JobState::Finalizing | JobState::Cancelling
        ) {
            return Some(LivePrimaryAction::Pending);
        }
        if matches!(
            phase,
            whisper_core::application::DirectCapturePhase::Initializing
                | whisper_core::application::DirectCapturePhase::Active
        ) && manual_stop_available(state)
        {
            return Some(LivePrimaryAction::Stop {
                command: AppCommand::Stop { job_id, generation },
                label: "Arrêter le micro",
            });
        }
        None
    }

    fn unified_finalization_blocks_start(&self, unified_selected: bool) -> bool {
        let finalizing = self.view.unified_parakeet_sessions.iter().any(|session| {
            session.microphone_capture
                && matches!(
                    session.phase,
                    whisper_core::ports::UnifiedSessionPhase::Finalizing
                        | whisper_core::ports::UnifiedSessionPhase::Publishing
                )
        });
        finalizing && (!unified_selected || !unified_live_admission_available(&self.view))
    }

    pub(in crate::ui::model) fn start_actions_ui(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        can_enqueue: bool,
        selection_min_height: f32,
    ) {
        let can_admit_import = can_enqueue || (busy && !self.view.close_requested);
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        ui.horizontal(|ui| {
            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(icon_rect.center(), 19.0, palette.history_row);
            ui.painter().text(
                icon_rect.center(),
                egui::Align2::CENTER_CENTER,
                "♫",
                egui::FontId::proportional(20.0),
                palette.primary,
            );
            ui.vertical(|ui| {
                ui.heading("Importer un fichier audio");
                ui.label("Choisissez un fichier WAV ou MP3 à transcrire localement.");
            });
        });
        ui.add_space(10.0);
        ui.set_min_height(selection_min_height);
        ui.add_enabled_ui(!self.view.close_requested, |ui| {
            self.audio_source_ui(ui);
        });
        ui.add_enabled_ui(can_admit_import, |ui| {
            if !IMPORT_CPU_MVP {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.auto_stop_enabled, "Arrêt après durée de parole");
                        if self.auto_stop_enabled {
                            ui.add(
                                egui::DragValue::new(&mut self.auto_stop_minutes)
                                    .range(1..=u64::MAX)
                                    .suffix(" min"),
                            );
                        } else {
                            ui.label("sans limite");
                        }
                    });
                });
            }
            ui.add_space((selection_min_height - 148.0).max(12.0));
            let can_start = self.selected_model_artifact().is_some()
                && !self.paths.audio.trim().is_empty()
                && !self.paths.destination.trim().is_empty()
                && self
                    .selection
                    .manual_language
                    .as_ref()
                    .is_none_or(|language| !language.is_empty());
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 256.0).max(0.0) * 0.5);
                let transcribe = ui.add_enabled(
                    can_start,
                    egui::Button::new(
                        egui::RichText::new("▶  Importer et transcrire")
                            .color(egui::Color32::WHITE),
                    )
                    .fill(palette.primary)
                    .corner_radius(egui::CornerRadius::same(12))
                    .min_size(egui::vec2(244.0, 37.0)),
                );
                #[cfg(test)]
                {
                    self.test_ui.transcribe_button_rect = Some(transcribe.rect);
                }
                if transcribe.clicked() {
                    self.start_import();
                }
                #[cfg(test)]
                let mut import_only_rect = None;
                let _menu = ui.add_enabled_ui(can_start, |ui| {
                    ui.menu_button("⌄", |ui| {
                        let import_only = ui.button("Importer seulement");
                        #[cfg(test)]
                        {
                            import_only_rect = Some(import_only.rect);
                        }
                        if import_only.clicked() {
                            self.import_audio_only();
                            ui.close();
                        }
                    })
                });
                #[cfg(test)]
                {
                    self.test_ui.import_only_button_rect =
                        import_only_rect.or(Some(_menu.inner.response.rect));
                }
                _menu.inner.response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        _menu.inner.response.enabled(),
                        "Importer seulement",
                    )
                });
                _menu.inner.response.on_hover_text("Importer seulement");
            });
        });
    }
    pub(in crate::ui::model) fn stop_action_ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<JobState>,
    ) {
        let micro_active = self.view.active_job.is_some_and(|(job_id, _)| {
            self.live_request
                .as_ref()
                .is_some_and(|request| request.job_id == job_id)
        });
        if micro_active
            && state.is_some_and(|state| {
                matches!(
                    state,
                    JobState::Draining | JobState::Finalizing | JobState::Cancelling
                )
            })
        {
            let _stop = ui.add_enabled(false, egui::Button::new("Arrêt en cours"));
            #[cfg(test)]
            {
                self.test_ui.live_stop_button_rect = Some(_stop.rect);
            }
        } else if state.is_some_and(manual_stop_available) && self.active_identity.is_some() {
            let label = if micro_active {
                "Arrêter le micro"
            } else {
                "Arrêter"
            };
            let stop_button = ui.button(label);
            #[cfg(test)]
            {
                self.test_ui.live_stop_button_rect = Some(stop_button.rect);
            }
            if stop_button.clicked() {
                self.stop_active();
            }
        }
    }
}

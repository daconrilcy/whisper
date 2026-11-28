use super::*;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn audio_source_ui(&mut self, ui: &mut egui::Ui) {
        let response = ui
            .horizontal(|ui| {
                ui.label("Fichier audio");
                let width = ui.available_width();
                ui.scope(|ui| {
                    ui.spacing_mut().interact_size.y = 48.0;
                    let input_fill = egui::Color32::from_rgb(7, 18, 37);
                    ui.add_sized(
                        [width, 48.0],
                        egui::TextEdit::singleline(&mut self.paths.audio)
                            .background_color(input_fill)
                            .text_color(egui::Color32::WHITE),
                    )
                })
                .inner
            })
            .inner;
        #[cfg(test)]
        {
            self.test_ui.audio_source_field_rect = Some(response.rect);
        }
        let browse = ui
            .horizontal(|ui| {
                ui.add_space((ui.available_width() - 124.0).max(0.0));
                ui.add_sized(
                    [124.0, 48.0],
                    egui::Button::new(
                        egui::RichText::new("Parcourir…").color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(24, 154, 100)),
                )
            })
            .inner;
        browse.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                browse.enabled(),
                "Parcourir le fichier audio",
            )
        });
        if browse.clicked() {
            self.paths.browse(PathField::Audio);
        } else if response.lost_focus()
            || (response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            self.paths.commit_manual(PathField::Audio);
        }
    }

    pub(in crate::ui::model) fn settings_ui(&mut self, ui: &mut egui::Ui, can_enqueue: bool) {
        ui.heading("Whisper — transcription locale");
        ui.label("Import WAV/MP3 ou micro en direct, avec le modèle local.");

        ui.add_enabled_ui(can_enqueue, |ui| {
            self.path_settings_ui(ui);
            self.language_and_compute_ui(ui);
            self.selection_notices_ui(ui);
            self.gpu_preference_ui(ui);
        });
        self.advanced_spectrum_details_ui(ui);
        if self.startup_message.is_some() || self.gpu_inventory.is_some() {
            let notice_panel = egui::Color32::from_rgb(10, 17, 34);
            egui::Frame::new()
                .fill(notice_panel)
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(72, 91, 120)))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
                    gpu_startup_notices_ui(
                        ui,
                        self.startup_message.as_deref(),
                        self.gpu_inventory.as_ref(),
                    );
                });
        }
    }

    fn path_settings_ui(&mut self, ui: &mut egui::Ui) {
        let path_field_width = (ui.available_width() - 320.0).clamp(100.0, 640.0);
        let mut model_chosen = false;
        egui::Grid::new("path_fields").show(ui, |ui| {
            ui.label("Dossier audio initial");
            let response = path_text_edit(
                ui,
                &mut self.paths.audio_initial_directory,
                path_field_width,
            );
            if response.lost_focus()
                || (response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
            {
                self.paths.commit_audio_initial_directory();
            }
            ui.end_row();

            ui.label("Modèle local");
            if let Some(projection) = &self.projection {
                model_chosen = model_selection_combo(ui, projection, &mut self.selection);
            } else {
                ui.label("Chargement des modèles…");
            }
            ui.end_row();

            ui.label("Dossier des transcriptions");
            let response = path_text_edit(ui, &mut self.paths.destination, path_field_width);
            let browse = ui.button("Parcourir…");
            if browse.clicked() {
                self.paths.browse(PathField::Destination);
            } else if response.lost_focus()
                || (response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
            {
                self.paths.commit_manual(PathField::Destination);
            }
            ui.end_row();

            let output = ui.add_enabled(
                self.folder_opener.is_some(),
                egui::Button::new("Ouvrir le dossier de sortie"),
            );
            output.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    output.enabled(),
                    "Ouvrir le dossier de sortie",
                )
            });
            if output.clicked()
                && let Some(opener) = self.folder_opener.as_ref()
            {
                self.path_notice = opener.open_folder(&self.paths.destination).err();
            }
            ui.end_row();
        });
        if model_chosen
            && self.selection.model == Some(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3)
        {
            self.selection.manual_language = None;
        }
        if model_chosen
            && let (Some(model), Some(sender)) =
                (self.selection.model, self.preference_commands.as_ref())
        {
            self.selection_touched = true;
            record_preference_delivery(
                &mut self.preference_notice,
                sender.send(ModelPreferenceCommand::ChooseModel(model)),
            );
            self.selection_notice = None;
        }
    }

    fn language_and_compute_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Langue");
            if let Some(projection) = &self.projection {
                language_selection_combo(
                    ui,
                    projection,
                    compute_for_model(self.selection.model, self.compute_choice),
                    &mut self.selection,
                );
            } else {
                ui.label("Chargement…");
            }
            ui.label("Calcul");
            let parakeet_selected = self.selected_model_id()
                == Some(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3);
            let previous_compute = self.compute_choice;
            let compute_interacted = self.compute_options_ui(ui, parakeet_selected);
            let compute_changed = self.compute_choice != previous_compute;
            let compute_selection_interacted = record_compute_selection_interaction(
                &mut self.compute_choice_touched,
                compute_interacted,
                compute_changed,
            );
            if compute_selection_interacted && let Some(sender) = &self.preference_commands {
                let preference = match self.compute_choice {
                    ComputeChoice::Auto => {
                        whisper_core::path_settings::StartupComputePreference::Auto
                    }
                    ComputeChoice::Cpu => {
                        whisper_core::path_settings::StartupComputePreference::Cpu
                    }
                    ComputeChoice::Gpu => {
                        whisper_core::path_settings::StartupComputePreference::Gpu
                    }
                };
                record_preference_delivery(
                    &mut self.preference_notice,
                    sender.send(ModelPreferenceCommand::ChooseStartupCompute(preference)),
                );
            }
        });
    }

    fn compute_options_ui(&mut self, ui: &mut egui::Ui, parakeet_selected: bool) -> bool {
        let mut compute_interacted = false;
        if parakeet_selected {
            let gpu_selectable = self.projection.as_ref().is_some_and(|projection| {
                projection
                    .models
                    .iter()
                    .find(|model| {
                        model.id == whisper_core::model_catalog::ModelId::ParakeetTdt06BV3
                    })
                    .is_some_and(|model| {
                        model.configurations.iter().any(|configuration| {
                            configuration.key.backend == whisper_core::model_catalog::Backend::Gpu
                                && configuration.selectable
                                && configuration.auto_language_selectable
                        })
                    })
            }) && self
                .catalog
                .as_ref()
                .is_some_and(parakeet_gpu_catalog_ready);
            egui::ComboBox::from_id_salt("compute_choice")
                .selected_text(match self.compute_choice {
                    ComputeChoice::Cpu => "CPU",
                    ComputeChoice::Gpu => "GPU",
                    ComputeChoice::Auto => "Auto",
                })
                .show_ui(ui, |ui| {
                    compute_interacted |= ui
                        .selectable_value(&mut self.compute_choice, ComputeChoice::Auto, "Auto")
                        .clicked();
                    compute_interacted |= ui
                        .selectable_value(&mut self.compute_choice, ComputeChoice::Cpu, "CPU")
                        .clicked();
                    let gpu_response = ui.add_enabled_ui(gpu_selectable, |ui| {
                        ui.selectable_value(&mut self.compute_choice, ComputeChoice::Gpu, "GPU")
                    });
                    compute_interacted |= gpu_response.inner.clicked();
                });
        } else {
            egui::ComboBox::from_id_salt("compute_choice")
                .selected_text(match self.compute_choice {
                    ComputeChoice::Cpu => "CPU",
                    ComputeChoice::Gpu => "GPU",
                    ComputeChoice::Auto => "Auto",
                })
                .show_ui(ui, |ui| {
                    compute_interacted |= ui
                        .selectable_value(&mut self.compute_choice, ComputeChoice::Auto, "Auto")
                        .clicked();
                    compute_interacted |= ui
                        .selectable_value(&mut self.compute_choice, ComputeChoice::Cpu, "CPU")
                        .clicked();
                    compute_interacted |= ui
                        .selectable_value(&mut self.compute_choice, ComputeChoice::Gpu, "GPU")
                        .clicked();
                });
        }
        compute_interacted
    }

    fn selection_notices_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(notice) = &self.selection_notice {
            ui.colored_label(egui::Color32::YELLOW, notice);
        }
        if let Some(notice) = &self.preference_load_notice {
            ui.label(notice);
        }
        if let Some(notice) = &self.preference_notice {
            ui.label(notice);
        }
        if let Some(projection) = &self.projection
            && let Some(model) = projection
                .models
                .iter()
                .find(|model| Some(model.id) == self.selection.model)
            && let Some(cause) = model.cause
        {
            ui.label(format!("{} : indisponible ({cause:?})", model.display_name));
        }
    }

    fn gpu_preference_ui(&mut self, ui: &mut egui::Ui) {
        let gpu_preferences = self
            .gpu_inventory
            .as_ref()
            .map(|inventory| qualified_devices(inventory.qualified_state()))
            .unwrap_or_default();
        let mut preferred_gpu = self.paths.gpu_preference().map(str::to_owned);
        gpu_preference_combo(ui, &gpu_preferences, &mut preferred_gpu);
        if preferred_gpu.as_deref() != self.paths.gpu_preference() {
            self.paths.set_gpu_preference(preferred_gpu);
        }
        if let Some(inventory) = &self.gpu_inventory {
            let resolution =
                inventory.resolve_selection(self.compute_choice, self.paths.gpu_preference());
            ui.label(gpu_selection_resolution_label(
                &resolution,
                &gpu_preferences,
            ));
        }
    }
}

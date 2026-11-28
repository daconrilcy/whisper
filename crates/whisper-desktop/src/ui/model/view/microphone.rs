use super::*;

fn paint_microphone_spectrum(
    ui: &mut egui::Ui,
    title: &str,
    bins: Option<&[whisper_core::microphone_level::SpectrumBin]>,
    _sample_rate_hz: Option<u32>,
    stale: bool,
    palette: ViewPalette,
) {
    use whisper_core::microphone_level::SpectrumBin;
    const BAND_COUNT: usize = whisper_core::microphone_level::MICROPHONE_SPECTRUM_BIN_COUNT;
    let fresh_bins = bins.filter(|_| !stale);
    ui.strong(title);
    if stale {
        ui.small("Spectre périmé — attente d’une nouvelle mesure");
    } else if fresh_bins.is_none() {
        ui.add_space(16.0);
    } else if fresh_bins
        .is_some_and(|bins| bins.iter().all(|bin| matches!(bin, SpectrumBin::Silence)))
    {
        ui.small("Silence détecté");
    }
    let width = ui.available_width().max(180.0);
    let height = 26.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let mut out_of_scale = false;
    let cell_width = rect.width() / BAND_COUNT as f32;
    let gap = (cell_width * 0.45).clamp(1.0, 3.0);
    for band in 0..BAND_COUNT {
        let left = rect.left() + band as f32 * cell_width + gap * 0.5;
        let track = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2((cell_width - gap).max(1.0), height),
        );
        painter.rect_filled(track, height * 0.5, palette.track);
        let level_db = fresh_bins
            .and_then(|bins| bins.get(band))
            .and_then(|bin| bin.dbfs_per_hz());
        if let Some(db) = level_db {
            out_of_scale |= !(-120.0..=0.0).contains(&db);
            let normalized = ((db + 120.0) / 120.0).clamp(0.0, 1.0) as f32;
            if normalized > 0.0 {
                let filled_height = (track.height() * normalized).max(2.0);
                let filled = egui::Rect::from_min_max(
                    egui::pos2(track.left(), track.bottom() - filled_height),
                    track.right_bottom(),
                );
                painter.rect_filled(filled, height * 0.5, palette.signal);
            }
        }
    }
    if out_of_scale {
        ui.small("Des bandes dépassent l’échelle affichée et sont bornées aux extrêmes.");
    }
}

fn engine_refusal_message(cause: whisper_core::engine_capabilities::RefusalCause) -> &'static str {
    use whisper_core::engine_capabilities::{CapabilityTarget, RefusalCause, ResourceKind};
    match cause {
        RefusalCause::ModelUnknown | RefusalCause::ModelMissing => {
            "Le fichier du modèle est absent."
        }
        RefusalCause::ModelNotInspected | RefusalCause::StaleGeneration => {
            "Vérification du modèle en cours."
        }
        RefusalCause::ModelCorrupt => "Le fichier du modèle ne correspond pas à sa fiche.",
        RefusalCause::ModelCancelled => "La vérification du modèle a été interrompue.",
        RefusalCause::ConfigurationUnknown | RefusalCause::ConfigurationUnsupported => {
            "Aucune configuration de transcription compatible n'est disponible."
        }
        RefusalCause::CapabilityUnsupported(CapabilityTarget::Compute) => {
            "Le moteur n'est pas compatible avec ce modèle."
        }
        RefusalCause::CapabilityNotQualified(CapabilityTarget::Compute) => {
            "Le moteur n'est pas qualifié pour ce modèle."
        }
        RefusalCause::CapabilityUnsupported(
            CapabilityTarget::AutomaticLanguage | CapabilityTarget::LanguageRecognition,
        ) => "La détection automatique de langue n'est pas disponible.",
        RefusalCause::CapabilityNotQualified(
            CapabilityTarget::AutomaticLanguage | CapabilityTarget::LanguageRecognition,
        ) => "La détection automatique de langue n'est pas qualifiée.",
        RefusalCause::CapabilityUnsupported(CapabilityTarget::ManualLanguage) => {
            "La langue manuelle n'est pas disponible pour ce modèle."
        }
        RefusalCause::CapabilityNotQualified(CapabilityTarget::ManualLanguage) => {
            "La langue manuelle n'est pas qualifiée pour ce modèle."
        }
        RefusalCause::LanguageUnavailable => "La langue demandée n'est pas disponible.",
        RefusalCause::ResourceInsufficient(ResourceKind::HostRam) => {
            "La mémoire vive disponible est insuffisante."
        }
        RefusalCause::ResourceInsufficient(ResourceKind::GpuVram) => {
            "La mémoire vidéo disponible est insuffisante."
        }
        RefusalCause::ResourceInsufficient(ResourceKind::ModelDisk) => {
            "L'espace disque disponible est insuffisant pour le modèle."
        }
    }
}

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn microphone_settings_ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.horizontal(|ui| {
            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
            let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
            ui.painter()
                .circle_filled(icon_rect.center(), 19.0, palette.history_row);
            ui.painter().text(
                icon_rect.center(),
                egui::Align2::CENTER_CENTER,
                "🎙",
                egui::FontId::proportional(18.0),
                palette.signal,
            );
            ui.vertical(|ui| {
                ui.heading("Microphone");
                ui.label("Sélectionnez une entrée et vérifiez le signal.");
            });
        });
        self.microphone_source_ui(ui, busy);
        egui::Frame::new()
            .fill(ViewPalette::for_mode(ui.visuals().dark_mode).history_row)
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    self.microphone_test_ui(ui);
                    self.microphone_meter_ui(ui);
                });
                self.microphone_gain_ui(ui);
            });
        self.microphone_spectrum_ui(ui);
        self.live_start_action_ui(ui, busy);
    }

    pub(in crate::ui::model) fn advanced_spectrum_details_ui(&self, ui: &mut egui::Ui) {
        ui.collapsing("Détails du spectre avant gain", |ui| {
            let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
            let spectrum = self.view.microphone_spectrum.as_ref();
            let age = spectrum.map(|value| {
                whisper_core::microphone_level::monotonic_millis()
                    .saturating_sub(value.captured_at_monotonic_ms)
            });
            paint_microphone_spectrum(
                ui,
                "Avant gain",
                spectrum.map(|value| value.pre_gain.as_slice()),
                spectrum.map(|value| value.sample_rate_hz),
                age.is_some_and(|age| age > 500),
                palette,
            );
        });
    }

    fn microphone_spectrum_ui(&self, ui: &mut egui::Ui) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        let spectrum = self.view.microphone_spectrum.as_ref();
        let age = spectrum.map(|value| {
            whisper_core::microphone_level::monotonic_millis()
                .saturating_sub(value.captured_at_monotonic_ms)
        });
        paint_microphone_spectrum(
            ui,
            "Spectre après gain",
            spectrum.map(|value| value.post_gain_limiter.as_slice()),
            spectrum.map(|value| value.sample_rate_hz),
            age.is_some_and(|age| age > 500),
            palette,
        );
    }

    pub(super) fn live_start_unavailable_reason(
        &self,
        busy: bool,
        unified_candidate_selected: bool,
    ) -> Option<String> {
        let application_available = if unified_candidate_selected {
            unified_live_admission_available(&self.view)
        } else {
            !busy || self.view.microphone_test_active
        };
        if !application_available {
            return Some("Une transcription ou un arrêt est déjà en cours.".into());
        }
        if !model_supports_live(self.selection.model) {
            return Some("Le modèle sélectionné n'est pas qualifié pour le microphone.".into());
        }
        if self.selection.model.is_none() {
            let any_usable_model = self
                .projection
                .as_ref()
                .is_some_and(|projection| projection.models.iter().any(|model| model.selectable));
            return Some(if any_usable_model {
                "Choisissez un moteur de transcription avant de démarrer le microphone.".into()
            } else {
                "Indisponible : aucun moteur de transcription utilisable n'a été trouvé.".into()
            });
        }
        if self.selected_model_artifact().is_none() {
            return Some(self.selected_model_unavailable_reason());
        }
        if self.selection.model == Some(ModelId::ParakeetTdt06BV3)
            && self.selection.manual_language.is_some()
        {
            return Some(
                "Le microphone Parakeet requiert la détection automatique de la langue.".into(),
            );
        }
        if let Some(reason) = self.microphones.target_error() {
            return Some(format!("Microphone indisponible : {reason}."));
        }
        if self.paths.destination.trim().is_empty() {
            return Some("Choisissez un dossier de sortie dans Paramètres.".into());
        }
        if self
            .selection
            .manual_language
            .as_ref()
            .is_some_and(|language| language.is_empty())
        {
            return Some("La langue sélectionnée est vide.".into());
        }
        None
    }

    fn selected_model_unavailable_reason(&self) -> String {
        let Some(model) = self.selection.model else {
            return "Choisissez un moteur de transcription.".into();
        };
        if let Some(entry) = self
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.entries.iter().find(|entry| entry.id == model))
        {
            if entry.availability == whisper_core::model_catalog::ModelAvailability::Uninspected {
                return "Vérification du modèle en cours.".into();
            }
            if let Some(diagnostic) = &entry.diagnostic {
                return diagnostic.clone();
            }
        }
        if let Some(cause) = self
            .projection
            .as_ref()
            .and_then(|projection| projection.models.iter().find(|item| item.id == model))
            .and_then(|item| item.cause)
        {
            return engine_refusal_message(cause).into();
        }
        "Vérification du moteur non terminée.".into()
    }

    fn microphone_source_ui(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.add_enabled_ui(!busy, |ui| {
            ui.strong("Source microphone");
            self.microphone_source_row(ui);
            if let MicrophoneChoice::Device(_) = self.microphones.preferred()
                && self.microphones.effective() == &MicrophoneChoice::WindowsDefault
            {
                ui.label(
                    "Source préférée indisponible. Le microphone par défaut de Windows est utilisé.",
                );
            }
            if self.microphones.devices().is_empty() && !self.microphones.list_failed() {
                ui.label("Aucun microphone d'entrée disponible.");
            }
            for device in self.microphones.devices() {
                if let Some(reason) = &device.unavailable_reason {
                    ui.label(format!("{} : {reason}", device.name));
                }
            }
        });
    }

    fn microphone_source_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
            let source_width = (ui.available_width() - 66.0).max(120.0);
            let mut choice = self.microphones.preferred().clone();
            let mut choice_requested = false;
            let selected_text =
                microphone_choice_label(self.microphones.effective(), self.microphones.devices());
            let source_control = ui.allocate_ui_with_layout(
                egui::vec2(source_width, 43.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().interact_size.y = 43.0;
                    let widgets = &mut ui.visuals_mut().widgets;
                    widgets.inactive.weak_bg_fill = palette.primary;
                    widgets.hovered.weak_bg_fill = palette.primary.gamma_multiply(1.15);
                    widgets.active.weak_bg_fill = palette.primary.gamma_multiply(0.88);
                    widgets.open.weak_bg_fill = palette.primary;
                    widgets.inactive.bg_fill = palette.primary;
                    widgets.hovered.bg_fill = palette.primary.gamma_multiply(1.15);
                    widgets.active.bg_fill = palette.primary.gamma_multiply(0.88);
                    widgets.open.bg_fill = palette.primary;
                    widgets.inactive.fg_stroke.color = egui::Color32::WHITE;
                    widgets.hovered.fg_stroke.color = egui::Color32::WHITE;
                    widgets.active.fg_stroke.color = egui::Color32::WHITE;
                    widgets.open.fg_stroke.color = egui::Color32::WHITE;
                    egui::ComboBox::from_id_salt("microphone_choice")
                        .width(source_width)
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .selected_text(
                            egui::RichText::new(selected_text.clone()).color(egui::Color32::WHITE),
                        )
                        .show_ui(ui, |ui| {
                            choice_requested |= ui
                                .selectable_value(
                                    &mut choice,
                                    MicrophoneChoice::WindowsDefault,
                                    "Microphone par défaut de Windows",
                                )
                                .clicked();
                            for device in self.microphones.devices() {
                                ui.add_enabled_ui(device.selectable(), |ui| {
                                    choice_requested |= ui
                                        .selectable_value(
                                            &mut choice,
                                            MicrophoneChoice::Device(device.id.clone()),
                                            microphone_device_label(
                                                device,
                                                self.microphones.devices(),
                                            ),
                                        )
                                        .clicked();
                                });
                            }
                        })
                },
            );
            source_control.inner.response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::ComboBox,
                    source_control.inner.response.enabled(),
                    format!("Source microphone : {selected_text}"),
                )
            });
            let _ = source_control
                .inner
                .response
                .clone()
                .on_hover_text(format!("Source microphone : {selected_text}"));
            if choice_requested {
                match self.microphones.select(choice) {
                    Ok(()) => {
                        self.paths
                            .set_microphone_preference(self.microphones.preferred());
                        self.microphone_notice = None;
                    }
                    Err(error) => self.microphone_notice = Some(error),
                }
            }
            let refresh = ui.add_sized(
                [46.0, 43.0],
                egui::Button::new(egui::RichText::new("↻").color(egui::Color32::WHITE))
                    .fill(palette.primary),
            );
            refresh.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    refresh.enabled(),
                    "Actualiser les microphones",
                )
            });
            if refresh.clicked() {
                self.refresh_microphones();
            }
        });
    }

    fn microphone_test_ui(&mut self, ui: &mut egui::Ui) {
        let identified_target = self.microphones.target_identity().is_some();
        let button = ui
            .horizontal(|ui| {
                if self.view.microphone_test_active {
                    let response = ui.button("Arrêter le test microphone");
                    if response.clicked() {
                        self.stop_microphone_test();
                    }
                    response
                } else {
                    let response = ui.add_enabled(
                        microphone_test_start_enabled(identified_target, &self.view),
                        egui::Button::new("Tester le microphone"),
                    );
                    if response.clicked() {
                        self.start_microphone_test();
                    }
                    response
                }
            })
            .inner;
        #[cfg(test)]
        {
            self.test_ui.microphone_test_button_rect = Some(button.rect);
        }
        #[cfg(not(test))]
        let _ = button;

        if let Some(actual) = self.view.microphone_source_identity.as_deref() {
            let line =
                MicrophoneLabelProjection::new(self.microphones.devices()).actual_line(actual);
            ui.label(line);
        } else if let Some(expected) = self.microphones.target_identity() {
            let line =
                MicrophoneLabelProjection::new(self.microphones.devices()).planned_line(expected);
            ui.label(line);
        }
    }

    fn microphone_meter_ui(&mut self, ui: &mut egui::Ui) {
        let meter_state = microphone_meter_presentation(
            self.view.microphone_meter.as_ref(),
            self.active_identity,
            whisper_core::microphone_level::monotonic_millis(),
        );
        let saturated = microphone_saturation_is_current(
            self.view.microphone_meter.as_ref(),
            self.active_identity,
            self.view.microphone_source_identity.as_deref(),
            self.view.microphone_test_active
                || self.view.direct_capture_phase.is_some_and(|phase| {
                    matches!(
                        phase,
                        whisper_core::application::DirectCapturePhase::Initializing
                            | whisper_core::application::DirectCapturePhase::Active
                    )
                }),
            whisper_core::microphone_level::monotonic_millis(),
        );
        #[cfg(test)]
        {
            self.test_ui.microphone_saturation_badge_rect = None;
        }
        match meter_state {
            MicrophoneMeterPresentation::Awaiting if self.view.microphone_test_active => {
                ui.add_space(16.0);
            }
            MicrophoneMeterPresentation::Awaiting => {}
            MicrophoneMeterPresentation::Stale => {
                ui.colored_label(egui::Color32::YELLOW, "Jauge périmée");
            }
            MicrophoneMeterPresentation::WrongCapture => {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    "Mesure d'une ancienne capture ignorée",
                );
            }
            MicrophoneMeterPresentation::Absent => {
                ui.label("Mesure microphone indisponible");
            }
            MicrophoneMeterPresentation::Silence => {
                ui.label("Silence détecté");
            }
            MicrophoneMeterPresentation::Signal {
                rms_dbfs,
                peak_dbfs,
            } => {
                ui.label(format!(
                    "Niveau micro — RMS {rms_dbfs:.1} dBFS, pic {peak_dbfs:.1} dBFS"
                ));
            }
        }
        if saturated {
            let _response =
                ui.colored_label(MICROPHONE_SATURATION_COLOR, MICROPHONE_SATURATION_LABEL);
            #[cfg(test)]
            {
                self.test_ui.microphone_saturation_badge_rect = Some(_response.rect);
            }
        }
    }

    fn microphone_gain_ui(&mut self, ui: &mut egui::Ui) {
        let unified_capture_active = self.active_unified_capture_identity().is_some();
        let gain_identity = if unified_capture_active {
            self.view.microphone_source_identity.as_deref()
        } else {
            self.view
                .microphone_source_identity
                .as_deref()
                .or_else(|| self.microphones.target_identity())
        };
        if let Some(gain_identity) = gain_identity
            && let Ok(identity) =
                whisper_core::microphone_level::MicrophoneIdentity::new(gain_identity)
        {
            let enabled = (self.view.microphone_test_active
                || self.view.direct_capture_phase.is_some()
                || unified_capture_active
                || self.view.active_job.is_none())
                && (self.view.microphone_source_identity.is_some()
                    || (!unified_capture_active && self.microphones.target_identity().is_some()));
            let mut gain = if self.view.microphone_test_active
                || self.view.direct_capture_phase.is_some()
                || unified_capture_active
            {
                self.view.microphone_gain_requested_db
            } else {
                self.paths.microphone_gain(&identity).value()
            };
            let response = ui.add_enabled(
                enabled,
                egui::Slider::new(&mut gain, -24..=24).text("Gain microphone (dB)"),
            );
            #[cfg(test)]
            {
                self.test_ui.microphone_gain_slider_enabled = Some(response.enabled());
            }
            if response.changed() {
                self.set_microphone_gain(gain);
            }
        } else {
            ui.label("Gain microphone indisponible : cible non identifiée.");
        }
    }
}

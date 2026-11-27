use super::*;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn render_parakeet_capture_ui(&mut self, ui: &mut egui::Ui) {
        let captures = self.view.parakeet_captures.clone();
        if captures.is_empty() {
            return;
        }
        if self.selected_parakeet_capture.is_none() {
            self.selected_parakeet_capture = self
                .live_request
                .as_ref()
                .map(|request| (request.job_id, request.generation))
                .filter(|identity| {
                    captures.iter().any(|capture| {
                        (capture.identity.job_id, capture.identity.generation) == *identity
                    })
                })
                .or_else(|| {
                    captures
                        .last()
                        .map(|capture| (capture.identity.job_id, capture.identity.generation))
                });
            self.selected_capture_text = CaptureTextSelection::Confirmed;
            self.automatic_draft_cache = None;
            self.automatic_draft_error = None;
        }

        let selected = self.selected_parakeet_capture.and_then(|identity| {
            captures
                .iter()
                .find(|capture| (capture.identity.job_id, capture.identity.generation) == identity)
        });
        let summary = selected.map_or_else(|| "session actuelle".to_owned(), capture_summary);
        if let Some(capture) = selected.filter(|capture| {
            matches!(
                capture.capture_state,
                whisper_core::ports::ParakeetCaptureViewState::Capturing
                    | whisper_core::ports::ParakeetCaptureViewState::Finalizing
            )
        }) {
            self.capture_live_transcript_ui(ui, capture);
        }
        if let Some(capture) = selected.filter(|capture| {
            !matches!(
                capture.capture_state,
                whisper_core::ports::ParakeetCaptureViewState::Capturing
                    | whisper_core::ports::ParakeetCaptureViewState::Finalizing
            )
        }) {
            collapse_capture_details_once(ui, capture);
        }
        egui::CollapsingHeader::new(format!("Captures Parakeet — {summary}"))
            .id_salt("parakeet_capture_details")
            .default_open(false)
            .show(ui, |ui| self.capture_details_panel(ui, &captures));
    }

    fn capture_live_transcript_ui(
        &self,
        ui: &mut egui::Ui,
        capture: &whisper_core::ports::ParakeetCaptureView,
    ) {
        if capture.confirmed_segments.is_empty() && capture.provisional_text.is_none() {
            return;
        }
        ui.group(|ui| {
            ui.strong("Transcription micro en direct");
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| {
                    for segment in &capture.confirmed_segments {
                        ui.label(segment.text.as_str());
                    }
                    if let Some(text) = capture.provisional_text.as_deref() {
                        if let Some(text) = provisional_without_confirmed_prefix(capture, text) {
                            ui.colored_label(egui::Color32::YELLOW, "En cours — non confirmé");
                            ui.label(text);
                        }
                    }
                });
        });
    }

    fn capture_details_panel(
        &mut self,
        ui: &mut egui::Ui,
        captures: &[whisper_core::ports::ParakeetCaptureView],
    ) {
        for capture in captures.iter().rev() {
            let identity = (capture.identity.job_id, capture.identity.generation);
            let name = capture
                .wav_path
                .as_deref()
                .and_then(|path| std::path::Path::new(path).file_name())
                .and_then(|name| name.to_str())
                .unwrap_or("Microphone en cours");
            let label = format!("{name} — {}", capture_state_label(capture.capture_state));
            if ui
                .selectable_label(self.selected_parakeet_capture == Some(identity), label)
                .clicked()
            {
                self.selected_parakeet_capture = Some(identity);
                self.selected_capture_text = CaptureTextSelection::Confirmed;
                self.automatic_draft_cache = None;
                self.automatic_draft_error = None;
            }
        }

        let Some(capture) = self.selected_parakeet_capture.and_then(|selected| {
            captures
                .iter()
                .find(|capture| (capture.identity.job_id, capture.identity.generation) == selected)
        }) else {
            return;
        };
        self.capture_details_ui(ui, capture);
        self.capture_automatic_final_ui(ui, capture);
        self.capture_text_selector_ui(ui, capture);
        self.capture_text_ui(ui, capture);
    }

    fn capture_details_ui(
        &mut self,
        ui: &mut egui::Ui,
        capture: &whisper_core::ports::ParakeetCaptureView,
    ) {
        ui.separator();
        ui.strong(
            capture
                .wav_path
                .as_deref()
                .and_then(|path| {
                    std::path::Path::new(path)
                        .file_name()
                        .and_then(|name| name.to_str())
                })
                .unwrap_or("Capture Parakeet"),
        );
        ui.small(format!(
            "{} — calcul demandé : {}; moteur effectif : {}",
            capture_state_label(capture.capture_state),
            capture
                .requested_compute
                .or_else(|| self
                    .live_request
                    .as_ref()
                    .filter(|request| {
                        request.job_id == capture.identity.job_id
                            && request.generation == capture.identity.generation
                    })
                    .map(|request| request.config.compute))
                .map_or("non renseigné", compute_choice_label),
            capture
                .effective_backend
                .as_deref()
                .unwrap_or("non renseigné")
        ));

        if let Some(wav) = capture
            .wav_path
            .as_deref()
            .filter(|path| path_is_file(path))
        {
            ui.label("Audio enregistré : WAV finalisé");
            copyable_path(ui, "WAV", wav);
        } else if capture.capture_state == whisper_core::ports::ParakeetCaptureViewState::Finalizing
        {
            ui.label("Arrêt en cours — finalisation du WAV et des résultats directs");
        } else if capture.capture_state == whisper_core::ports::ParakeetCaptureViewState::Failed {
            ui.label("La capture s'est terminée sans confirmation d'un WAV finalisé.");
        }
        if let Some(diagnostic) = capture.capture_diagnostic.as_deref() {
            ui.colored_label(egui::Color32::YELLOW, diagnostic);
        }
        if capture.capture_complete == Some(false) {
            ui.label("Transcription directe incomplète.");
        }

        if !capture.unresolved.is_empty() {
            egui::CollapsingHeader::new(format!(
                "{} portions restent à confirmer",
                capture.unresolved.len()
            ))
            .show(ui, |ui| {
                for range in &capture.unresolved {
                    ui.small(format!(
                        "{:.2}–{:.2} s",
                        range.start_sample as f64 / f64::from(range.sample_rate_hz),
                        range.end_sample as f64 / f64::from(range.sample_rate_hz)
                    ));
                }
            });
        }

        if let Some(path) = capture
            .direct_txt_path
            .as_deref()
            .filter(|path| path_is_file(path))
        {
            copyable_path(ui, "TXT confirmé", path);
        }
        if let Some(path) = capture
            .direct_srt_path
            .as_deref()
            .filter(|path| path_is_file(path))
        {
            copyable_path(ui, "SRT confirmé", path);
        }
        if let Some(path) = capture
            .companion_json_path
            .as_deref()
            .filter(|path| path_is_file(path))
        {
            copyable_path(ui, "JSON des confirmations et lacunes", path);
        }
    }

    fn capture_automatic_final_ui(
        &mut self,
        ui: &mut egui::Ui,
        capture: &whisper_core::ports::ParakeetCaptureView,
    ) {
        let final_view = capture.automatic_final.as_ref();
        if let Some(final_view) = final_view {
            ui.label(match final_view.status {
                whisper_core::ports::AutomaticFinalTranscriptionStatus::Pending => {
                    "Transcription finale en attente"
                }
                whisper_core::ports::AutomaticFinalTranscriptionStatus::Running => {
                    "Transcription finale en cours — non vérifiée"
                }
                whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified => {
                    "Transcription finale publiée — à relire"
                }
                whisper_core::ports::AutomaticFinalTranscriptionStatus::FailedOrUnavailable => {
                    "Transcription finale indisponible"
                }
            });
            if final_view.status == whisper_core::ports::AutomaticFinalTranscriptionStatus::Running
            {
                ui.small("Texte automatique non vérifié.");
            }
            ui.small(format!(
                "Calcul demandé : {} ; calcul effectif : {}",
                capture.requested_compute.or_else(|| {
                    (final_view.status
                        != whisper_core::ports::AutomaticFinalTranscriptionStatus::FailedOrUnavailable)
                        .then_some(final_view.requested_compute)
                }).map_or("non renseigné", compute_choice_label),
                final_view
                    .effective_backend
                    .as_deref()
                    .unwrap_or("non renseigné")
            ));
            let final_files_ready = final_view.status
                == whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified
                && path_is_file(&final_view.txt_path)
                && path_is_file(&final_view.srt_path);
            if final_files_ready && let Some(path) = path_if_file(&final_view.txt_path) {
                copyable_path(ui, "TXT publié — à relire", path);
            }
            if final_files_ready && let Some(path) = path_if_file(&final_view.srt_path) {
                copyable_path(ui, "SRT publié — à relire", path);
            }
            if final_files_ready
                && ui
                    .button("Lire la transcription finale — à relire")
                    .clicked()
            {
                match std::fs::read_to_string(&final_view.txt_path) {
                    Ok(text) => {
                        self.automatic_draft_cache = Some((
                            (capture.identity.job_id, capture.identity.generation),
                            final_view.txt_path.clone(),
                            text,
                        ));
                        self.automatic_draft_error = None;
                        self.selected_capture_text = CaptureTextSelection::AutomaticDraft;
                    }
                    Err(error) => {
                        self.automatic_draft_error = Some(format!(
                            "Lecture de la transcription finale impossible : {error}"
                        ))
                    }
                }
            }
            if let Some(diagnostic) = final_view.diagnostic.as_deref() {
                ui.colored_label(egui::Color32::YELLOW, diagnostic);
            }
            if final_view.status
                == whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified
                && !final_files_ready
            {
                ui.colored_label(egui::Color32::YELLOW, "Le statut de publication est terminé, mais les fichiers TXT/SRT attendus ne sont pas tous accessibles.");
            }
        }
    }

    fn capture_text_selector_ui(
        &mut self,
        ui: &mut egui::Ui,
        capture: &whisper_core::ports::ParakeetCaptureView,
    ) {
        let final_view = capture.automatic_final.as_ref();
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    self.selected_capture_text == CaptureTextSelection::Confirmed,
                    "Confirmé en direct",
                )
                .clicked()
            {
                self.selected_capture_text = CaptureTextSelection::Confirmed;
            }
            let final_available = final_view.is_some_and(|view| {
                view.status
                    == whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified
                    && path_is_file(&view.txt_path)
                    && path_is_file(&view.srt_path)
            });
            if final_available
                && ui
                    .selectable_label(
                        self.selected_capture_text == CaptureTextSelection::AutomaticDraft,
                        "Transcription finale — à relire",
                    )
                    .clicked()
            {
                self.selected_capture_text = CaptureTextSelection::AutomaticDraft;
                if let Some(view) = final_view
                    && path_is_file(&view.txt_path)
                    && !self
                        .automatic_draft_cache
                        .as_ref()
                        .is_some_and(|(identity, path, _)| {
                            *identity == (capture.identity.job_id, capture.identity.generation)
                                && path == &view.txt_path
                        })
                {
                    match std::fs::read_to_string(&view.txt_path) {
                        Ok(text) => {
                            self.automatic_draft_cache = Some((
                                (capture.identity.job_id, capture.identity.generation),
                                view.txt_path.clone(),
                                text,
                            ))
                        }
                        Err(error) => {
                            self.automatic_draft_error = Some(format!(
                                "Lecture de la transcription finale impossible : {error}"
                            ))
                        }
                    }
                }
            }
        });
    }

    fn capture_text_ui(
        &mut self,
        ui: &mut egui::Ui,
        capture: &whisper_core::ports::ParakeetCaptureView,
    ) {
        let final_view = capture.automatic_final.as_ref();
        match self.selected_capture_text {
            CaptureTextSelection::Confirmed => {
                ui.label("Confirmé en direct — stable selon l'algorithme, non relu");
                let text = capture
                    .confirmed_segments
                    .iter()
                    .map(|segment| segment.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        ui.label(if text.is_empty() {
                            "Aucun segment confirmé pour cette capture."
                        } else {
                            &text
                        });
                    });
                if capture.capture_state == whisper_core::ports::ParakeetCaptureViewState::Capturing
                    && let Some(text) = capture.provisional_text.as_deref()
                {
                    let provisional = provisional_without_confirmed_prefix(capture, text);
                    if let Some(provisional) = provisional {
                        ui.label("Texte provisoire — peut changer");
                        ui.label(provisional);
                    } else {
                        ui.small("Une hypothèse recouvre un bloc confirmé ; son contenu non séparable est masqué pour éviter les doublons.");
                    }
                }
            }
            CaptureTextSelection::AutomaticDraft => {
                ui.label("Transcription finale publiée — non vérifiée, à relire");
                let expected = final_view
                    .map(|view| view.txt_path.as_str())
                    .unwrap_or_default();
                if let Some((identity, path, text)) = self.automatic_draft_cache.as_ref()
                    && *identity == (capture.identity.job_id, capture.identity.generation)
                    && path == expected
                {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| {
                            ui.label(text.as_str());
                        });
                }
            }
        }
        if let Some(error) = self.automatic_draft_error.as_deref() {
            ui.colored_label(egui::Color32::YELLOW, error);
        }
    }
}

fn collapse_capture_details_once(
    ui: &egui::Ui,
    capture: &whisper_core::ports::ParakeetCaptureView,
) {
    let header_id = ui.make_persistent_id("parakeet_capture_details");
    let applied_id = header_id.with((
        "collapsed_after_capture",
        capture.identity.job_id,
        capture.identity.generation,
    ));
    let already_applied = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(applied_id).unwrap_or(false));
    if already_applied {
        return;
    }
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        header_id,
        false,
    );
    state.set_open(false);
    state.store(ui.ctx());
    ui.ctx().data_mut(|data| data.insert_temp(applied_id, true));
}

fn capture_summary(capture: &whisper_core::ports::ParakeetCaptureView) -> String {
    use whisper_core::ports::AutomaticFinalTranscriptionStatus as Status;

    let status = capture
        .automatic_final
        .as_ref()
        .map(|final_view| match final_view.status {
            Status::Pending => "résultat en attente",
            Status::Running => "transcription en cours",
            Status::ProducedUnverified => "transcription publiée, à relire",
            Status::FailedOrUnavailable => "transcription indisponible",
        })
        .unwrap_or_else(|| capture_state_label(capture.capture_state));
    status.to_owned()
}

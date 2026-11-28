#[test]
fn enqueue_then_stop_still_targets_the_live_identity() {
    let recorder = RecordingApplication::default();
    let mut app = DesktopApp::new(recorder.clone());
    let live = (JobId(20), Generation::first());
    app.active_identity = Some(live);
    app.start_import();
    assert_eq!(app.active_identity, Some(live));
    assert!(matches!(
        recorder.0.borrow().first(),
        Some(AppCommand::StartImport { .. })
    ));
    app.stop_active();
    assert_eq!(
        recorder.0.borrow().last(),
        Some(&AppCommand::Stop {
            job_id: live.0,
            generation: live.1,
        })
    );
}

#[test]
fn import_uses_selected_gpu() {
    let recorder = RecordingApplication::default();
    let mut app = DesktopApp::new(recorder.clone());
    assert_eq!(app.compute_choice, ComputeChoice::Cpu);
    app.compute_choice = ComputeChoice::Gpu;
    app.start_import();
    assert!(matches!(
        recorder.0.borrow().first(),
        Some(AppCommand::StartImport { request })
            if request.config.compute == ComputeChoice::Gpu
    ));
}

#[test]
fn import_only_admits_without_requesting_calculation() {
    let recorder = RecordingApplication::default();
    let mut app = DesktopApp::new(recorder.clone());

    app.import_audio_only();

    assert!(matches!(
        recorder.0.borrow().as_slice(),
        [AppCommand::EnqueueImport { .. }]
    ));
}

#[test]
fn visible_import_buttons_dispatch_distinct_intents() {
    let context = eframe::egui::Context::default();
    let recorder = RecordingApplication::default();
    let mut app = DesktopApp::new(recorder.clone());
    app.paths.audio = "source.wav".into();
    app.paths.destination = "archive".into();
    render_desktop_frame(&context, &mut app, Vec::new());
    let transcribe = app.test_ui.transcribe_button_rect.unwrap().center();
    click_desktop_button(&context, &mut app, transcribe);
    assert!(
        recorder
            .0
            .borrow()
            .iter()
            .any(|command| matches!(command, AppCommand::StartImport { .. }))
    );
    assert!(
        !recorder
            .0
            .borrow()
            .iter()
            .any(|command| matches!(command, AppCommand::EnqueueImport { .. }))
    );

    let recorder = RecordingApplication::default();
    let mut app = DesktopApp::new(recorder.clone());
    app.paths.audio = "source.wav".into();
    app.paths.destination = "archive".into();
    render_desktop_frame(&context, &mut app, Vec::new());
    let import_menu = app.test_ui.import_only_button_rect.unwrap().center();
    click_desktop_button(&context, &mut app, import_menu);
    render_desktop_frame(&context, &mut app, Vec::new());
    let import_only = app.test_ui.import_only_button_rect.unwrap().center();
    click_desktop_button(&context, &mut app, import_only);
    assert!(
        recorder
            .0
            .borrow()
            .iter()
            .any(|command| matches!(command, AppCommand::EnqueueImport { .. }))
    );
    assert!(
        !recorder
            .0
            .borrow()
            .iter()
            .any(|command| matches!(command, AppCommand::StartImport { .. }))
    );
}

fn render_desktop_frame(
    context: &eframe::egui::Context,
    app: &mut DesktopApp<RecordingApplication>,
    events: Vec<eframe::egui::Event>,
) {
    let input = eframe::egui::RawInput {
        screen_rect: Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(1200.0, 3000.0),
        )),
        events,
        ..Default::default()
    };
    let _ = context.run_ui(input, |ui| app.show_ui(ui));
}

fn click_desktop_button(
    context: &eframe::egui::Context,
    app: &mut DesktopApp<RecordingApplication>,
    position: eframe::egui::Pos2,
) {
    for pressed in [true, false] {
        render_desktop_frame(
            context,
            app,
            vec![
                eframe::egui::Event::PointerMoved(position),
                eframe::egui::Event::PointerButton {
                    pos: position,
                    button: eframe::egui::PointerButton::Primary,
                    pressed,
                    modifiers: eframe::egui::Modifiers::default(),
                },
            ],
        );
    }
}

#[test]
fn effective_backend_is_bound_to_the_active_capture_and_its_final_transcription() {
    let stale_id = JobId(896);
    let active_id = JobId(897);
    let generation = Generation::first();
    let mut view = AppView::default();
    view.active_job = Some((active_id, JobState::Running));
    view.active_generation = Some(generation);
    view.parakeet_captures
        .push(test_parakeet_capture(stale_id, generation, Some("CUDA0")));
    view.parakeet_captures
        .push(test_parakeet_capture(active_id, generation, Some("CPU")));
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    let context = egui::Context::default();
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 720.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(header.iter().any(|(text, _)| text.contains("CPU")));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));

    let unknown_id = JobId(898);
    let mut view = AppView::default();
    view.active_job = Some((unknown_id, JobState::Running));
    view.active_generation = Some(generation);
    view.parakeet_captures
        .push(test_parakeet_capture(stale_id, generation, Some("CUDA0")));
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.route_availability = Some(Default::default());
    app.compute_choice = ComputeChoice::Auto;
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 720.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(
        header.iter().any(|(text, _)| text.contains("Indisponible")),
        "header={header:?}, engine_badge={:?}, selected_model={:?}, selectable={}, routes={:?}, compute={:?}",
        app.engine_badge_for_diagnostics(),
        app.selection.model,
        app.selected_model_is_selectable(),
        app.route_availability,
        app.compute_choice,
    );
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));
    let available = DesktopApp::new(QueueAdmissionApplication::new(AppView::default()));
    let (label, accessible) = available.engine_badge_for_diagnostics();
    assert_eq!(label, "Prêt");
    assert!(accessible.contains("Moteur disponible"));
    assert!(!accessible.contains("Moteur effectif"));
    let mut current = test_parakeet_capture(active_id, generation, Some("CUDA0"));
    current.automatic_final_identity = Some((active_id, generation));
    current.automatic_final = Some(test_automatic_final("CPU"));
    let mut view = AppView::default();
    view.active_job = Some((active_id, JobState::Finalizing));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(current);
    view.automatic_final_transcription = Some(test_automatic_final("CPU"));
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 720.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(header.iter().any(|(text, _)| text.contains("CPU")));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));
}

#[test]
fn linked_automatic_final_uses_its_own_job_identity_for_effective_backend() {
    let capture_id = JobId(701);
    let final_id = JobId(702);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(capture_id, generation, Some("CUDA0"));
    capture.automatic_final_identity = Some((final_id, generation));
    capture.automatic_final = Some(test_automatic_final("CPU"));
    let mut view = AppView::default();
    view.active_job = Some((final_id, JobState::Finalizing));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    view.automatic_final_transcription = Some(test_automatic_final("CPU"));
    let context = eframe::egui::Context::default();
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(header.iter().any(|(text, _)| text.contains("CPU")));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));
}

#[test]
fn completed_capture_shows_backend_of_its_running_automatic_final() {
    let capture_id = JobId(701);
    let final_id = JobId(702);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(capture_id, generation, Some("CUDA0"));
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture.capture_complete = Some(true);
    capture.automatic_final_identity = Some((final_id, generation));
    let mut final_view = test_automatic_final("CPU");
    final_view.status = whisper_core::ports::AutomaticFinalTranscriptionStatus::Running;
    capture.automatic_final = Some(final_view.clone());

    let mut view = AppView::default();
    view.active_job = Some((capture_id, JobState::Complete));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    view.automatic_final_transcription = Some(final_view);

    let context = eframe::egui::Context::default();
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(header.iter().any(|(text, _)| text.contains("CPU")));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));
}

#[test]
fn wide_layout_uses_balanced_cards_and_full_width_history_rows() {
    let context = eframe::egui::Context::default();
    let mut view = AppView::default();
    view.history
        .push(whisper_core::application::ArchiveHistoryItem {
            job_id: JobId(703),
            generation: Generation::first(),
            complete: true,
            source_sha256: "digest".into(),
            source_path: Some(r"C:\Audio\sample.wav".into()),
            text_path: Some(r"C:\Output\sample.txt".into()),
            display_name: None,
            first_sentence_preview: None,
            output_directory: Some(r"C:\Output".into()),
            diagnostic: None,
            live_recovery: None,
        });
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.paths.audio = r"C:\Audio\sample.wav".into();
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 1400.0), Vec::new());
    let import = app.test_ui.import_actions_rect.unwrap();
    let microphone = app.test_ui.microphone_controls_rect.unwrap();
    assert!((import.height() - microphone.height()).abs() <= 1.0);
    let field = app.test_ui.audio_source_field_rect.unwrap();
    assert!(field.width() >= (import.width() - 32.0) * 0.8);
    let start = app.test_ui.live_start_button_rect.unwrap();
    assert!(start.width() <= microphone.width() * 0.4);
    assert!((start.center().x - microphone.center().x).abs() < 2.0);
    let history_rows: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect)
                if rect.fill == egui::Color32::from_rgb(16, 26, 44)
                    && rect.rect.width() > 1000.0 =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .collect();
    assert!(history_rows.iter().any(|rect| rect.width() >= 1400.0));
}

#[test]
fn advanced_gpu_warning_has_painted_contrast_in_both_themes() {
    let panel = egui::Color32::from_rgb(10, 17, 34);
    let foreground = egui::Color32::YELLOW;
    assert!(color_contrast(foreground, panel) >= 4.5);
    for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
        let context = egui::Context::default();
        context.set_visuals(visuals);
        let mut app = DesktopApp::with_startup_compute(
            RecordingApplication::default(),
            ComputeChoice::Cpu,
            Some("GPU indisponible : test de contraste".into()),
        );
        app.advanced_settings_open = true;
        let output =
            render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 1200.0), Vec::new());
        let texts = rendered_texts(&output);
        assert!(
            texts
                .iter()
                .any(|(text, _)| text.contains("GPU indisponible pour la transcription"))
        );
        let painted_warning = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => {
                text.galley
                    .job
                    .text
                    .contains("GPU indisponible pour la transcription")
                    && text
                        .galley
                        .job
                        .sections
                        .iter()
                        .any(|section| section.format.color == foreground)
                    && output
                        .shapes
                        .iter()
                        .any(|background| match &background.shape {
                            egui::Shape::Rect(rect) => {
                                rect.fill == panel && rect.rect.contains(text.pos)
                            }
                            _ => false,
                        })
            }
            _ => false,
        });
        assert!(
            painted_warning,
            "warning text and navy panel must both be painted"
        );
    }
}

fn color_contrast(first: egui::Color32, second: egui::Color32) -> f32 {
    fn luminance(color: egui::Color32) -> f32 {
        let channels = [color.r(), color.g(), color.b()].map(|channel| {
            let value = f32::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2]
    }
    let first = luminance(first);
    let second = luminance(second);
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn test_parakeet_capture(
    job_id: JobId,
    generation: Generation,
    effective_backend: Option<&str>,
) -> whisper_core::ports::ParakeetCaptureView {
    whisper_core::ports::ParakeetCaptureView {
        identity: whisper_core::ports::ParakeetCaptureIdentity {
            job_id,
            generation,
            session_id: 1,
        },
        wav_path: None,
        direct_txt_path: None,
        direct_srt_path: None,
        companion_json_path: None,
        confirmed_segments: Vec::new(),
        provisional_text: None,
        provisional_range: None,
        provisional_sequence: None,
        unresolved: Vec::new(),
        capture_state: whisper_core::ports::ParakeetCaptureViewState::Capturing,
        capture_complete: None,
        capture_diagnostic: None,
        requested_compute: Some(ComputeChoice::Gpu),
        effective_backend: effective_backend.map(str::to_owned),
        effective_gpu_identity: None,
        automatic_final: None,
        automatic_final_identity: None,
    }
}

fn test_automatic_final(
    effective_backend: &str,
) -> whisper_core::ports::AutomaticFinalTranscriptionView {
    whisper_core::ports::AutomaticFinalTranscriptionView {
        status: whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified,
        txt_path: "archive/result.txt".into(),
        srt_path: "archive/result.srt".into(),
        model_sha256: [3; 32],
        requested_compute: ComputeChoice::Auto,
        effective_backend: Some(effective_backend.into()),
        diagnostic: None,
    }
}

#[derive(Clone, Default)]
struct Cycle2FolderOpener(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl whisper_core::ports::FolderOpenerPort for Cycle2FolderOpener {
    fn open_folder(&self, path: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_owned());
        Ok(())
    }
}

#[test]
fn imported_queue_source_link_opens_parent_or_shows_the_parent_error() {
    let executable = std::env::current_exe().expect("test executable");
    let expected_parent = executable.parent().expect("executable parent");
    let mut entry = queue_entry(JobId(899), 1);
    entry.request.source_path = executable.to_string_lossy().into_owned();
    let mut view = AppView::default();
    view.queue.push(entry);
    let recorder = QueueAdmissionApplication::new(view);
    let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = DesktopApp::new(recorder)
        .with_folder_opener(Box::new(Cycle2FolderOpener(std::sync::Arc::clone(&opened))));
    let context = egui::Context::default();
    let size = egui::vec2(1190.0, 1400.0);
    let output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let source_name = executable.file_name().unwrap().to_string_lossy();
    let source_link = text_position(&rendered_texts(&output), &source_name);
    click_cycle2_point(&context, &mut app, size, source_link);
    std::thread::yield_now();
    assert_eq!(
        opened.lock().unwrap().as_slice(),
        [expected_parent.to_string_lossy().as_ref()]
    );

    let missing = std::env::temp_dir()
        .join(format!("whisper-queue-missing-{}", std::process::id()))
        .join("source.wav");
    let mut entry = queue_entry(JobId(900), 2);
    entry.request.source_path = missing.to_string_lossy().into_owned();
    let mut view = AppView::default();
    view.queue.push(entry);
    let opened_missing = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view)).with_folder_opener(
        Box::new(Cycle2FolderOpener(std::sync::Arc::clone(&opened_missing))),
    );
    let output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let missing_name = missing.file_name().unwrap().to_string_lossy();
    let missing_link = text_position(&rendered_texts(&output), &missing_name);
    click_cycle2_point(&context, &mut app, size, missing_link);
    let output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(
        rendered_texts(&output)
            .iter()
            .any(|(text, _)| text.contains("Dossier parent introuvable"))
    );
    assert!(opened_missing.lock().unwrap().is_empty());
}

#[test]
fn warning_error_and_status_text_meet_contrast_in_both_themes() {
    for (dark, background) in [
        (true, egui::Color32::from_rgb(22, 33, 54)),
        (false, egui::Color32::WHITE),
    ] {
        let context = egui::Context::default();
        context.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let mut view = AppView::default();
        view.message = Some("CPU prend le relais après l’indisponibilité GPU.".into());
        view.diagnostics_degraded = true;
        view.active_job = Some((JobId(901), JobState::Complete));
        view.last_result = Some("Transcription publiée avec succès".into());
        view.history = vec![
            whisper_core::ports::ArchiveHistoryItem {
                job_id: JobId(902),
                generation: Generation::first(),
                complete: true,
                source_sha256: "history-complete".into(),
                source_path: None,
                text_path: None,
                display_name: None,
                first_sentence_preview: None,
                output_directory: None,
                diagnostic: None,
                live_recovery: None,
            },
            whisper_core::ports::ArchiveHistoryItem {
                job_id: JobId(903),
                generation: Generation::first(),
                complete: false,
                source_sha256: "history-recoverable".into(),
                source_path: None,
                text_path: None,
                display_name: None,
                first_sentence_preview: None,
                output_directory: None,
                diagnostic: None,
                live_recovery: None,
            },
        ];
        let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
        let output =
            render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 1800.0), Vec::new());
        let styles = rendered_text_colors(&output);
        for (text, expected) in [
            ("CPU prend le relais", "warning"),
            ("Les diagnostics locaux sont indisponibles", "error"),
            ("Transcription publiée avec succès", "success"),
            ("Publiée", "success"),
            ("Récupérable", "warning"),
        ] {
            let color = styles
                .iter()
                .find(|(rendered, _)| rendered.contains(text))
                .map(|(_, color)| *color)
                .unwrap_or_else(|| panic!("missing rendered {expected} text: {text}"));
            assert!(
                contrast_ratio(color, background) >= 4.5,
                "{expected} text {text:?} contrast {} in dark={dark}",
                contrast_ratio(color, background)
            );
        }
    }
}

fn rendered_text_colors(output: &egui::FullOutput) -> Vec<(String, egui::Color32)> {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => text
                .galley
                .job
                .sections
                .first()
                .map(|section| (text.galley.job.text.to_string(), section.format.color)),
            _ => None,
        })
        .collect()
}

fn contrast_ratio(first: egui::Color32, second: egui::Color32) -> f32 {
    let first = relative_luminance(first);
    let second = relative_luminance(second);
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn relative_luminance(color: egui::Color32) -> f32 {
    let channel = |value: u8| {
        let value = f32::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

fn rendered_header_texts(
    output: &egui::FullOutput,
    header: egui::Rect,
) -> Vec<(String, egui::Pos2)> {
    rendered_texts(output)
        .into_iter()
        .filter(|(_, position)| header.contains(*position))
        .collect()
}

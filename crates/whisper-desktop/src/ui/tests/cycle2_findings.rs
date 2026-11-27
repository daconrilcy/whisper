#[test]
fn responsive_primary_cards_and_header_controls_match_logical_viewports() {
    for (size, stacked) in [
        (egui::vec2(1024.0, 720.0), true),
        (egui::vec2(1190.0, 720.0), true),
        (egui::vec2(1536.0, 864.0), false),
    ] {
        let context = egui::Context::default();
        let mut app = DesktopApp::new(RecordingApplication::default());
        render_cycle2_frame(&context, &mut app, size, Vec::new());

        let import = app.test_ui.import_actions_rect.unwrap();
        let microphone = app.test_ui.microphone_controls_rect.unwrap();
        let live_start = app.test_ui.live_start_button_rect.unwrap();
        assert!(microphone.contains_rect(live_start));
        assert!(!import.contains_rect(live_start));
        if stacked {
            assert_eq!(import.min.x, microphone.min.x);
            assert!(import.max.y <= microphone.min.y);
        } else {
            assert!(import.center().x < microphone.center().x);
            assert!(import.min.y < microphone.max.y);
        }
        let header = app.test_ui.main_header_rect.unwrap();
        let settings = app.test_ui.advanced_settings_button_rect.unwrap();
        assert!(header.contains_rect(settings));
        assert!(!app.test_ui.advanced_settings_visible);
    }
    assert_eq!(crate::MINIMUM_WINDOW_SIZE, [960.0, 640.0]);
}

#[test]
fn import_menu_header_and_idle_microphone_card_show_their_primary_content() {
    let context = egui::Context::default();
    let mut app = DesktopApp::new(RecordingApplication::default());
    app.paths.audio = "source.wav".into();
    app.paths.destination = "archive".into();
    let size = egui::vec2(1190.0, 864.0);
    let output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let texts = rendered_texts(&output);
    for expected in [
        "Importer un fichier audio",
        "Choisissez un fichier WAV ou MP3 à transcrire localement.",
        "Importer et transcrire",
        "Microphone",
        "Démarrer le micro",
        "Spectre après gain",
    ] {
        assert!(
            texts.iter().any(|(text, _)| text.contains(expected)),
            "{expected}"
        );
    }
    let import = app.test_ui.import_actions_rect.unwrap();
    let microphone = app.test_ui.microphone_controls_rect.unwrap();
    assert!(
        texts
            .iter()
            .find(|(text, _)| text.contains("Importer et transcrire"))
            .is_some_and(|(_, position)| import.contains(*position))
    );
    assert!(
        texts
            .iter()
            .find(|(text, _)| text.contains("Démarrer le micro"))
            .is_some_and(|(_, position)| microphone.contains(*position))
    );
    assert!(
        !texts
            .iter()
            .any(|(text, _)| text.contains("Dossier de sortie"))
    );
    app.advanced_settings_open = true;
    render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(app.test_ui.advanced_settings_visible);
    let settings = render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(
        rendered_texts(&settings)
            .iter()
            .any(|(text, _)| text.contains("Ouvrir le dossier de sortie"))
    );
    let import_title_y = text_position(&texts, "Importer un fichier audio").y;
    let source_y = text_position(&texts, "Fichier audio").y;
    let primary_y = text_position(&texts, "Importer et transcrire").y;
    assert!(import_title_y < source_y && source_y < primary_y);

    let menu_button = app.test_ui.import_only_button_rect.unwrap().center();
    click_cycle2_point(&context, &mut app, size, menu_button);
    let menu_output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(
        rendered_texts(&menu_output)
            .iter()
            .any(|(text, _)| text.contains("Importer seulement"))
    );
}

#[test]
fn idle_spectrum_keeps_64_navy_tracks_visible_in_both_themes() {
    for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
        let dark_mode = visuals.dark_mode;
        let track = if dark_mode {
            egui::Color32::from_rgb(58, 77, 105)
        } else {
            egui::Color32::from_rgb(193, 205, 223)
        };
        let context = egui::Context::default();
        context.set_visuals(visuals);
        let mut app = DesktopApp::new(RecordingApplication::default());
        let output = render_cycle2_frame(&context, &mut app, egui::vec2(1190.0, 864.0), Vec::new());
        let tracks = output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => rect.fill == track && rect.rect.height() == 26.0,
                _ => false,
            })
            .count();
        assert_eq!(tracks, 64);
        let card = if dark_mode {
            egui::Color32::from_rgb(20, 40, 68)
        } else {
            egui::Color32::WHITE
        };
        assert!(color_contrast(track, card) >= 1.6);
        let texts = rendered_texts(&output);
        for removed in [
            "64 bandes",
            "−120 à 0 dBFS/Hz",
            "0 Hz",
            "Nyquist",
            "En attente d’une mesure microphone",
        ] {
            assert!(
                !texts.iter().any(|(text, _)| text.contains(removed)),
                "{removed}"
            );
        }
    }
}

#[test]
fn gpu_inventory_diagnostics_are_summarized_on_the_page_and_expanded_in_settings() {
    let raw_inventory_error = "Transport GPU interrompu : collecte impossible";
    let inventory = gpu_inventory_response(Ok(GpuCollection {
        observations: vec![gpu_observation()],
        error: Some(raw_inventory_error.into()),
    }));
    let worker_error = "GPU indisponible : WorkerExited during initialization";
    let mut app = DesktopApp::with_startup_compute(
        RecordingApplication::default(),
        ComputeChoice::Cpu,
        Some(worker_error.into()),
    )
    .with_gpu_inventory(inventory);
    let context = egui::Context::default();
    context.all_styles_mut(|style| style.animation_time = 0.0);
    let size = egui::vec2(1190.0, 1200.0);
    let main_output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let main_text = rendered_texts(&main_output);
    assert!(
        main_text
            .iter()
            .any(|(text, _)| text.contains("GPU indisponible pour la transcription"))
    );
    assert!(
        main_text
            .iter()
            .any(|(text, _)| text.contains("WorkerExited during initialization"))
    );
    assert!(
        !main_text
            .iter()
            .any(|(text, _)| text.contains(raw_inventory_error))
    );

    app.advanced_settings_open = true;
    let settings_output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let settings_text = rendered_texts(&settings_output);
    let details = text_position(&settings_text, "Détails de la détection GPU");
    click_cycle2_point(&context, &mut app, size, details);
    let expanded = render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(
        rendered_texts(&expanded)
            .iter()
            .any(|(text, _)| text.contains(raw_inventory_error))
    );
}

#[test]
fn history_uses_display_name_and_preview_without_technical_metadata() {
    let mut view = AppView::default();
    view.history
        .push(whisper_core::application::ArchiveHistoryItem {
            job_id: JobId(895),
            generation: Generation::first(),
            complete: true,
            source_sha256: "source-digest-must-not-be-shown".into(),
            source_path: Some(r"C:\Audio\interview.wav".into()),
            text_path: Some(r"C:\Output\interview.txt".into()),
            display_name: None,
            first_sentence_preview: Some("A first sentence.".into()),
            output_directory: Some(r"C:\Output".into()),
            diagnostic: None,
            live_recovery: None,
        });
    let context = egui::Context::default();
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 1400.0), Vec::new());
    let texts = rendered_texts(&output);
    for expected in [
        "interview.wav",
        "A first sentence.",
        "Ouvrir le fichier audio",
        "Ouvrir le dossier des résultats",
        "Publiée",
    ] {
        assert!(texts.iter().any(|(text, _)| text.contains(expected)));
    }
    assert!(!texts.iter().any(|(text, _)| {
        text.contains("source-digest-must-not-be-shown")
            || text.contains("interview.txt")
            || text.contains("exports/interview.srt")
            || text.contains("Métadonnée d’export")
            || text.contains("durée :")
            || text.contains("Extrait :")
    }));
}

#[test]
fn advanced_settings_gear_opens_and_closes_the_panel() {
    let context = egui::Context::default();
    let mut app = DesktopApp::new(RecordingApplication::default());
    let size = egui::vec2(1024.0, 720.0);
    render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(!app.advanced_settings_open);

    let gear = app.test_ui.advanced_settings_button_rect.unwrap().center();
    click_cycle2_point(&context, &mut app, size, gear);
    assert!(app.advanced_settings_open);
    assert!(app.test_ui.advanced_settings_visible);

    let gear = app.test_ui.advanced_settings_button_rect.unwrap().center();
    click_cycle2_point(&context, &mut app, size, gear);
    assert!(!app.advanced_settings_open);
    assert!(!app.test_ui.advanced_settings_visible);
}

#[test]
fn persistent_header_keeps_stop_visible_during_capture_and_finalization() {
    for size in [egui::vec2(1024.0, 720.0), egui::vec2(1536.0, 864.0)] {
        let job_id = JobId(890);
        let generation = Generation::first();
        for state in [JobState::Running, JobState::Capturing, JobState::Finalizing] {
            let context = egui::Context::default();
            let mut view = AppView::default();
            view.active_job = Some((job_id, state));
            view.active_generation = Some(generation);
            let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
            app.active_identity = Some((job_id, generation));
            app.live_request = Some(test_live_request(job_id, generation));
            render_cycle2_frame(&context, &mut app, size, Vec::new());
            let header = app.test_ui.main_header_rect.expect("persistent header");
            let stop = app.test_ui.live_stop_button_rect
                .expect("stop action remains in header");
            assert!(header.contains_rect(stop));
            assert!(stop.is_positive());
        }

        let context = egui::Context::default();
        let mut view = AppView::default();
        view.active_job = Some((job_id, JobState::Complete));
        view.last_result = Some("Transcription publiée".into());
        let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
        render_cycle2_frame(&context, &mut app, size, Vec::new());
        assert!(app.test_ui.main_header_rect.unwrap().is_positive());
    }
}

#[test]
fn imported_queue_entries_remain_actionable_while_another_job_runs() {
    let active = JobId(891);
    let first = queue_entry(JobId(892), 1);
    let second = queue_entry(JobId(893), 2);
    let mut view = AppView::default();
    view.active_job = Some((active, JobState::Running));
    view.active_generation = Some(Generation::first());
    view.queue = vec![first, second];
    let recorder = QueueAdmissionApplication::new(view);
    let commands = Rc::clone(&recorder.commands);
    let candidates = Rc::clone(&recorder.candidates);
    let gpu = GpuInventoryApp::new(Box::new(ReadyGpuInventoryPort));
    let mut app = DesktopApp::new(recorder).with_gpu_inventory(gpu);
    app.active_identity = Some((active, Generation::first()));
    app.compute_choice = ComputeChoice::Gpu;
    let context = egui::Context::default();
    let size = egui::vec2(1536.0, 864.0);
    render_cycle2_frame(&context, &mut app, size, Vec::new());

    let first_button = queued_process_button(&app, JobId(892));
    let second_button = queued_process_button(&app, JobId(893));
    assert!(first_button.2 && second_button.2);
    click_cycle2_point(&context, &mut app, size, first_button.1.center());
    assert_eq!(app.active_identity, Some((active, Generation::first())));
    render_cycle2_frame(&context, &mut app, size, Vec::new());
    let second_button = queued_process_button(&app, JobId(893));
    assert!(
        second_button.2,
        "one pending intent must not block its peer"
    );
    click_cycle2_point(&context, &mut app, size, second_button.1.center());
    assert_eq!(app.active_identity, Some((active, Generation::first())));

    let commands = commands.borrow();
    let processed = commands
        .iter()
        .filter_map(|command| match command {
            AppCommand::ProcessQueued { request } => Some(request),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        processed
            .iter()
            .map(|request| request.job_id)
            .collect::<Vec<_>>(),
        [JobId(892), JobId(893)]
    );
    assert!(
        processed
            .iter()
            .all(|request| request.config.compute == ComputeChoice::Gpu)
    );
    let candidates = candidates.borrow();
    assert_eq!(
        candidates
            .iter()
            .map(|(job_id, _, _)| *job_id)
            .collect::<Vec<_>>(),
        [JobId(892), JobId(893)]
    );
    assert!(candidates.iter().all(|(_, generation, candidate)| {
        *generation == Generation::first()
            && candidate
                .as_ref()
                .is_some_and(|proof| proof.pnp_instance_id == "gpu:test")
    }));
}

#[test]
fn audio_source_remains_editable_and_transcribable_while_another_job_runs() {
    let active = JobId(894);
    let mut view = AppView::default();
    view.active_job = Some((active, JobState::Running));
    view.active_generation = Some(Generation::first());
    let recorder = QueueAdmissionApplication::new(view);
    let commands = Rc::clone(&recorder.commands);
    let mut app = DesktopApp::new(recorder);
    app.active_identity = Some((active, Generation::first()));
    app.paths.destination = "archive".into();
    let context = egui::Context::default();
    let size = egui::vec2(1024.0, 720.0);

    render_cycle2_frame(&context, &mut app, size, Vec::new());
    assert!(!app.advanced_settings_open);
    let source = app.test_ui.audio_source_field_rect
        .expect("audio source in import card");
    let card = app.test_ui.import_actions_rect.expect("import card");
    assert!(card.contains_rect(source));
    assert!(source.is_positive());
    click_cycle2_point(&context, &mut app, size, source.center());
    render_cycle2_frame(
        &context,
        &mut app,
        size,
        vec![egui::Event::Text("source-b.wav".into())],
    );
    assert_eq!(app.paths.audio, "source-b.wav");

    let transcribe = app.test_ui.transcribe_button_rect.expect("transcribe action");
    click_cycle2_point(&context, &mut app, size, transcribe.center());
    assert_eq!(app.view.active_job, Some((active, JobState::Running)));
    assert!(commands.borrow().iter().any(|command| matches!(
        command,
        AppCommand::StartImport { request } if request.source_path == "source-b.wav"
    )));
}

fn queued_process_button(
    app: &DesktopApp<QueueAdmissionApplication>,
    job_id: JobId,
) -> (JobId, egui::Rect, bool) {
    app.test_ui.queue_process_button_rects
        .iter()
        .find(|(actual, _, _)| *actual == job_id)
        .copied()
        .expect("queue action rendered")
}

fn queue_entry(job_id: JobId, sequence: u64) -> whisper_core::ports::ImportQueueEntry {
    whisper_core::ports::ImportQueueEntry {
        sequence,
        request: ImportRequest {
            strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id,
            generation: Generation::first(),
            source_path: format!("{job_id:?}.wav"),
            source_sha256: Some([1; 32]),
            source_samples: Some(16_000),
            model_path: "model.bin".into(),
            model_sha256: [2; 32],
            destination: "archive".into(),
            config: JobConfig {
                language: whisper_core::LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        },
        status: whisper_core::ports::ImportQueueStatus::Imported,
        intent: None,
        intent_order: None,
    }
}

fn test_live_request(job_id: JobId, generation: Generation) -> whisper_core::LiveRequest {
    whisper_core::LiveRequest {
        job_id,
        generation,
        model_path: "model.bin".into(),
        model_sha256: [2; 32],
        destination: "archive".into(),
        group_offset_samples: 0,
        auto_stop_after_speech_samples: None,
        microphone: MicrophoneChoice::WindowsDefault,
        microphone_gain_db: 0,
        config: JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    }
}

fn render_cycle2_frame(
    context: &egui::Context,
    app: &mut DesktopApp<impl Application>,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    context.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| app.show_ui(ui));
    })
}

fn rendered_texts(output: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.job.text.to_string(),
                text.pos + text.galley.size() * 0.5,
            )),
            _ => None,
        })
        .collect()
}

fn text_position(texts: &[(String, egui::Pos2)], expected: &str) -> egui::Pos2 {
    texts
        .iter()
        .find(|(text, _)| text.contains(expected))
        .map(|(_, position)| *position)
        .unwrap_or_else(|| panic!("missing text: {expected}"))
}

fn click_cycle2_point(
    context: &egui::Context,
    app: &mut DesktopApp<impl Application>,
    size: egui::Vec2,
    point: egui::Pos2,
) {
    for pressed in [true, false] {
        render_cycle2_frame(
            context,
            app,
            size,
            vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
    }
}

#[derive(Clone)]
struct QueueAdmissionApplication {
    view: Rc<RefCell<AppView>>,
    commands: Rc<RefCell<Vec<AppCommand>>>,
    candidates: QueueGpuCandidates,
}

type QueueGpuCandidates = Rc<
    RefCell<
        Vec<(
            JobId,
            Generation,
            Option<whisper_core::gpu_inventory::GpuRuntimeIdentity>,
        )>,
    >,
>;

impl QueueAdmissionApplication {
    fn new(view: AppView) -> Self {
        Self {
            view: Rc::new(RefCell::new(view)),
            commands: Rc::default(),
            candidates: Rc::default(),
        }
    }
}

impl Application for QueueAdmissionApplication {
    fn dispatch(&mut self, command: AppCommand) -> Result<AppView, ApplicationError> {
        if let AppCommand::ProcessQueued { request } = &command {
            self.view.borrow_mut().pending_queue_intents.push((
                request.job_id,
                request.generation,
                whisper_core::ports::ImportQueueIntent::Transcribe,
            ));
        }
        self.commands.borrow_mut().push(command);
        Ok(self.view.borrow().clone())
    }

    fn view(&self) -> AppView {
        self.view.borrow().clone()
    }

    fn set_gpu_candidate(
        &mut self,
        job_id: JobId,
        generation: Generation,
        candidate: Option<whisper_core::gpu_inventory::GpuRuntimeIdentity>,
    ) -> Result<(), ApplicationError> {
        self.candidates
            .borrow_mut()
            .push((job_id, generation, candidate));
        Ok(())
    }
}

struct ReadyGpuInventoryPort;

impl whisper_core::gpu_inventory_app::GpuInventoryPort for ReadyGpuInventoryPort {
    fn start(&mut self, _generation: u64) -> Result<(), String> {
        Ok(())
    }

    fn poll(
        &mut self,
    ) -> Option<(
        u64,
        Result<whisper_core::gpu_inventory_app::GpuCollection, String>,
    )> {
        None
    }

    fn uses_qualified_catalogue(&self) -> bool {
        true
    }

    fn poll_qualified(
        &mut self,
    ) -> Option<(
        u64,
        Result<whisper_core::gpu_inventory_app::GpuQualifiedCollection, String>,
    )> {
        Some((
            1,
            Ok(whisper_core::gpu_inventory_app::GpuQualifiedCollection {
                observations: vec![whisper_core::gpu_inventory::GpuQualifiedObservation {
                    observation: whisper_core::gpu_inventory::GpuObservation {
                        identity: "gpu:test".into(),
                        name: Some("Test GPU".into()),
                        state: Some(whisper_core::gpu_inventory::GpuState::Ready),
                        presence: whisper_core::gpu_inventory::GpuPresence::Current,
                    },
                    windows_rank: Some(whisper_core::gpu_inventory::GpuWindowsRank {
                        ordinal: 0,
                        source: whisper_core::gpu_inventory::GpuRankSource::DxgiEnumeration,
                    }),
                    identity_match: whisper_core::gpu_inventory::GpuIdentityMatch::Unique,
                    support: whisper_core::gpu_inventory::GpuSupport::ConfirmedSupported,
                    availability: whisper_core::gpu_inventory::GpuAvailability::Available,
                    causes: Vec::new(),
                }],
                error: None,
            }),
        ))
    }

    fn poll_runtime_identities(
        &mut self,
    ) -> Option<(
        u64,
        Result<Vec<whisper_core::gpu_inventory::GpuRuntimeIdentity>, String>,
    )> {
        Some((
            1,
            Ok(vec![whisper_core::gpu_inventory::GpuRuntimeIdentity {
                generation: 1,
                pnp_instance_id: "gpu:test".into(),
                dxgi_rank: 0,
                luid: 1,
                pci_id: "0000:00:02.0".into(),
                cuda_ordinal: 0,
                ggml_ordinal: 0,
            }]),
        ))
    }
}

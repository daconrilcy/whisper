#[test]
fn failed_queue_entry_dispatches_removal_for_its_identity() {
    let mut view = AppView::default();
    let job_id = JobId(710);
    let generation = Generation::first();
    view.queue.push(whisper_core::ports::ImportQueueEntry {
        sequence: 1,
        request: whisper_core::ports::ImportRequest {
            strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id,
            generation,
            source_path: "C:/audio/sample.wav".into(),
            source_sha256: Some([4; 32]),
            source_samples: Some(16_000),
            model_path: "C:/models/turbo.bin".into(),
            model_sha256: [5; 32],
            destination: "C:/output".into(),
            config: whisper_core::JobConfig {
                language: whisper_core::LanguageChoice::Automatic,
                compute: whisper_core::ComputeChoice::Auto,
            },
        },
        status: whisper_core::ports::ImportQueueStatus::Failed,
        intent: None,
        intent_order: None,
    });
    let identity = (job_id, generation);
    let application = QueueAdmissionApplication::new(view);
    let mut app = DesktopApp::new(application.clone());
    let context = eframe::egui::Context::default();
    render_queue_frame(&context, &mut app, Vec::new());
    let position = app.test_ui.queue_cancel_button_rects[0].1.center();

    for pressed in [true, false] {
        render_queue_frame(
            &context,
            &mut app,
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

    assert!(application.commands.borrow().iter().any(|command| {
        matches!(command, AppCommand::RemoveQueued { job_id, generation }
            if (*job_id, *generation) == identity)
    }));
}

fn render_queue_frame(
    context: &eframe::egui::Context,
    app: &mut DesktopApp<QueueAdmissionApplication>,
    events: Vec<eframe::egui::Event>,
) {
    let input = eframe::egui::RawInput {
        screen_rect: Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(1200.0, 1200.0),
        )),
        events,
        ..Default::default()
    };
    let _ = context.run_ui(input, |ui| app.show_ui(ui));
}

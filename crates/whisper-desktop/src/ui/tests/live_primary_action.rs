#[test]
fn primary_microphone_button_stops_direct_and_unified_capture() {
    let paths = || {
        whisper_core::path_settings::PathSettingsApp::new(
            whisper_core::path_settings::PathDefaults {
                audio_directory: "audio".into(),
                model_path: "model".into(),
                destination: "output".into(),
            },
            Box::new(whisper_core::path_settings::NullPathPort),
        )
    };
    let context = egui::Context::default();

    let direct = MicrophoneCycleApplication::default();
    let mut direct_app = DesktopApp::with_microphones(
        direct.clone(),
        ComputeChoice::Cpu,
        None,
        paths(),
        Box::new(OneMicrophone),
    );
    run_ui_frame(&context, &mut direct_app, Vec::new());
    let start = direct_app.test_ui.live_start_button_rect.unwrap().center();
    click_ui_button(&context, &mut direct_app, start);
    let start_request = direct
        .commands
        .borrow()
        .iter()
        .find_map(|command| match command {
            AppCommand::StartDirectLiveConfigured { request } => Some(request.clone()),
            _ => None,
        })
        .expect("primary button starts one direct capture");
    {
        let mut view = direct.view.borrow_mut();
        view.active_job = Some((start_request.job_id, whisper_core::JobState::Capturing));
        view.active_generation = Some(start_request.generation);
        view.direct_capture_phase = Some(whisper_core::application::DirectCapturePhase::Active);
    }
    run_ui_frame(&context, &mut direct_app, Vec::new());
    assert_eq!(direct_app.test_ui.live_start_button_enabled, Some(true));
    let stop = direct_app.test_ui.live_start_button_rect.unwrap().center();
    click_ui_button(&context, &mut direct_app, stop);
    assert!(matches!(
        direct.commands.borrow().last(),
        Some(AppCommand::Stop { job_id, generation })
            if *job_id == start_request.job_id && *generation == start_request.generation
    ));
    assert_eq!(
        direct
            .commands
            .borrow()
            .iter()
            .filter(|command| matches!(command, AppCommand::StartDirectLiveConfigured { .. }))
            .count(),
        1,
        "the stop click does not dispatch a second start"
    );

    let unified = MicrophoneCycleApplication::default();
    let mut unified_app = DesktopApp::with_microphones(
        unified.clone(),
        ComputeChoice::Cpu,
        None,
        paths(),
        Box::new(OneMicrophone),
    )
    .with_unified_candidate_enabled(true);
    unified_app.selection.model = Some(ModelId::ParakeetTdt06BV3);
    run_ui_frame(&context, &mut unified_app, Vec::new());
    let start = unified_app.test_ui.live_start_button_rect.unwrap().center();
    click_ui_button(&context, &mut unified_app, start);
    let identity = unified
        .view
        .borrow()
        .unified_parakeet_sessions
        .iter()
        .find(|session| session.microphone_capture)
        .map(|session| (session.job_id, session.generation))
        .expect("primary button starts one unified capture");
    run_ui_frame(&context, &mut unified_app, Vec::new());
    assert_eq!(unified_app.test_ui.live_start_button_enabled, Some(true));
    let stop = unified_app.test_ui.live_start_button_rect.unwrap().center();
    click_ui_button(&context, &mut unified_app, stop);
    assert!(matches!(
        unified.commands.borrow().last(),
        Some(AppCommand::StopUnifiedLive { job_id, generation })
            if (*job_id, *generation) == identity
    ));
    assert_eq!(
        unified
            .commands
            .borrow()
            .iter()
            .filter(|command| matches!(command, AppCommand::StartUnifiedLiveConfigured { .. }))
            .count(),
        1,
        "the unified stop click does not dispatch a second start"
    );
}

#[test]
fn unified_session_card_cache_stays_bounded_at_eight() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    for raw_id in 1_000..=1_009 {
        app.add_unified_session_card(
            JobId(raw_id),
            Generation::first(),
            "archive".into(),
            format!("source-{raw_id}.wav"),
            false,
        );
    }
    assert_eq!(
        app.view.unified_parakeet_sessions.len(),
        MAX_PARAKEET_CAPTURE_VIEWS
    );
    assert_eq!(
        app.view
            .unified_parakeet_sessions
            .last()
            .map(|session| session.job_id),
        Some(JobId(1_007)),
        "the ninth active session cannot grow the bounded metadata list"
    );
    assert!(app.view.selected_unified_session.is_some());
}

#[test]
fn microphone_gain_command_is_scoped_to_the_active_direct_capture() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let job_id = JobId(901);
    let generation = Generation::first();
    start_direct_capture_for_gain_test(&mut app, job_id, generation);

    app.dispatch(AppCommand::SetMicrophoneGain {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        expected_revision: 0,
        gain: crate::microphone_level::GainDb::new(6).unwrap(),
    })
    .unwrap();
    assert_initial_microphone_gain_effect(&app, job_id, generation);
    assert_eq!(app.view.microphone_gain_requested_db, 6);
    assert_eq!(app.view.microphone_gain_requested_revision, 1);
    assert_eq!(
        app.view.microphone_gain_db, 0,
        "requested is not yet applied"
    );
    app.dispatch(AppCommand::SetMicrophoneGain {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        expected_revision: 1,
        gain: crate::microphone_level::GainDb::new(9).unwrap(),
    })
    .unwrap();
    assert_eq!(app.view.microphone_gain_requested_db, 9);
    assert_eq!(app.view.microphone_gain_requested_revision, 2);
    assert_eq!(app.view.microphone_gain_revision, 0);
    assert_eq!(
        app.dispatch(AppCommand::SetMicrophoneGain {
            job_id,
            generation,
            target_identity: "mic:A".into(),
            expected_revision: 0,
            gain: crate::microphone_level::GainDb::new(-3).unwrap(),
        }),
        Err(ApplicationError::InvalidCommand)
    );
    app.io
        .events
        .push_back(ImportEvent::MicrophoneGainRejected {
            job_id,
            generation,
            target_identity: "mic:A".into(),
            message: "révision périmée".into(),
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.active, Some(CommandIdentity { job_id, generation }));
    assert!(
        app.direct_live,
        "gain refusal must not terminate the capture"
    );
    app.io.events.push_back(ImportEvent::MicrophoneGainApplied {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        gain_db: 9,
        gain_revision: 2,
        first_frame: 16_000,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.microphone_gain_db, 9);
    assert_eq!(app.view.microphone_gain_revision, 2);
    assert_eq!(app.view.microphone_gain_applied_first_frame, Some(16_000));
    assert_eq!(app.view.microphone_gain_requested_db, 9);
    assert_eq!(
        app.dispatch(AppCommand::SetMicrophoneGain {
            job_id,
            generation: generation.next().unwrap(),
            target_identity: "mic:A".into(),
            expected_revision: 2,
            gain: crate::microphone_level::GainDb::NEUTRAL,
        }),
        Err(ApplicationError::InvalidCommand)
    );
    app.dispatch(AppCommand::Stop { job_id, generation })
        .unwrap();
    assert_eq!(
        app.dispatch(AppCommand::SetMicrophoneGain {
            job_id,
            generation,
            target_identity: "mic:A".into(),
            expected_revision: 2,
            gain: crate::microphone_level::GainDb::NEUTRAL,
        }),
        Err(ApplicationError::InvalidCommand)
    );
}

fn start_direct_capture_for_gain_test(
    app: &mut ImportApplication<ScanTestIo>,
    job_id: JobId,
    generation: Generation,
) {
    app.dispatch(AppCommand::StartDirectLiveConfigured {
        request: LiveRequest {
            job_id,
            generation,
            model_path: "model.nmodel".into(),
            model_sha256: [1; 32],
            destination: "archive".into(),
            group_offset_samples: 0,
            auto_stop_after_speech_samples: None,
            microphone: crate::microphone::MicrophoneChoice::Device("mic:A".into()),
            microphone_gain_db: 0,
            config: JobConfig {
                language: LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        },
    })
    .unwrap();
}

fn assert_initial_microphone_gain_effect(
    app: &ImportApplication<ScanTestIo>,
    job_id: JobId,
    generation: Generation,
) {
    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::SetMicrophoneGain {
            job_id: actual_job,
            generation: actual_generation,
            target_identity,
            expected_revision: 0,
            gain_db,
        }) if *actual_job == job_id
            && *actual_generation == generation
            && target_identity == "mic:A"
            && *gain_db == 6
    ));
}

#[test]
fn microphone_test_gain_requested_during_open_survives_started_event() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let job_id = JobId(904);
    let generation = Generation::first();

    app.dispatch(AppCommand::StartMicrophoneTest {
        job_id,
        generation,
        microphone: crate::microphone::MicrophoneChoice::Device("mic:A".into()),
        gain_db: 0,
    })
    .unwrap();
    app.dispatch(AppCommand::SetMicrophoneGain {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        expected_revision: 0,
        gain: crate::microphone_level::GainDb::new(6).unwrap(),
    })
    .unwrap();

    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::SetMicrophoneGain {
            expected_revision: 0,
            gain_db: 6,
            ..
        })
    ));
    app.io.events.push_back(ImportEvent::MicrophoneTestStarted {
        job_id,
        generation,
        source_identity: "mic:A".into(),
        gain_db: 0,
    });
    app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(
        app.view.microphone_source_identity.as_deref(),
        Some("mic:A")
    );
    assert_eq!(app.view.microphone_gain_requested_db, 6);
    assert_eq!(app.view.microphone_gain_requested_revision, 1);
    assert_eq!(app.view.microphone_gain_db, 0);
    assert_eq!(app.view.microphone_gain_revision, 0);

    app.dispatch(AppCommand::SetMicrophoneGain {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        expected_revision: 1,
        gain: crate::microphone_level::GainDb::new(9).unwrap(),
    })
    .unwrap();
    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::SetMicrophoneGain {
            expected_revision: 1,
            gain_db: 9,
            ..
        })
    ));
    assert_eq!(app.view.microphone_gain_requested_db, 9);
    assert_eq!(app.view.microphone_gain_requested_revision, 2);

    app.io.events.push_back(ImportEvent::MicrophoneGainApplied {
        job_id,
        generation,
        target_identity: "mic:A".into(),
        gain_db: 6,
        gain_revision: 1,
        first_frame: 960,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.microphone_gain_db, 6);
    assert_eq!(app.view.microphone_gain_revision, 1);
    assert_eq!(app.view.microphone_gain_applied_first_frame, Some(960));
    assert_eq!(app.view.microphone_gain_requested_db, 9);
    assert_eq!(app.view.microphone_gain_requested_revision, 2);
}

#[test]
fn microphone_test_owns_one_capture_then_releases_before_live_restart() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let job_id = JobId(902);
    let generation = Generation::first();
    let request = complete_microphone_test_before_live_restart(&mut app, job_id, generation);

    let next_generation = generation.next().unwrap();
    let spectrum = start_live_and_assert_spectrum_source_binding(&mut app, request);
    assert_retry_barrier_and_stop_cleanup(&mut app, job_id, next_generation, generation, spectrum);
}

fn complete_microphone_test_before_live_restart(
    app: &mut ImportApplication<ScanTestIo>,
    job_id: JobId,
    generation: Generation,
) -> LiveRequest {
    app.dispatch(AppCommand::StartMicrophoneTest {
        job_id,
        generation,
        microphone: crate::microphone::MicrophoneChoice::Device("mic:A".into()),
        gain_db: 6,
    })
    .unwrap();
    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::StartMicrophoneTest { job_id: actual, gain_db: 6, .. })
            if *actual == job_id
    ));
    let effect_count = app.io.effects.len();
    let live_request = LiveRequest {
        job_id,
        generation: generation.next().unwrap(),
        model_path: "model.nmodel".into(),
        model_sha256: [1; 32],
        destination: "archive".into(),
        group_offset_samples: 0,
        auto_stop_after_speech_samples: None,
        microphone: crate::microphone::MicrophoneChoice::Device("mic:A".into()),
        microphone_gain_db: 6,
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    };
    assert_eq!(
        app.dispatch(AppCommand::StartDirectLiveConfigured {
            request: live_request.clone(),
        }),
        Err(ApplicationError::InvalidCommand)
    );
    assert_eq!(
        app.io.effects.len(),
        effect_count,
        "test owns the only capture"
    );
    app.io.events.push_back(ImportEvent::MicrophoneTestStarted {
        job_id,
        generation,
        source_identity: "mic:A".into(),
        gain_db: 6,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.view.microphone_test_active);
    assert_eq!(
        app.view.microphone_source_identity.as_deref(),
        Some("mic:A")
    );
    assert_eq!(app.view.microphone_gain_db, 6);
    app.dispatch(AppCommand::StopMicrophoneTest { job_id, generation })
        .unwrap();
    assert!(app.view.microphone_meter.is_none());
    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::StopMicrophoneTest { job_id: actual, .. }) if *actual == job_id
    ));
    app.io
        .events
        .push_back(ImportEvent::MicrophoneTestStopped { job_id, generation });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!app.view.microphone_test_active);
    assert!(app.view.microphone_source_identity.is_none());
    live_request
}

fn start_live_and_assert_spectrum_source_binding(
    app: &mut ImportApplication<ScanTestIo>,
    request: LiveRequest,
) -> crate::microphone_level::MicrophoneSpectrum {
    let job_id = request.job_id;
    let next_generation = request.generation;
    app.dispatch(AppCommand::StartLiveConfigured { request })
        .unwrap();
    assert_eq!(app.view.direct_capture_phase, None);
    assert_eq!(
        app.view
            .microphone_acquisition
            .as_ref()
            .map(|context| context.expected_source_identity.as_deref()),
        Some(Some("mic:A"))
    );
    let mut spectrum = crate::microphone_level::MicrophoneSpectrum {
        job_id,
        generation: next_generation,
        source_identity: "mic:A".into(),
        sequence: 1,
        epoch: 0,
        first_frame: 0,
        last_frame: 2048,
        sample_rate_hz: 48_000,
        captured_at_monotonic_ms: crate::microphone_level::monotonic_millis(),
        gain_first_db: 6,
        gain_first_revision: 0,
        gain_last_db: 6,
        gain_last_revision: 0,
        mixed_gain: false,
        dropped_updates: 0,
        pre_gain: vec![crate::microphone_level::SpectrumBin::Silence; 64],
        post_gain_limiter: vec![crate::microphone_level::SpectrumBin::Silence; 64],
    };
    spectrum.source_identity = "mic:wrong".into();
    app.io.events.push_back(ImportEvent::MicrophoneSpectrum(
        crate::microphone_level::MicrophoneSpectrumUpdate::Available(spectrum.clone()),
    ));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(
        app.view.microphone_spectrum.is_none(),
        "wrong explicit source cannot bind the acquisition"
    );
    spectrum.source_identity = "mic:A".into();
    spectrum.captured_at_monotonic_ms = crate::microphone_level::monotonic_millis();
    app.io.events.push_back(ImportEvent::MicrophoneSpectrum(
        crate::microphone_level::MicrophoneSpectrumUpdate::Available(spectrum.clone()),
    ));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(
        app.view.microphone_spectrum.is_some(),
        "the actual source can bind even while direct capture phase is None"
    );
    spectrum
}

fn assert_retry_barrier_and_stop_cleanup(
    app: &mut ImportApplication<ScanTestIo>,
    job_id: JobId,
    generation: Generation,
    old_generation: Generation,
    spectrum: crate::microphone_level::MicrophoneSpectrum,
) {
    let retry_barrier = crate::microphone_level::monotonic_millis();
    app.io.events.push_back(ImportEvent::LiveRetryingOnCpu {
        job_id,
        generation,
        spectrum_min_epoch: 1,
        spectrum_not_before_monotonic_ms: retry_barrier,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.view.microphone_spectrum.is_none());
    let mut old_epoch_spectrum = spectrum.clone();
    old_epoch_spectrum.captured_at_monotonic_ms = retry_barrier.saturating_sub(1);
    app.io.events.push_back(ImportEvent::MicrophoneSpectrum(
        crate::microphone_level::MicrophoneSpectrumUpdate::Available(old_epoch_spectrum),
    ));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(
        app.view.microphone_spectrum.is_none(),
        "queued pre-retry spectrum for the same job and generation is rejected"
    );
    app.io.stop_committing = true;
    app.dispatch(AppCommand::Stop { job_id, generation })
        .unwrap();
    assert_eq!(app.view.active_job, Some((job_id, JobState::Finalizing)));
    assert!(app.view.microphone_acquisition.is_none());
    assert!(
        app.view.microphone_spectrum.is_none(),
        "Stop clears before asynchronous events are drained"
    );
    app.io.events.push_back(ImportEvent::MicrophoneSpectrum(
        crate::microphone_level::MicrophoneSpectrumUpdate::Available(spectrum),
    ));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(
        app.view.microphone_spectrum.is_none(),
        "late spectrum after Stop is ignored"
    );
    app.io.events.push_back(ImportEvent::MicrophoneMeter(
        crate::microphone_level::MicrophoneMeter {
            job_id,
            generation: old_generation,
            source_identity: "mic:A".into(),
            sequence: 1,
            first_frame: 0,
            last_frame: 4_800,
            sample_rate_hz: 48_000,
            analyzed_channels: 1,
            gain_first_db: 6,
            gain_first_revision: 0,
            gain_last_db: 6,
            gain_last_revision: 0,
            mixed_gain: false,
            pre_gain: crate::microphone_level::MeterLevel {
                status: crate::microphone_level::MeasurementStatus::Signal,
                sample_count: 4_800,
                rms_micros: 100_000,
                peak_micros: 200_000,
            },
            post_gain_limiter: crate::microphone_level::MeterLevel {
                status: crate::microphone_level::MeasurementStatus::Signal,
                sample_count: 4_800,
                rms_micros: 200_000,
                peak_micros: 400_000,
            },
            limiter_samples: 0,
            dropped_updates: 0,
            captured_at_monotonic_ms: 10,
        },
    ));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(
        app.view.microphone_meter.is_none(),
        "old generation is ignored"
    );
}

#[test]
fn microphone_test_failure_invalidates_its_meter_and_source() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let job_id = JobId(903);
    let generation = Generation::first();
    app.dispatch(AppCommand::StartMicrophoneTest {
        job_id,
        generation,
        microphone: crate::microphone::MicrophoneChoice::Device("mic:A".into()),
        gain_db: 0,
    })
    .unwrap();
    app.io.events.push_back(ImportEvent::MicrophoneTestStarted {
        job_id,
        generation,
        source_identity: "mic:A".into(),
        gain_db: 0,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    app.io.events.push_back(ImportEvent::Failed {
        job_id,
        generation,
        message: "flux microphone interrompu".into(),
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!app.view.microphone_test_active);
    assert!(app.view.microphone_meter.is_none());
    assert!(app.view.microphone_source_identity.is_none());
    assert!(app.view.message.as_deref().unwrap().contains("arrêté"));
}


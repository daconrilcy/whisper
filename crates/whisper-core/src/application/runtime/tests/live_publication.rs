#[test]
fn repeated_start_is_identifiable_and_stale_stop_does_not_target_new_generation() {
    let job_id = JobId(7);
    let current = Generation::first().next().unwrap();
    let stale = Generation::first();
    let config = JobConfig {
        language: LanguageChoice::Automatic,
        compute: ComputeChoice::Cpu,
    };
    let start = AppCommand::StartLive {
        job_id,
        generation: current,
        config,
    };
    let repeated_start = start.clone();
    let stale_stop = AppCommand::Stop {
        job_id,
        generation: stale,
    };

    assert_eq!(start, repeated_start);
    assert!(start.targets(job_id, current));
    assert!(!stale_stop.targets(job_id, current));
}

#[test]
fn every_job_lifecycle_command_carries_identity() {
    let job_id = JobId(9);
    let generation = Generation::first();
    let config = JobConfig {
        language: LanguageChoice::Automatic,
        compute: ComputeChoice::Cpu,
    };
    let commands = [
        AppCommand::StartImport {
            request: ImportRequest {
                strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
                job_id,
                generation,
                source_path: "source.wav".into(),
                source_sha256: None,
                source_samples: None,
                model_path: "model.bin".into(),
                model_sha256: [0; 32],
                destination: "archive".into(),
                config: config.clone(),
            },
        },
        AppCommand::ProcessQueued {
            request: ImportRequest {
                strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
                job_id,
                generation,
                source_path: "source.wav".into(),
                source_sha256: None,
                source_samples: None,
                model_path: "model.bin".into(),
                model_sha256: [0; 32],
                destination: "archive".into(),
                config: config.clone(),
            },
        },
        AppCommand::EnqueueImport {
            request: ImportRequest {
                strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
                job_id,
                generation,
                source_path: "source.wav".into(),
                source_sha256: None,
                source_samples: None,
                model_path: "model.bin".into(),
                model_sha256: [0; 32],
                destination: "archive".into(),
                config: config.clone(),
            },
        },
        AppCommand::StartLive {
            job_id,
            generation,
            config,
        },
        AppCommand::Stop { job_id, generation },
        AppCommand::Quit { job_id, generation },
    ];
    assert!(commands.iter().all(|command| command.identity().is_some()));
    assert_eq!(AppCommand::Refresh.identity(), None);
}

fn waiting_queue_request(job_id: JobId) -> ImportRequest {
    ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation: Generation::first(),
        source_path: format!("queued-{job_id:?}.wav"),
        source_sha256: Some([job_id.0 as u8; 32]),
        source_samples: Some(16_000),
        model_path: "model.bin".into(),
        model_sha256: [7; 32],
        destination: "archive".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    }
}

fn add_waiting_queue_request(app: &mut ImportApplication<ScanTestIo>, request: ImportRequest) {
    app.view.queue.push(crate::ports::ImportQueueEntry {
        sequence: 1,
        request,
        status: crate::ports::ImportQueueStatus::Waiting,
        intent: Some(crate::ports::ImportQueueIntent::Transcribe),
        intent_order: Some(1),
    });
}

fn queued_process_count(app: &ImportApplication<ScanTestIo>, job_id: JobId) -> usize {
    app.io
        .effects
        .iter()
        .filter(|effect| matches!(effect, ImportEffect::ProcessQueued(request) if request.job_id == job_id))
        .count()
}

fn assert_queue_request_started_once(app: &mut ImportApplication<ScanTestIo>, job_id: JobId) {
    assert_eq!(queued_process_count(app, job_id), 1);
    app.schedule_next_queue_intent().unwrap();
    assert_eq!(queued_process_count(app, job_id), 1);
}

#[test]
fn direct_publication_releases_slot_and_starts_waiting_import_once() {
    let direct = (JobId(901), Generation::first());
    let queued = waiting_queue_request(JobId(902));
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity {
        job_id: direct.0,
        generation: direct.1,
    });
    app.direct_live = true;
    add_waiting_queue_request(&mut app, queued.clone());
    app.io.events.push_back(ImportEvent::DirectPublished {
        job_id: direct.0,
        generation: direct.1,
        txt_path: "text.txt".into(),
        srt_path: "text.srt".into(),
        wav_path: "audio.wav".into(),
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_queue_request_started_once(&mut app, queued.job_id);
}

#[test]
fn parakeet_capture_stop_releases_slot_and_starts_waiting_import_once() {
    let capture = (JobId(903), Generation::first());
    let session_id = 45;
    let queued = waiting_queue_request(JobId(904));
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity {
        job_id: capture.0,
        generation: capture.1,
    });
    app.direct_live = true;
    app.view.provisional_session_id = Some(session_id);
    add_waiting_queue_request(&mut app, queued.clone());
    app.io
        .events
        .push_back(ImportEvent::ParakeetCaptureStopped {
            job_id: capture.0,
            generation: capture.1,
            session_id,
            wav_path: "capture.wav".into(),
            txt_path: None,
            srt_path: None,
            complete: false,
            final_segments: Vec::new(),
            unresolved: Vec::new(),
            diagnostic: None,
            automatic_final: None,
        });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_queue_request_started_once(&mut app, queued.job_id);
}

#[test]
fn microphone_test_stop_releases_slot_and_starts_waiting_import_once() {
    let capture = (JobId(905), Generation::first());
    let queued = waiting_queue_request(JobId(906));
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity {
        job_id: capture.0,
        generation: capture.1,
    });
    app.view.microphone_test_active = true;
    add_waiting_queue_request(&mut app, queued.clone());
    app.io.events.push_back(ImportEvent::MicrophoneTestStopped {
        job_id: capture.0,
        generation: capture.1,
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_queue_request_started_once(&mut app, queued.job_id);
}

#[test]
fn unified_terminal_releases_capture_and_starts_waiting_import_once() {
    let capture = (JobId(907), Generation::first());
    let queued = waiting_queue_request(JobId(908));
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.unified_captures.insert(
        capture,
        UnifiedCaptureAdmission {
            identity: CommandIdentity {
                job_id: capture.0,
                generation: capture.1,
            },
            destination: "archive".into(),
            stop_submitted: true,
            publish_submitted: true,
            microphone_gain_requested_revision: 0,
            microphone_gain_requested_target_identity: None,
            next_sequence: 1,
            pending_persistence: 0,
            pending_segments: std::collections::VecDeque::new(),
            pending_sequences: std::collections::BTreeSet::new(),
            last_sequence: Some(0),
            total_samples: Some(1),
        },
    );
    add_waiting_queue_request(&mut app, queued.clone());
    app.io.events.push_back(ImportEvent::Published {
        job_id: capture.0,
        generation: capture.1,
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_queue_request_started_once(&mut app, queued.job_id);
}


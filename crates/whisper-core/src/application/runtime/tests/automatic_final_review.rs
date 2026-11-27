use super::*;

#[test]
fn unsolicited_history_snapshot_does_not_ack_automatic_scan_or_block_next_final() {
    let (mut app, next_id, generation) =
        app_with_published_final_and_queued_next_after_spontaneous_snapshot();

    let published = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(published.history_scan_pending);

    assert_eq!(
        app.automatic_final_state
            .as_ref()
            .map(|state| state.request.job_id),
        Some(next_id),
        "the following final should already own the single automatic-final slot"
    );
    assert_eq!(
        app.automatic_final_identity,
        Some(CommandIdentity {
            job_id: next_id,
            generation,
        })
    );
    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::StartAutomaticFinalTranscription(import)
            if import.request.job_id == next_id
    )));
    assert_eq!(
        app.io
            .effects
            .iter()
            .filter(|effect| matches!(effect, ImportEffect::ScanHistory { .. }))
            .count(),
        1,
        "the publication submits exactly one automatic history scan"
    );
    assert_eq!(app.pending_history_refresh_retry.len(), 0);
    assert!(app.view.history_scan_pending);

    assert_eq!(app.pending_history_refresh_retry.len(), 0);
    assert_eq!(
        app.io
            .effects
            .iter()
            .filter(|effect| matches!(effect, ImportEffect::ScanHistory { .. }))
            .count(),
        1
    );
    assert!(app.view.history_scan_pending);
    // The spontaneous publication snapshot was the immediately preceding
    // history event; only this correlated scan response may settle the scan.
    app.io.events.push_back(ImportEvent::HistoryScanCompleted {
        destination: "destination".into(),
        history: Vec::new(),
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!app.view.history_scan_pending);
}

fn app_with_published_final_and_queued_next_after_spontaneous_snapshot()
-> (ImportApplication<ScanTestIo>, JobId, Generation) {
    let generation = Generation::first();
    let published_id = JobId(8_901);
    let next_id = JobId(8_902);
    let request = |job_id| ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation,
        source_path: "capture.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "parakeet.model".into(),
        model_sha256: [8; 32],
        destination: "destination".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Auto,
        },
    };
    let next = crate::ports::AutomaticFinalImport {
        request: request(next_id),
        outputs: crate::ports::AutomaticFinalOutputPaths {
            txt_path: "next.txt".into(),
            srt_path: "next.srt".into(),
            companion_json_path: "next.json".into(),
        },
        gpu_candidate: None,
    };
    let mut io = ScanTestIo::default();
    io.events.push_back(ImportEvent::Published {
        job_id: published_id,
        generation,
    });
    io.events.push_back(ImportEvent::HistoryForDestination {
        destination: "destination".into(),
        history: Vec::new(),
    });
    let mut app = ImportApplication::new(io);
    app.history_destination = Some("destination".into());
    app.automatic_final_identity = Some(CommandIdentity {
        job_id: published_id,
        generation,
    });
    app.automatic_final_state = Some(AutomaticFinalJobState {
        request: request(published_id),
        next_sequence: 1,
        pending_persistence: 0,
        pending_segments: Default::default(),
        pending_sequences: Default::default(),
        ended_at: Some(0),
        max_segment_offset: 0,
        publish_submitted: true,
    });
    app.automatic_final_queue.push_back(next);
    (app, next_id, generation)
}

#[test]
fn exhausted_history_retry_clears_pending_after_a_stale_scan_event() {
    let generation = Generation::first();
    let job_id = JobId(8_907);
    let request = ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation,
        source_path: "capture.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "parakeet.model".into(),
        model_sha256: [8; 32],
        destination: "destination".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Auto,
        },
    };
    let mut io = ScanTestIo {
        fail_scan_history: 2,
        ..ScanTestIo::default()
    };
    io.events
        .push_back(ImportEvent::Published { job_id, generation });
    io.events.push_back(ImportEvent::HistoryForDestination {
        destination: "destination".into(),
        history: Vec::new(),
    });
    let identity = CommandIdentity { job_id, generation };
    let mut app = ImportApplication::new(io);
    app.history_destination = Some("destination".into());
    app.automatic_final_identity = Some(identity);
    app.automatic_final_state = Some(AutomaticFinalJobState {
        request,
        next_sequence: 1,
        pending_persistence: 0,
        pending_segments: Default::default(),
        pending_sequences: Default::default(),
        ended_at: Some(0),
        max_segment_offset: 0,
        publish_submitted: true,
    });

    let published = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(published.history_scan_pending);
    assert_eq!(app.pending_history_refresh_retry.len(), 1);
    let exhausted = app.dispatch(AppCommand::Refresh).unwrap();

    assert!(!exhausted.history_scan_pending);
    assert!(app.pending_history_refresh_retry.is_empty());
    assert_eq!(app.io.fail_scan_history, 0);
    assert!(exhausted.message.as_deref().is_some_and(|message| {
        message.contains("après une nouvelle tentative")
            && message.contains("Relancez l’actualisation depuis l’historique")
    }));
}

#[test]
fn older_and_legacy_history_responses_do_not_clear_the_selected_destination_scan() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.dispatch(AppCommand::ScanHistory {
        destination: "older-destination".into(),
    })
    .unwrap();
    app.dispatch(AppCommand::ScanHistory {
        destination: "selected-destination".into(),
    })
    .unwrap();
    app.io.events.push_back(ImportEvent::History(Vec::new()));

    let legacy = app.dispatch(AppCommand::Refresh).unwrap();

    assert!(legacy.history_scan_pending);
    assert!(legacy.history.is_empty());
    app.io.events.push_back(ImportEvent::HistoryScanCompleted {
        destination: "selected-destination".into(),
        history: vec![crate::application::ArchiveHistoryItem {
            job_id: JobId(8_908),
            generation: Generation::first(),
            complete: false,
            source_sha256: "a".repeat(64),
            source_path: Some("selected.wav".into()),
            text_path: Some("selected.txt".into()),
            display_name: None,
            first_sentence_preview: None,
            output_directory: None,
            diagnostic: Some("scan reconciliation failed".into()),
            live_recovery: None,
        }],
    });

    let view = app.dispatch(AppCommand::Refresh).unwrap();

    assert!(!view.history_scan_pending);
    assert_eq!(view.history.len(), 1);
    assert_eq!(view.history[0].source_path.as_deref(), Some("selected.wav"));
    assert_eq!(
        view.history[0].diagnostic.as_deref(),
        Some("scan reconciliation failed"),
        "a completed scan with an operational diagnostic still acknowledges the request"
    );
    assert_eq!(
        app.history_scan_order,
        std::collections::VecDeque::new(),
        "legacy scan completion settles its oldest submission before the selected destination response"
    );
}

#[test]
fn background_history_retry_keeps_polling_when_its_destination_is_not_selected() {
    let generation = Generation::first();
    let job_id = JobId(8_909);
    let request = ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation,
        source_path: "capture.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "parakeet.model".into(),
        model_sha256: [8; 32],
        destination: "older-destination".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Auto,
        },
    };
    let mut io = ScanTestIo {
        fail_scan_history: 1,
        ..ScanTestIo::default()
    };
    io.events
        .push_back(ImportEvent::Published { job_id, generation });
    let mut app = ImportApplication::new(io);
    app.history_destination = Some("selected-destination".into());
    app.automatic_final_identity = Some(CommandIdentity { job_id, generation });
    app.automatic_final_state = Some(AutomaticFinalJobState {
        request,
        next_sequence: 1,
        pending_persistence: 0,
        pending_segments: Default::default(),
        pending_sequences: Default::default(),
        ended_at: Some(0),
        max_segment_offset: 0,
        publish_submitted: true,
    });

    let failed = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!failed.history_scan_pending);
    assert!(failed.history_refresh_work_pending);
    assert_eq!(
        app.pending_history_refresh_retry.front().unwrap(),
        "older-destination"
    );

    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!app.view.history_scan_pending);
    assert!(app.view.history_refresh_work_pending);
    app.io.events.push_back(ImportEvent::HistoryForDestination {
        destination: "older-destination".into(),
        history: Vec::new(),
    });
    let settled = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!settled.history_scan_pending);
    assert!(settled.history_refresh_work_pending);
    app.io.events.push_back(ImportEvent::HistoryScanCompleted {
        destination: "older-destination".into(),
        history: Vec::new(),
    });
    let acknowledged = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!acknowledged.history_scan_pending);
    assert!(!acknowledged.history_refresh_work_pending);
}

#[test]
fn unified_publication_finishes_when_history_scan_submission_is_refused() {
    let job_id = JobId(8_910);
    let generation = Generation::first();
    let identity = CommandIdentity { job_id, generation };
    let mut io = ScanTestIo {
        fail_scan_history: 1,
        ..ScanTestIo::default()
    };
    io.events
        .push_back(ImportEvent::Published { job_id, generation });
    let mut app = ImportApplication::new(io);
    app.unified_captures.insert(
        (job_id, generation),
        UnifiedCaptureAdmission {
            identity,
            destination: "unified-destination".into(),
            stop_submitted: true,
            publish_submitted: true,
            microphone_gain_requested_revision: 0,
            microphone_gain_requested_target_identity: None,
            next_sequence: 1,
            pending_persistence: 0,
            pending_segments: Default::default(),
            pending_sequences: Default::default(),
            last_sequence: None,
            total_samples: None,
        },
    );
    app.add_unified_session_card(
        job_id,
        generation,
        "unified-destination".into(),
        "capture.wav".into(),
        true,
    );

    let published = app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(
        published.unified_parakeet_sessions[0].phase,
        crate::ports::UnifiedSessionPhase::Complete
    );
    assert!(!app.unified_captures.contains_key(&(job_id, generation)));
    assert_eq!(
        app.pending_history_refresh_retry
            .front()
            .map(String::as_str),
        Some("unified-destination")
    );
    assert!(published.history_refresh_work_pending);

    app.dispatch(AppCommand::Refresh).unwrap();

    assert!(app.pending_history_refresh_retry.is_empty());
    assert_eq!(
        app.history_scan_order.back().map(String::as_str),
        Some("unified-destination")
    );
    assert!(app.view.history_refresh_work_pending);
}

#[test]
fn active_final_scan_failure_releases_terminal_and_starts_following_final() {
    let generation = Generation::first();
    let current_id = JobId(8_905);
    let next_id = JobId(8_906);
    let request = |job_id| ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation,
        source_path: "capture.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "parakeet.model".into(),
        model_sha256: [8; 32],
        destination: "destination".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Auto,
        },
    };
    let mut io = ScanTestIo {
        fail_scan_history: 1,
        ..ScanTestIo::default()
    };
    io.events.push_back(ImportEvent::Published {
        job_id: current_id,
        generation,
    });
    let mut app = ImportApplication::new(io);
    app.history_destination = Some("destination".into());
    app.active = Some(CommandIdentity {
        job_id: current_id,
        generation,
    });
    app.request = Some(request(current_id));
    app.automatic_final_identity = app.active;
    app.automatic_final_state = Some(AutomaticFinalJobState {
        request: request(current_id),
        next_sequence: 1,
        pending_persistence: 0,
        pending_segments: Default::default(),
        pending_sequences: Default::default(),
        ended_at: Some(0),
        max_segment_offset: 0,
        publish_submitted: true,
    });
    app.automatic_final_queue
        .push_back(crate::ports::AutomaticFinalImport {
            request: request(next_id),
            outputs: crate::ports::AutomaticFinalOutputPaths {
                txt_path: "next.txt".into(),
                srt_path: "next.srt".into(),
                companion_json_path: "next.json".into(),
            },
            gpu_candidate: None,
        });

    let view = app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(
        app.automatic_final_state
            .as_ref()
            .map(|state| state.request.job_id),
        Some(next_id),
        "the next queued final must start even when history refresh submission fails"
    );
    assert!(app.active.is_none());
    assert_eq!(app.automatic_final_identity.unwrap().job_id, next_id);
    assert!(
        view.message
            .as_deref()
            .unwrap()
            .contains("nouvelle tentative")
    );
    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::StartAutomaticFinalTranscription(import)
            if import.request.job_id == next_id
    )));
    assert!(
        app.io
            .effects
            .iter()
            .all(|effect| !matches!(effect, ImportEffect::Publish { .. }))
    );
}

#[test]
fn capture_display_gpu_is_latched_only_when_inference_matches_launch_identity() {
    let job_id = JobId(8_903);
    let generation = Generation::first();
    let proof = crate::gpu_inventory::GpuRuntimeIdentity {
        generation: 12,
        pnp_instance_id: "PCI\\VEN_10DE\\NVIDIA".into(),
        dxgi_rank: 0,
        luid: 88,
        pci_id: "0000:01:00.0".into(),
        cuda_ordinal: 0,
        ggml_ordinal: 0,
    };
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity { job_id, generation });
    app.set_gpu_candidate(job_id, generation, Some(proof.clone()))
        .unwrap();
    app.io.events.push_back(ImportEvent::ParakeetLiveStarted {
        job_id,
        generation,
        session_id: 1,
        backend: "CUDA0".into(),
    });
    app.io
        .events
        .push_back(ImportEvent::ParakeetInferenceReady {
            job_id,
            generation,
            session_id: 1,
            backend: "CUDA0".into(),
        });

    let view = app.dispatch(AppCommand::Refresh).unwrap();
    let capture = view.parakeet_captures.first().unwrap();
    assert_eq!(capture.effective_backend.as_deref(), Some("CUDA0"));
    assert_eq!(capture.effective_gpu_identity.as_ref(), Some(&proof));

    let second_job = JobId(8_904);
    let mut mismatch = ImportApplication::new(ScanTestIo::default());
    mismatch.active = Some(CommandIdentity {
        job_id: second_job,
        generation,
    });
    mismatch
        .set_gpu_candidate(second_job, generation, Some(proof))
        .unwrap();
    mismatch
        .io
        .events
        .push_back(ImportEvent::ParakeetLiveStarted {
            job_id: second_job,
            generation,
            session_id: 2,
            backend: "CUDA0".into(),
        });
    mismatch
        .io
        .events
        .push_back(ImportEvent::ParakeetInferenceReady {
            job_id: second_job,
            generation,
            session_id: 2,
            backend: "CUDA1".into(),
        });
    let view = mismatch.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(
        view.parakeet_captures[0].effective_gpu_identity, None,
        "a different effective ordinal must not inherit the launch GPU name proof"
    );
}

#[test]
fn gpu_launch_proofs_are_bounded_and_none_does_not_create_entries() {
    let generation = Generation::first();
    let proof = crate::gpu_inventory::GpuRuntimeIdentity {
        generation: 1,
        pnp_instance_id: "PCI\\GPU".into(),
        dxgi_rank: 0,
        luid: 1,
        pci_id: "0000:01:00.0".into(),
        cuda_ordinal: 0,
        ggml_ordinal: 0,
    };
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.set_gpu_candidate(JobId(9_000), generation, None)
        .unwrap();
    assert!(app.gpu_candidates.is_empty());
    for ordinal in 0..(super::super::MAX_PARAKEET_CAPTURE_VIEWS + 8) {
        app.set_gpu_candidate(
            JobId(9_100 + ordinal as u128),
            generation,
            Some(proof.clone()),
        )
        .unwrap();
    }
    assert!(
        app.gpu_candidates.len() <= super::super::MAX_PARAKEET_CAPTURE_VIEWS,
        "repeated imports cannot grow the retained GPU launch proof map without bound"
    );
}

#[test]
fn unified_page_responses_and_errors_follow_latest_selection_request() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let a = (JobId(993), Generation::first());
    let b = (JobId(994), Generation::first());
    app.add_unified_session_card(a.0, a.1, "archive".into(), "a.wav".into(), false);
    app.add_unified_session_card(b.0, b.1, "archive".into(), "b.wav".into(), false);
    let a_old = select_and_request_unified_pages(&mut app, a, true);
    let b_requests = select_and_request_unified_pages(&mut app, b, false);
    let a_current = select_and_request_unified_pages(&mut app, a, false);
    enqueue_unified_page_responses(&mut app, a, b, a_old, b_requests, a_current);
    let max_refreshes = app.io.events.len().div_ceil(MAX_EVENTS_PER_REFRESH);
    for _ in 0..max_refreshes {
        app.dispatch(AppCommand::Refresh).unwrap();
        if app.io.events.is_empty() {
            break;
        }
    }
    assert!(
        app.io.events.is_empty(),
        "queued fixture events were not drained"
    );

    let selected = app.view.selected_unified_session.as_ref().unwrap();
    assert_eq!(
        selected.document_page.as_ref().unwrap().entries[0]
            .segment
            .text,
        "current A"
    );
    assert_eq!(
        selected.audio_parts_page.as_ref().unwrap().entries[0].path,
        "current-a.wav"
    );
    assert_eq!(selected.document_error, None);
    assert_eq!(selected.audio_parts_error, None);
}

fn select_and_request_unified_pages(
    app: &mut ImportApplication<ScanTestIo>,
    session: (JobId, Generation),
    assert_limit: bool,
) -> (u64, u64) {
    app.dispatch(AppCommand::SelectUnifiedSession {
        job_id: session.0,
        generation: session.1,
    })
    .unwrap();
    app.dispatch(AppCommand::ReadUnifiedDocumentPage {
        job_id: session.0,
        generation: session.1,
        expected_revision: 0,
        first_sequence: 1,
    })
    .unwrap();
    let document_request = match app.io.effects.last().unwrap() {
        ImportEffect::ReadUnifiedDocumentPage {
            request_id, limit, ..
        } => {
            if assert_limit {
                assert_eq!(*limit, 128);
            }
            *request_id
        }
        other => panic!("unexpected effect: {other:?}"),
    };
    app.dispatch(AppCommand::ReadUnifiedAudioPartsPage {
        job_id: session.0,
        generation: session.1,
        expected_revision: 0,
        offset: 0,
    })
    .unwrap();
    let audio_request = match app.io.effects.last().unwrap() {
        ImportEffect::ReadUnifiedAudioPartsPage {
            request_id, limit, ..
        } => {
            if assert_limit {
                assert_eq!(*limit, 128);
            }
            *request_id
        }
        other => panic!("unexpected effect: {other:?}"),
    };
    (document_request, audio_request)
}

fn unified_document_page_for_selection_test(
    session: (JobId, Generation),
    text: &str,
) -> crate::ports::ParakeetDocumentPage {
    crate::ports::ParakeetDocumentPage {
        revision: 0,
        entries: vec![crate::ports::ParakeetDocumentEntry {
            segment: crate::ports::WorkerSegment {
                job_id: session.0,
                generation: session.1,
                instance_id: 1,
                segment_id: crate::domain::SegmentId(1),
                range: crate::domain::SourceRange::new(0, 16_000, 16_000).unwrap(),
                text: text.into(),
            },
            revision: 0,
        }],
        next_sequence: None,
    }
}

fn unified_audio_page_for_selection_test(path: &str) -> crate::ports::UnifiedAudioPartPage {
    crate::ports::UnifiedAudioPartPage {
        revision: 7,
        offset: 0,
        entries: vec![crate::ports::UnifiedAudioPart {
            number: 1,
            start_sample: 0,
            end_sample: 16_000,
            path: path.into(),
        }],
        next_offset: None,
    }
}

fn enqueue_unified_page_responses(
    app: &mut ImportApplication<ScanTestIo>,
    a: (JobId, Generation),
    b: (JobId, Generation),
    a_old: (u64, u64),
    b_requests: (u64, u64),
    a_current: (u64, u64),
) {
    let (a_doc_old, a_audio_old) = a_old;
    let (b_doc, b_audio) = b_requests;
    let (a_doc_new, a_audio_new) = a_current;
    app.io.events.extend([
        ImportEvent::UnifiedDocumentPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_doc_old,
            result: Err("stale A document error".into()),
        },
        ImportEvent::UnifiedDocumentPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_doc_old,
            result: Ok(unified_document_page_for_selection_test(
                a,
                "stale A document success",
            )),
        },
        ImportEvent::UnifiedAudioPartsPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_audio_old,
            result: Err("stale A audio error".into()),
        },
        ImportEvent::UnifiedAudioPartsPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_audio_old,
            result: Ok(unified_audio_page_for_selection_test("stale-a.wav")),
        },
        ImportEvent::UnifiedDocumentPage {
            job_id: b.0,
            generation: b.1,
            request_id: b_doc,
            result: Ok(unified_document_page_for_selection_test(a, "stale B")),
        },
        ImportEvent::UnifiedDocumentPage {
            job_id: b.0,
            generation: b.1,
            request_id: b_doc,
            result: Err("stale B document error".into()),
        },
        ImportEvent::UnifiedAudioPartsPage {
            job_id: b.0,
            generation: b.1,
            request_id: b_audio,
            result: Ok(unified_audio_page_for_selection_test("stale-b.wav")),
        },
        ImportEvent::UnifiedAudioPartsPage {
            job_id: b.0,
            generation: b.1,
            request_id: b_audio,
            result: Err("stale B audio error".into()),
        },
        ImportEvent::UnifiedDocumentPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_doc_new,
            result: Ok(unified_document_page_for_selection_test(a, "current A")),
        },
        ImportEvent::UnifiedAudioPartsPage {
            job_id: a.0,
            generation: a.1,
            request_id: a_audio_new,
            result: Ok(unified_audio_page_for_selection_test("current-a.wav")),
        },
    ]);
}

#[test]
fn history_scan_does_not_recover_the_queue_and_queue_scan_is_explicit() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let view = app
        .dispatch(AppCommand::ScanHistory {
            destination: "archive".into(),
        })
        .unwrap();
    assert!(view.history_scan_pending);
    assert!(!view.queue_scan_pending);
    assert!(app.io.effects.iter().any(|effect| matches!(effect,
        ImportEffect::ScanHistory { destination } if destination == "archive"
    )));
    assert!(
        !app.io
            .effects
            .iter()
            .any(|effect| matches!(effect, ImportEffect::ScanQueue { .. }))
    );

    app.io.events.push_back(ImportEvent::History(Vec::new()));
    let view = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!view.history_scan_pending);
    assert!(!view.queue_scan_pending);

    let view = app
        .dispatch(AppCommand::ScanQueue {
            destination: "archive".into(),
        })
        .unwrap();
    assert!(view.queue_scan_pending);

    app.io.events.push_back(ImportEvent::Queue(Vec::new()));
    let view = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!view.history_scan_pending);
    assert!(!view.queue_scan_pending);
}

#[test]
fn queue_scan_failure_clears_pending_state_and_is_visible() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.dispatch(AppCommand::ScanQueue {
        destination: "missing-or-invalid".into(),
    })
    .unwrap();
    app.io.events.push_back(ImportEvent::Failed {
        job_id: JobId(0),
        generation: Generation::first(),
        message: "StorageCorrupt: destination is not a directory".into(),
    });

    let view = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(!view.queue_scan_pending);
    assert!(
        view.message
            .as_deref()
            .is_some_and(|message| message.contains("destination is not a directory"))
    );
}

#[test]
fn cancelling_duplicate_import_releases_only_the_new_source_snapshot() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let job_id = JobId(101);
    let generation = Generation::first();
    let destination = "archive".to_owned();
    app.view.duplicate_import_prompt = Some(DuplicateImportPrompt {
        request: ImportRequest {
            strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id,
            generation,
            source_path: "source.wav".into(),
            source_sha256: Some([1; 32]),
            source_samples: Some(16_000),
            model_path: "model.bin".into(),
            model_sha256: [2; 32],
            destination: destination.clone(),
            config: JobConfig {
                language: LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        },
        source_sha256: "01".repeat(32),
        source_samples: 16_000,
        publications: Vec::new(),
        export_basename: String::new(),
        revalidation_notice: None,
        resume_from: None,
        reserved_export_basename: None,
    });

    let view = app.dispatch(AppCommand::CancelDuplicateImport).unwrap();

    assert!(view.duplicate_import_prompt.is_none());
    assert_eq!(
        view.message.as_deref(),
        Some("Nouvelle transcription annulée.")
    );
    assert_eq!(
        app.io.effects,
        vec![ImportEffect::ReleaseSourceBinding {
            job_id,
            generation,
            destination,
        }]
    );
}

#[test]
fn stale_duplicate_dialog_response_cannot_submit_a_replacement() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let current = DuplicateImportPrompt {
        request: ImportRequest {
            strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id: JobId(201),
            generation: Generation::first(),
            source_path: "source.wav".into(),
            source_sha256: Some([1; 32]),
            source_samples: Some(16_000),
            model_path: "model.bin".into(),
            model_sha256: [2; 32],
            destination: "archive".into(),
            config: JobConfig {
                language: LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        },
        source_sha256: "01".repeat(32),
        source_samples: 16_000,
        publications: Vec::new(),
        export_basename: String::new(),
        revalidation_notice: None,
        resume_from: None,
        reserved_export_basename: None,
    };
    let mut stale = current.clone();
    stale.request.job_id = JobId(202);
    app.view.duplicate_import_prompt = Some(current);

    let result = app.dispatch(AppCommand::ResolveDuplicateImport {
        prompt: Box::new(stale),
        choice: DuplicateImportChoice::ReplaceAll,
    });

    assert!(matches!(result, Err(ApplicationError::InvalidCommand)));
    assert_eq!(app.io.effects, Vec::new());
    assert_eq!(
        app.view
            .duplicate_import_prompt
            .as_ref()
            .unwrap()
            .request
            .job_id,
        JobId(201)
    );
}

#[test]
fn queue_scheduler_proceeds_while_a_separate_duplicate_dialog_is_open() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let request = ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(203),
        generation: Generation::first(),
        source_path: "waiting.wav".into(),
        source_sha256: Some([3; 32]),
        source_samples: Some(16_000),
        model_path: "model.bin".into(),
        model_sha256: [2; 32],
        destination: "archive".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    };
    let mut duplicate_request = request.clone();
    duplicate_request.job_id = JobId(204);
    app.view.duplicate_import_prompt = Some(DuplicateImportPrompt {
        request: duplicate_request,
        source_sha256: "03".repeat(32),
        source_samples: 16_000,
        publications: Vec::new(),
        export_basename: String::new(),
        revalidation_notice: None,
        resume_from: None,
        reserved_export_basename: None,
    });
    app.view.queue.push(crate::ports::ImportQueueEntry {
        sequence: 1,
        request: request.clone(),
        status: crate::ports::ImportQueueStatus::Waiting,
        intent: Some(crate::ports::ImportQueueIntent::Transcribe),
        intent_order: Some(1),
    });

    app.schedule_next_queue_intent().unwrap();

    assert_eq!(
        app.active,
        Some(CommandIdentity {
            job_id: request.job_id,
            generation: request.generation
        })
    );
    assert!(app.io.effects.iter().any(|effect| matches!(effect, ImportEffect::ProcessQueued(actual) if actual.job_id == request.job_id)));
}

#[test]
fn duplicate_admission_resolves_during_other_active_work_exactly_once() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let request = ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(205),
        generation: Generation::first(),
        source_path: "duplicate.wav".into(),
        source_sha256: Some([5; 32]),
        source_samples: Some(16_000),
        model_path: "model.bin".into(),
        model_sha256: [2; 32],
        destination: "archive".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    };
    let prompt = DuplicateImportPrompt {
        request,
        source_sha256: "05".repeat(32),
        source_samples: 16_000,
        publications: Vec::new(),
        export_basename: String::new(),
        revalidation_notice: None,
        resume_from: None,
        reserved_export_basename: None,
    };
    app.active = Some(CommandIdentity {
        job_id: JobId(206),
        generation: Generation::first(),
    });
    app.view.duplicate_import_prompt = Some(prompt.clone());
    app.view.duplicate_import_intent = Some(crate::ports::ImportQueueIntent::Transcribe);

    app.dispatch(AppCommand::ResolveDuplicateImport {
        prompt: Box::new(prompt.clone()),
        choice: crate::ports::DuplicateImportChoice::CreateNew,
    })
    .unwrap();
    let effect_count = app.io.effects.len();
    let second_resolution = app.dispatch(AppCommand::ResolveDuplicateImport {
        prompt: Box::new(prompt),
        choice: crate::ports::DuplicateImportChoice::CreateNew,
    });

    assert_eq!(app.active.unwrap().job_id, JobId(206));
    assert_eq!(effect_count, 1);
    assert_eq!(app.io.effects.len(), effect_count);
    assert_eq!(second_resolution, Err(ApplicationError::InvalidCommand));
}

#[test]
fn model_guard_blocks_each_import_and_live_effect_route_before_submission() {
    let generation = Generation::first();
    let config = JobConfig {
        language: LanguageChoice::Automatic,
        compute: ComputeChoice::Cpu,
    };
    let import = ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(70),
        generation,
        source_path: "source.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "C:/unknown/model.bin".into(),
        model_sha256: [0; 32],
        destination: "archive".into(),
        config: config.clone(),
    };
    let live = LiveRequest {
        job_id: JobId(70),
        generation,
        model_path: import.model_path.clone(),
        model_sha256: [0; 32],
        destination: "archive".into(),
        group_offset_samples: 0,
        auto_stop_after_speech_samples: None,
        microphone: crate::microphone::MicrophoneChoice::WindowsDefault,
        microphone_gain_db: 0,
        config,
    };
    let snapshot = crate::model_registry::engine_snapshot(
        1,
        |_| crate::model_catalog::ModelAvailability::Ready,
        Vec::new(),
    );
    let commands = [
        AppCommand::StartImport {
            request: import.clone(),
        },
        AppCommand::EnqueueImport {
            request: import.clone(),
        },
        AppCommand::ProcessQueued {
            request: import.clone(),
        },
        AppCommand::ResumeInterrupted { request: import },
        AppCommand::StartLiveConfigured {
            request: live.clone(),
        },
        AppCommand::StartDirectLiveConfigured { request: live },
    ];

    for command in commands {
        let mut app = ImportApplication::new(ScanTestIo::default()).with_model_guard(
            crate::model_selection_app::ModelCommandGuard::new(
                crate::model_registry::engine_snapshot(
                    1,
                    |_| crate::model_catalog::ModelAvailability::Ready,
                    Vec::new(),
                ),
                1,
                ["C:/known/turbo.bin".to_owned()],
            ),
        );
        let view = app.dispatch(command).unwrap();
        assert!(app.io.effects.is_empty());
        assert!(view.message.as_deref().is_some_and(|message| {
            message.contains("Modèle indisponible") && message.contains("non reconnu")
        }));
    }
    drop(snapshot);
}

#[test]
fn turbo_existing_matrix_dispatches_all_1206_requests_to_effect_submission() {
    use crate::{
        model_catalog::{ModelAvailability, ModelId},
        model_registry::{TURBO_LANGUAGE_INPUTS, engine_snapshot, model},
        model_selection_app::{InferencePath, ModelCommandGuard},
    };

    let model_path =
        r"C:\Users\Cyril\AppData\Local\Programs\WhisperBuildDeps\models\ggml-large-v3-turbo.bin";
    let mut sha256 = [0; 32];
    let digest = model(ModelId::WhisperLargeV3Turbo).artifact.sha256;
    for (index, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16).unwrap();
    }
    let mut submitted = 0usize;

    for compute in [ComputeChoice::Cpu, ComputeChoice::Gpu, ComputeChoice::Auto] {
        for path in [InferencePath::Import, InferencePath::Live] {
            let mut languages = vec![LanguageChoice::Automatic];
            for (code, english_name) in TURBO_LANGUAGE_INPUTS {
                languages.push(LanguageChoice::Manual(code.into()));
                languages.push(LanguageChoice::Manual(english_name.into()));
            }
            for language in languages {
                let generation = Generation::first();
                let job_id = JobId(submitted as u128);
                let config = JobConfig { language, compute };
                let guard = ModelCommandGuard::new(
                    engine_snapshot(1, |_| ModelAvailability::Ready, Vec::new()),
                    1,
                    [model_path.to_owned()],
                );
                let mut app = ImportApplication::new(ScanTestIo::default()).with_model_guard(guard);
                match path {
                    InferencePath::Import => {
                        app.dispatch(AppCommand::StartImport {
                            request: ImportRequest {
                                strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
                                job_id,
                                generation,
                                source_path: "source.wav".into(),
                                source_sha256: None,
                                source_samples: None,
                                model_path: model_path.into(),
                                model_sha256: sha256,
                                destination: "archive".into(),
                                config,
                            },
                        })
                        .unwrap();
                        assert!(matches!(
                            app.io.effects.as_slice(),
                            [ImportEffect::EnqueueForTranscription(_)]
                        ));
                    }
                    InferencePath::Live => {
                        app.dispatch(AppCommand::StartLiveConfigured {
                            request: LiveRequest {
                                job_id,
                                generation,
                                model_path: model_path.into(),
                                model_sha256: sha256,
                                destination: "archive".into(),
                                group_offset_samples: 0,
                                auto_stop_after_speech_samples: None,
                                microphone: crate::microphone::MicrophoneChoice::WindowsDefault,
                                microphone_gain_db: 0,
                                config,
                            },
                        })
                        .unwrap();
                        assert!(matches!(
                            app.io.effects.as_slice(),
                            [ImportEffect::StartLive(_)]
                        ));
                    }
                }
                submitted += 1;
            }
        }
    }
    assert_eq!(submitted, 1_206);
}

#[test]
fn stale_audio_pages_reset_revision_and_preserve_real_errors_and_request_identity() {
    for stale in [
        "StaleResponse: unified audio parts changed",
        "StaleResponse: unified audio parts changed during read",
    ] {
        let mut app = ImportApplication::new(ScanTestIo::default());
        let key = (JobId(99181), Generation::first());
        app.add_unified_session_card(key.0, key.1, "archive".into(), "audio.wav".into(), true);
        app.dispatch(AppCommand::SelectUnifiedSession {
            job_id: key.0,
            generation: key.1,
        })
        .unwrap();
        app.view.unified_parakeet_sessions[0].audio_parts_revision = 41;
        app.view
            .selected_unified_session
            .as_mut()
            .unwrap()
            .audio_parts_page = Some(crate::ports::UnifiedAudioPartPage {
            revision: 41,
            offset: 0,
            entries: vec![],
            next_offset: None,
        });
        app.dispatch(AppCommand::ReadUnifiedAudioPartsPage {
            job_id: key.0,
            generation: key.1,
            expected_revision: 41,
            offset: 0,
        })
        .unwrap();
        let request_id = match app.io.effects.last().unwrap() {
            ImportEffect::ReadUnifiedAudioPartsPage { request_id, .. } => *request_id,
            other => panic!("unexpected effect {other:?}"),
        };
        assert_stale_audio_page_response(&mut app, key, request_id, stale);
        assert_fresh_audio_page_response(&mut app, key);
        assert_real_audio_page_error_survives_progress(&mut app, key);
    }
}

fn assert_stale_audio_page_response(
    app: &mut ImportApplication<ScanTestIo>,
    key: (JobId, Generation),
    request_id: u64,
    stale: &str,
) {
    app.handle_unified_capture_event(ImportEvent::UnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        request_id: request_id + 1,
        result: Err(stale.into()),
    })
    .unwrap();
    assert_eq!(
        app.view.unified_parakeet_sessions[0].audio_parts_revision,
        41
    );
    app.handle_unified_capture_event(ImportEvent::UnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        request_id,
        result: Err(stale.into()),
    })
    .unwrap();
    assert_eq!(
        app.view.unified_parakeet_sessions[0].audio_parts_revision,
        0
    );
    let selected = app.view.selected_unified_session.as_ref().unwrap();
    assert_eq!(selected.audio_parts_error.as_deref(), Some(stale));
    assert_eq!(selected.audio_parts_page.as_ref().unwrap().revision, 41);
}

fn assert_fresh_audio_page_response(
    app: &mut ImportApplication<ScanTestIo>,
    key: (JobId, Generation),
) {
    app.dispatch(AppCommand::ReadUnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        expected_revision: 0,
        offset: 0,
    })
    .unwrap();
    let fresh_id = match app.io.effects.last().unwrap() {
        ImportEffect::ReadUnifiedAudioPartsPage {
            request_id,
            expected_revision: 0,
            ..
        } => *request_id,
        other => panic!("fresh revision request missing: {other:?}"),
    };
    let selected = app.view.selected_unified_session.as_ref().unwrap();
    assert_eq!(selected.audio_parts_error, None);
    app.handle_unified_capture_event(ImportEvent::UnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        request_id: fresh_id,
        result: Ok(crate::ports::UnifiedAudioPartPage {
            revision: 72,
            offset: 0,
            entries: vec![],
            next_offset: None,
        }),
    })
    .unwrap();
    assert_eq!(
        app.view.unified_parakeet_sessions[0].audio_parts_revision,
        72
    );
    let selected = app.view.selected_unified_session.as_ref().unwrap();
    assert_eq!(selected.audio_parts_page.as_ref().unwrap().revision, 72);
}

fn assert_real_audio_page_error_survives_progress(
    app: &mut ImportApplication<ScanTestIo>,
    key: (JobId, Generation),
) {
    app.dispatch(AppCommand::ReadUnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        expected_revision: 72,
        offset: 0,
    })
    .unwrap();
    let corrupt_id = match app.io.effects.last().unwrap() {
        ImportEffect::ReadUnifiedAudioPartsPage { request_id, .. } => *request_id,
        _ => unreachable!(),
    };
    app.handle_unified_capture_event(ImportEvent::UnifiedAudioPartsPage {
        job_id: key.0,
        generation: key.1,
        request_id: corrupt_id,
        result: Err("StorageCorrupt: damaged index".into()),
    })
    .unwrap();
    app.handle_unified_capture_event(ImportEvent::ParakeetCaptureProgress {
        job_id: key.0,
        generation: key.1,
        session_id: 1,
        captured_samples: 100,
        audio_durable_samples: 100,
    })
    .unwrap();
    assert_eq!(
        app.view
            .selected_unified_session
            .as_ref()
            .unwrap()
            .audio_parts_error
            .as_deref(),
        Some("StorageCorrupt: damaged index")
    );
}

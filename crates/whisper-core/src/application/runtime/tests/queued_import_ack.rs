use crate::ports::ImportQueueIntent;

#[test]
fn queued_confirmations_are_fifo_and_do_not_preempt_the_active_import() {
    let active = queued_request(JobId(980), ComputeChoice::Cpu);
    let first = queued_request(JobId(981), ComputeChoice::Gpu);
    let second = queued_request(JobId(982), ComputeChoice::Cpu);
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity {
        job_id: active.job_id,
        generation: active.generation,
    });
    app.request = Some(active.clone());
    app.view.active_job = Some((active.job_id, JobState::Running));
    app.view.active_generation = Some(active.generation);
    app.view.queue = vec![
        queue_entry(active.clone(), 1, ImportQueueStatus::Running, Some(1)),
        queue_entry(first.clone(), 2, ImportQueueStatus::Imported, None),
        queue_entry(second.clone(), 3, ImportQueueStatus::Imported, None),
    ];

    app.dispatch(AppCommand::ProcessQueued {
        request: first.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::ProcessQueued {
        request: second.clone(),
    })
    .unwrap();
    assert_eq!(app.active.unwrap().job_id, active.job_id);
    assert_eq!(queued_process_count_for(&app, first.job_id), 0);
    assert_eq!(queued_process_count_for(&app, second.job_id), 0);
    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::SetQueueIntent { job_id, intent: Some(ImportQueueIntent::Transcribe), .. }
            if *job_id == first.job_id
    )));
    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::SetQueueIntent { job_id, intent: Some(ImportQueueIntent::Transcribe), .. }
            if *job_id == second.job_id
    )));

    app.io.events.push_back(ImportEvent::Queue(vec![
        queue_entry(active.clone(), 1, ImportQueueStatus::Running, Some(1)),
        queue_entry(first.clone(), 2, ImportQueueStatus::Waiting, Some(2)),
        queue_entry(second.clone(), 3, ImportQueueStatus::Waiting, Some(3)),
    ]));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(queued_process_count_for(&app, first.job_id), 0);

    app.io.events.push_back(ImportEvent::Published {
        job_id: active.job_id,
        generation: active.generation,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    app.io.events.push_back(ImportEvent::Queue(vec![
        queue_entry(active.clone(), 1, ImportQueueStatus::Published, None),
        queue_entry(first.clone(), 2, ImportQueueStatus::Waiting, Some(2)),
        queue_entry(second.clone(), 3, ImportQueueStatus::Waiting, Some(3)),
    ]));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.active.unwrap().job_id, first.job_id);
    assert_eq!(queued_process_count_for(&app, first.job_id), 1);
    assert_eq!(queued_process_count_for(&app, second.job_id), 0);
    let scheduled_first = app.io.effects.iter().find_map(|effect| match effect {
        ImportEffect::ProcessQueued(request) if request.job_id == first.job_id => Some(request),
        _ => None,
    });
    assert_eq!(scheduled_first.unwrap().config.compute, ComputeChoice::Gpu);

    app.io.events.push_back(ImportEvent::Published {
        job_id: first.job_id,
        generation: first.generation,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    app.io.events.push_back(ImportEvent::Queue(vec![
        queue_entry(active, 1, ImportQueueStatus::Published, None),
        queue_entry(first.clone(), 2, ImportQueueStatus::Published, None),
        queue_entry(second.clone(), 3, ImportQueueStatus::Waiting, Some(3)),
    ]));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.active.unwrap().job_id, second.job_id);
    assert_eq!(queued_process_count_for(&app, first.job_id), 1);
    assert_eq!(queued_process_count_for(&app, second.job_id), 1);
    app.schedule_next_queue_intent().unwrap();
    assert_eq!(queued_process_count_for(&app, first.job_id), 1);
    assert_eq!(queued_process_count_for(&app, second.job_id), 1);
}

#[test]
fn selected_model_and_transcription_intent_are_reused_after_queue_ack() {
    let mut unbound = queued_request(JobId(990), ComputeChoice::Auto);
    unbound.model_path.clear();
    unbound.model_sha256 = [0; 32];
    let mut selected = unbound.clone();
    selected.model_path = "selected-model.gguf".into();
    selected.model_sha256 = [8; 32];
    selected.config.compute = ComputeChoice::Cpu;
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.view.queue = vec![queue_entry(
        unbound.clone(),
        1,
        ImportQueueStatus::Imported,
        None,
    )];

    app.dispatch(AppCommand::ProcessQueued {
        request: selected.clone(),
    })
    .unwrap();

    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::SetQueueIntent {
            request: Some(request),
            intent: Some(ImportQueueIntent::Transcribe),
            ..
        } if request == &selected
    )));
    let mut acknowledged = queue_entry(selected.clone(), 1, ImportQueueStatus::Waiting, Some(1));
    acknowledged.intent = Some(ImportQueueIntent::Transcribe);
    app.io
        .events
        .push_back(ImportEvent::Queue(vec![acknowledged]));

    app.dispatch(AppCommand::Refresh).unwrap();

    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::ProcessQueued(request) if request == &selected
    )));
    assert!(!app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::ProcessQueued(request) if request.is_model_unbound()
    )));
}

#[test]
fn reprocess_queue_admission_ack_schedules_the_new_identity() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    let source_sha256 = "03".repeat(32);
    let destination = "archive".to_owned();
    let source_path = "original.wav".to_owned();
    let target = crate::ports::TreatmentIdentity {
        destination: destination.clone(),
        job_id: JobId(991),
        generation: Generation::first(),
    };
    app.history_destination = Some(destination.clone());
    app.view.history = vec![crate::application::ArchiveHistoryItem {
        job_id: target.job_id,
        generation: target.generation,
        complete: true,
        source_sha256: source_sha256.clone(),
        source_path: Some(source_path.clone()),
        text_path: None,
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: None,
        live_recovery: None,
    }];
    let submitted = queued_request(JobId(992), ComputeChoice::Cpu);
    let submitted_identity = (submitted.job_id, submitted.generation);
    let operation = crate::ports::ReprocessHistoryTreatment {
        target,
        expected_source_sha256: source_sha256,
        request: crate::ports::ImportRequest {
            source_path,
            source_sha256: Some([3; 32]),
            destination,
            ..submitted.clone()
        },
    };

    app.dispatch(AppCommand::ReprocessHistoryTreatment {
        operation: Box::new(operation),
    })
    .unwrap();

    assert!(app.view.pending_queue_intents.contains(&(
        submitted_identity.0,
        submitted_identity.1,
        ImportQueueIntent::Transcribe,
    )));
    let mut stale_collision =
        queue_entry(submitted.clone(), 1, ImportQueueStatus::Waiting, Some(1));
    stale_collision.intent = Some(ImportQueueIntent::Transcribe);
    app.io
        .events
        .push_back(ImportEvent::Queue(vec![stale_collision]));
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.io.effects.iter().all(|effect| !matches!(
        effect,
        ImportEffect::ProcessQueued(request) if request.job_id == submitted_identity.0
    )));
    assert!(app.pending_admission_acks.contains(&CommandIdentity {
        job_id: submitted_identity.0,
        generation: submitted_identity.1,
    }));
    let admitted = queued_request(JobId(993), ComputeChoice::Cpu);
    app.io.events.push_back(ImportEvent::QueueAdmission {
        submitted_job_id: submitted_identity.0,
        submitted_generation: submitted_identity.1,
        admitted_job_id: admitted.job_id,
        admitted_generation: admitted.generation,
        queue: vec![queue_entry(
            admitted.clone(),
            1,
            ImportQueueStatus::Waiting,
            Some(1),
        )],
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert!(app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::ProcessQueued(request) if request == &admitted
    )));
    assert!(!app.pending_admission_acks.contains(&CommandIdentity {
        job_id: submitted_identity.0,
        generation: submitted_identity.1,
    }));
    assert!(
        !app.view
            .pending_queue_intents
            .iter()
            .any(|(job_id, generation, _)| {
                *job_id == submitted_identity.0 && *generation == submitted_identity.1
            })
    );
}

#[test]
fn unrequested_collision_admission_does_not_start_an_imported_copy() {
    let submitted = queued_request(JobId(995), ComputeChoice::Auto);
    let admitted = queued_request(JobId(996), ComputeChoice::Auto);
    let copy_waiting_for_user = queued_request(JobId(997), ComputeChoice::Auto);
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.pending_enqueues.push(CommandIdentity {
        job_id: submitted.job_id,
        generation: submitted.generation,
    });
    app.io.events.push_back(ImportEvent::QueueAdmission {
        submitted_job_id: submitted.job_id,
        submitted_generation: submitted.generation,
        admitted_job_id: admitted.job_id,
        admitted_generation: admitted.generation,
        queue: vec![
            queue_entry(admitted, 1, ImportQueueStatus::Imported, None),
            queue_entry(
                copy_waiting_for_user.clone(),
                2,
                ImportQueueStatus::Imported,
                None,
            ),
        ],
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert!(!app.io.effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::ProcessQueued(request) if request.job_id == copy_waiting_for_user.job_id
    )));
    assert!(app.view.pending_queue_intents.is_empty());
}

#[test]
fn same_identity_admission_ack_clears_pending_without_remap_message() {
    let request = queued_request(JobId(1001), ComputeChoice::Auto);
    let identity = CommandIdentity {
        job_id: request.job_id,
        generation: request.generation,
    };
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.pending_enqueues.push(identity);
    app.pending_admission_acks.push(identity);
    app.io.events.push_back(ImportEvent::QueueAdmission {
        submitted_job_id: identity.job_id,
        submitted_generation: identity.generation,
        admitted_job_id: identity.job_id,
        admitted_generation: identity.generation,
        queue: vec![queue_entry(request, 1, ImportQueueStatus::Imported, None)],
    });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert!(!app.pending_enqueues.contains(&identity));
    assert!(!app.pending_admission_acks.contains(&identity));
    assert_eq!(
        app.view.message.as_deref(),
        Some("Demande ajoutée à la file durable.")
    );
    assert!(
        !app.view
            .message
            .as_deref()
            .unwrap()
            .contains("nouvel identifiant")
    );
}

#[test]
fn recent_queue_failure_survives_next_job_message_and_does_not_invent_old_cause() {
    let failed = queued_request(JobId(998), ComputeChoice::Cpu);
    let waiting = queued_request(JobId(999), ComputeChoice::Auto);
    let old = queued_request(JobId(1000), ComputeChoice::Cpu);
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.active = Some(CommandIdentity {
        job_id: failed.job_id,
        generation: failed.generation,
    });
    app.request = Some(failed.clone());
    app.view.queue = vec![
        queue_entry(failed.clone(), 1, ImportQueueStatus::Running, Some(1)),
        queue_entry(waiting.clone(), 2, ImportQueueStatus::Waiting, Some(2)),
        queue_entry(old.clone(), 3, ImportQueueStatus::Failed, None),
    ];
    app.io.events.push_back(ImportEvent::Failed {
        job_id: failed.job_id,
        generation: failed.generation,
        message: "StorageUnsafePath: C:/private/secret.wav".into(),
    });

    app.dispatch(AppCommand::Refresh).unwrap();
    app.view.message = Some("Préparation du prochain traitement…".into());

    let notice = app.view.recent_queue_failures.first().unwrap();
    assert_eq!(notice.job_id, failed.job_id);
    assert_eq!(notice.generation, failed.generation);
    assert!(notice.message.contains("fichier du traitement a changé"));
    assert!(!notice.message.contains("C:/private"));
    assert!(
        !app.view
            .recent_queue_failures
            .iter()
            .any(|notice| { notice.job_id == old.job_id && notice.generation == old.generation })
    );
    assert!(
        app.view
            .message
            .as_deref()
            .unwrap()
            .contains("prochain traitement")
    );
}

fn queued_request(job_id: JobId, compute: ComputeChoice) -> ImportRequest {
    ImportRequest {
        strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation: Generation::first(),
        source_path: format!("{job_id:?}.wav"),
        source_sha256: Some([job_id.0 as u8; 32]),
        source_samples: Some(16_000),
        model_path: "model.bin".into(),
        model_sha256: [2; 32],
        destination: "archive".into(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute,
        },
    }
}

fn queue_entry(
    request: ImportRequest,
    sequence: u64,
    status: ImportQueueStatus,
    intent_order: Option<u64>,
) -> ImportQueueEntry {
    ImportQueueEntry {
        sequence,
        request,
        status,
        intent: (status == ImportQueueStatus::Waiting || status == ImportQueueStatus::Running)
            .then_some(ImportQueueIntent::Transcribe),
        intent_order,
    }
}

fn queued_process_count_for(app: &ImportApplication<ScanTestIo>, job_id: JobId) -> usize {
    app.io
        .effects
        .iter()
        .filter(|effect| matches!(effect, ImportEffect::ProcessQueued(request) if request.job_id == job_id))
        .count()
}

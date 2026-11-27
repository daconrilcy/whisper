use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use whisper_core::{
    AppCommand, Application, ComputeChoice, Generation, ImportApplication, ImportEffect,
    ImportEvent, ImportIoPort, ImportRequest, JobConfig, JobId, JobState, LanguageChoice,
    SegmentId, SourceRange,
    ports::{PortError, WorkerSegment},
};

#[derive(Default)]
struct FakeState {
    effects: Vec<ImportEffect>,
    events: VecDeque<ImportEvent>,
    refuse_publish: bool,
}
#[derive(Clone, Default)]
struct FakeIo(Rc<RefCell<FakeState>>);
impl ImportIoPort for FakeIo {
    fn submit(&mut self, effect: ImportEffect) -> Result<(), PortError> {
        if self.0.borrow().refuse_publish && matches!(effect, ImportEffect::Publish { .. }) {
            return Err(PortError::Failed("publication refused".into()));
        }
        self.0.borrow_mut().effects.push(effect);
        Ok(())
    }
    fn poll(&mut self) -> Result<Option<ImportEvent>, PortError> {
        Ok(self.0.borrow_mut().events.pop_front())
    }
}

fn request(job_id: JobId) -> ImportRequest {
    ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation: Generation::first(),
        source_path: "sample.wav".into(),
        source_sha256: None,
        source_samples: None,
        model_path: "approved-model.bin".into(),
        model_sha256: [7; 32],
        destination: "archive".into(),
        config: JobConfig {
            language: LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Cpu,
        },
    }
}

fn acknowledge_start_import(app: &mut ImportApplication<FakeIo>, io: &FakeIo) {
    let request =
        io.0.borrow()
            .effects
            .iter()
            .rev()
            .find_map(|effect| match effect {
                ImportEffect::EnqueueForTranscription(request) => Some(request.clone()),
                _ => None,
            })
            .expect("start import enqueued a durable intent");
    io.0.borrow_mut()
        .events
        .push_back(waiting_queue_ack(request));
    app.dispatch(AppCommand::Refresh).unwrap();
}

fn waiting_queue_ack(request: ImportRequest) -> ImportEvent {
    ImportEvent::Queue(vec![whisper_core::ports::ImportQueueEntry {
        sequence: 1,
        request,
        status: whisper_core::ports::ImportQueueStatus::Waiting,
        intent: Some(whisper_core::ports::ImportQueueIntent::Transcribe),
        intent_order: Some(1),
    }])
}

fn acknowledge_terminal_queue_status(
    app: &mut ImportApplication<FakeIo>,
    io: &FakeIo,
    job_id: JobId,
    generation: Generation,
    status: whisper_core::ports::ImportQueueStatus,
) {
    let mut queue = app.view().queue;
    let entry = queue
        .iter_mut()
        .find(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
        .expect("terminal status belongs to a queued import");
    entry.status = status;
    entry.intent = None;
    entry.intent_order = None;
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Queue(queue));
    app.dispatch(AppCommand::Refresh).unwrap();
}

#[test]
fn published_result_dominates_late_stop_before_queue_acknowledgement() {
    let job_id = JobId(40);
    let generation = Generation::first();
    let io = FakeIo::default();
    let mut app = ImportApplication::new(io.clone());
    app.dispatch(AppCommand::StartImport {
        request: request(job_id),
    })
    .unwrap();
    acknowledge_start_import(&mut app, &io);
    let mut prepared = request(job_id);
    prepared.source_sha256 = Some([3; 32]);
    prepared.source_samples = Some(1);
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Prepared(prepared));
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Progress {
        job_id,
        generation,
        completed_samples: 1,
        total_samples: 1,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::End {
        job_id,
        generation,
        last_sequence: 0,
        last_offset: 1,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Published { job_id, generation });
    app.dispatch(AppCommand::Refresh).unwrap();
    let effects_before_late_stop = io.0.borrow().effects.len();

    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Stopped { job_id, generation });
    let view = app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(view.active_job, Some((job_id, JobState::Complete)));
    assert_eq!(io.0.borrow().effects.len(), effects_before_late_stop);
    assert!(io.0.borrow().effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::SetQueueStatus {
            job_id: actual,
            status: whisper_core::ports::ImportQueueStatus::Published,
            ..
        } if *actual == job_id
    )));
    assert!(!io.0.borrow().effects.iter().any(|effect| matches!(
        effect,
        ImportEffect::SetQueueStatus {
            job_id: actual,
            status: whisper_core::ports::ImportQueueStatus::Cancelled,
            ..
        } if *actual == job_id
    )));
}

#[test]
fn published_queue_write_failure_is_visible_and_waits_for_safe_reconciliation() {
    let mut published = request(JobId(42));
    published.source_samples = Some(1);
    let next = request(JobId(43));
    let generation = published.generation;
    let (mut app, io) = publish_with_waiting_successor(&published, &next);
    assert_eq!(
        app.view().active_job,
        Some((published.job_id, JobState::Complete))
    );
    assert_eq!(
        queued_process_count(&io, next.job_id),
        0,
        "the next intent remains blocked until Published is durably acknowledged"
    );

    io.0.borrow_mut().events.push_back(ImportEvent::Failed {
        job_id: published.job_id,
        generation,
        message: "StorageUnavailable: queue sync failed".into(),
    });
    io.0.borrow_mut().events.push_back(ImportEvent::Stopped {
        job_id: published.job_id,
        generation,
    });
    let failed_view = app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(
        failed_view.active_job,
        Some((published.job_id, JobState::Complete))
    );
    assert!(failed_view.message.as_deref().is_some_and(|message| {
        message.contains("StorageUnavailable") && message.contains("publié")
    }));
    assert!(io.0.borrow().effects.iter().all(|effect| !matches!(
        effect,
        ImportEffect::SetQueueStatus {
            job_id,
            status: whisper_core::ports::ImportQueueStatus::Cancelled
                | whisper_core::ports::ImportQueueStatus::Failed,
            ..
        } if *job_id == published.job_id
    )));
    assert_eq!(queued_process_count(&io, next.job_id), 0);

    reconcile_published_queue(&mut app, &io, published.job_id, failed_view.queue);
    assert_eq!(queued_process_count(&io, next.job_id), 1);
    assert_eq!(queued_process_count(&io, published.job_id), 1);
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(queued_process_count(&io, next.job_id), 1);
}

fn publish_with_waiting_successor(
    published: &ImportRequest,
    next: &ImportRequest,
) -> (ImportApplication<FakeIo>, FakeIo) {
    let io = FakeIo::default();
    let generation = published.generation;
    let mut app = ImportApplication::new(io.clone());
    app.dispatch(AppCommand::StartImport {
        request: published.clone(),
    })
    .unwrap();
    acknowledge_start_import(&mut app, &io);

    let mut queue = app.view().queue;
    let mut next_entry = waiting_queue_ack(next.clone());
    let ImportEvent::Queue(ref mut entries) = next_entry else {
        unreachable!();
    };
    entries[0].sequence = 2;
    entries[0].intent_order = Some(2);
    queue.extend(entries.iter().cloned());
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Queue(queue));
    app.dispatch(AppCommand::Refresh).unwrap();

    let mut prepared = published.clone();
    prepared.source_sha256 = Some([3; 32]);
    prepared.source_samples = Some(1);
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Prepared(prepared));
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Ready {
        job_id: published.job_id,
        generation,
        backend: "CPU".into(),
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Progress {
        job_id: published.job_id,
        generation,
        completed_samples: 1,
        total_samples: 1,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::End {
        job_id: published.job_id,
        generation,
        last_sequence: 0,
        last_offset: 1,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Published {
        job_id: published.job_id,
        generation,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    (app, io)
}

fn reconcile_published_queue(
    app: &mut ImportApplication<FakeIo>,
    io: &FakeIo,
    published_job: JobId,
    mut reconciled: Vec<whisper_core::ports::ImportQueueEntry>,
) {
    let published_entry = reconciled
        .iter_mut()
        .find(|entry| entry.request.job_id == published_job)
        .unwrap();
    published_entry.status = whisper_core::ports::ImportQueueStatus::Published;
    published_entry.intent = None;
    published_entry.intent_order = None;
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Queue(reconciled));
    app.dispatch(AppCommand::Refresh).unwrap();
}

fn queued_process_count(io: &FakeIo, job_id: JobId) -> usize {
    io.0.borrow()
        .effects
        .iter()
        .filter(|effect| matches!(effect, ImportEffect::ProcessQueued(request) if request.job_id == job_id))
        .count()
}

#[test]
fn end_offset_and_segment_ranges_are_validated_before_publication() {
    let job_id = JobId(41);
    let generation = Generation::first();
    let io = FakeIo::default();
    let mut app = ImportApplication::new(io.clone());
    app.dispatch(AppCommand::StartImport {
        request: request(job_id),
    })
    .unwrap();
    acknowledge_start_import(&mut app, &io);
    let mut prepared = request(job_id);
    prepared.source_sha256 = Some([3; 32]);
    prepared.source_samples = Some(80);
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Prepared(prepared));
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Segment(WorkerSegment {
            job_id,
            generation,
            instance_id: 1,
            segment_id: SegmentId(1),
            range: SourceRange::new(100, 120, 16_000).unwrap(),
            text: "segment beyond End".into(),
        }));
    assert_eq!(
        app.dispatch(AppCommand::Refresh),
        Err(whisper_core::application::ApplicationError::InvalidCommand),
        "segment range beyond prepared source duration must be rejected"
    );
    assert!(
        !io.0
            .borrow()
            .effects
            .iter()
            .any(|effect| matches!(effect, ImportEffect::PersistSegment(_)))
    );
    io.0.borrow_mut().events.push_back(ImportEvent::Progress {
        job_id,
        generation,
        completed_samples: 80,
        total_samples: 80,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::End {
        job_id,
        generation,
        last_sequence: 0,
        last_offset: 81,
    });
    assert_eq!(
        app.dispatch(AppCommand::Refresh),
        Err(whisper_core::application::ApplicationError::InvalidCommand)
    );
    assert!(
        !io.0
            .borrow()
            .effects
            .iter()
            .any(|effect| matches!(effect, ImportEffect::Publish { .. }))
    );
}

#[test]
fn failed_stop_receipt_is_visible_and_does_not_leave_cancelling_stuck() {
    let io = FakeIo::default();
    let mut app = ImportApplication::new(io.clone());
    let job_id = JobId(51);
    let generation = Generation::first();
    app.dispatch(AppCommand::StartImport {
        request: request(job_id),
    })
    .unwrap();
    acknowledge_start_import(&mut app, &io);
    app.dispatch(AppCommand::Stop { job_id, generation })
        .unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Failed {
        job_id,
        generation,
        message: "worker stopped before readiness".into(),
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    let view = app.view();
    assert_eq!(view.active_job, Some((job_id, JobState::Cancelled)));
    assert!(
        view.message
            .as_deref()
            .is_some_and(|message| message.contains("Arrêt confirmé"))
    );
    acknowledge_terminal_queue_status(
        &mut app,
        &io,
        job_id,
        generation,
        whisper_core::ports::ImportQueueStatus::Failed,
    );
}

#[test]
fn invalid_wire_constructible_ranges_are_rejected_before_persistence() {
    for range in [
        SourceRange {
            start_sample: 8,
            end_sample: 8,
            sample_rate_hz: 16_000,
        },
        SourceRange {
            start_sample: 0,
            end_sample: 8,
            sample_rate_hz: 0,
        },
        SourceRange {
            start_sample: 0,
            end_sample: 8,
            sample_rate_hz: 48_000,
        },
    ] {
        let io = FakeIo::default();
        let mut app = ImportApplication::new(io.clone());
        let job_id = JobId(61);
        let generation = Generation::first();
        app.dispatch(AppCommand::StartImport {
            request: request(job_id),
        })
        .unwrap();
        acknowledge_start_import(&mut app, &io);
        let mut prepared = request(job_id);
        prepared.source_sha256 = Some([3; 32]);
        prepared.source_samples = Some(80);
        io.0.borrow_mut()
            .events
            .push_back(ImportEvent::Prepared(prepared));
        app.dispatch(AppCommand::Refresh).unwrap();
        io.0.borrow_mut()
            .events
            .push_back(ImportEvent::Segment(WorkerSegment {
                job_id,
                generation,
                instance_id: 1,
                segment_id: SegmentId(1),
                range,
                text: "invalid range".into(),
            }));
        assert_eq!(
            app.dispatch(AppCommand::Refresh),
            Err(whisper_core::application::ApplicationError::InvalidCommand)
        );
        assert!(!io.0.borrow().effects.iter().any(|effect| matches!(
            effect,
            ImportEffect::PersistSegment(_) | ImportEffect::Publish { .. }
        )));
    }
}

#[test]
fn refused_publish_never_becomes_complete() {
    let io = FakeIo::default();
    let mut app = ImportApplication::new(io.clone());
    let job_id = JobId(62);
    let generation = Generation::first();
    app.dispatch(AppCommand::StartImport {
        request: request(job_id),
    })
    .unwrap();
    acknowledge_start_import(&mut app, &io);
    let mut prepared = request(job_id);
    prepared.source_sha256 = Some([3; 32]);
    prepared.source_samples = Some(1);
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::Prepared(prepared));
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::Progress {
        job_id,
        generation,
        completed_samples: 1,
        total_samples: 1,
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut().events.push_back(ImportEvent::End {
        job_id,
        generation,
        last_sequence: 0,
        last_offset: 1,
    });
    io.0.borrow_mut().refuse_publish = true;
    assert_eq!(
        app.dispatch(AppCommand::Refresh),
        Err(whisper_core::application::ApplicationError::PortUnavailable)
    );
    assert_ne!(app.view().active_job, Some((job_id, JobState::Complete)));
    assert!(!matches!(
        io.0.borrow().effects.last(),
        Some(ImportEffect::Publish { .. })
    ));
}

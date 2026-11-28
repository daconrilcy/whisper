use super::*;
#[path = "resume_cascade/checkpoints.rs"]
mod checkpoint_tests;
#[path = "resume_cascade/polling.rs"]
mod polling;
pub(in crate::worker_ipc::tests::unified_cascade_admission) use polling::wait_for_published_capture_history;

struct ImportEventTraceGuard;

impl ImportEventTraceGuard {
    fn install(trace: Arc<Mutex<Vec<String>>>) -> Self {
        IMPORT_PORT_EVENT_TRACE.with(|slot| *slot.borrow_mut() = Some(trace));
        Self
    }
}

impl Drop for ImportEventTraceGuard {
    fn drop(&mut self) {
        IMPORT_PORT_EVENT_TRACE.with(|slot| *slot.borrow_mut() = None);
    }
}

pub(super) fn refresh_published_capture_history(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
    destination: &str,
) -> whisper_core::AppView {
    app.dispatch(AppCommand::Refresh).unwrap_or_else(|error| {
        let events = IMPORT_PORT_EVENT_TRACE.with(|trace| {
            trace.borrow().as_ref().map_or_else(Vec::new, |events| {
                events.lock().expect("import event trace lock").clone()
            })
        });
        panic!(
            "Refresh failed while waiting for {job_id:?}/{generation:?}; selected destination={destination:?}, view={:?}, last events={events:?}: {error:?}",
            app.view()
        );
    })
}

pub(super) fn wait_for_published_queue_ack(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
    destination: &str,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view.queue.iter().any(|entry| {
            entry.request.job_id == job_id
                && entry.request.generation == generation
                && entry.status == crate::queue_store::QueueStatus::Published
        }) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!(
        "automatic queue acknowledgement did not complete for {job_id:?}/{generation:?} at {destination:?}: {:?}",
        app.view()
    );
}

#[test]
fn stopped_unified_capture_records_logical_stream_and_first_wav_proofs_separately() {
    let SegmentedCaptureFixture {
        root,
        settings_root,
        request,
        prepared,
        runtime,
    } = stop_segmented_capture_fixture();
    assert_capture_admission(&root, &settings_root, &request, &prepared);
    drop(runtime);
    drop(attempt_unified_capture_resume(
        &settings_root,
        &prepared,
        true,
    ));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resumed_capture_publication_cascade_removes_checkpoint_and_final_generation() {
    let SegmentedCaptureFixture {
        root,
        settings_root,
        prepared,
        runtime,
        ..
    } = stop_segmented_capture_fixture();
    drop(runtime);
    let (mut app, resumed) = attempt_unified_capture_resume(&settings_root, &prepared, true)
        .expect("verified resume starts the next generation");
    let event_trace = Arc::new(Mutex::new(Vec::new()));
    let _trace_guard = ImportEventTraceGuard::install(Arc::clone(&event_trace));
    wait_for_published_capture_history(
        &mut app,
        resumed.job_id,
        resumed.generation,
        resumed.destination.clone(),
    );
    wait_for_published_queue_ack(
        &mut app,
        resumed.job_id,
        resumed.generation,
        &resumed.destination,
    );
    let history = app.view();
    let row = history
        .history
        .iter()
        .find(|row| row.job_id == resumed.job_id && row.generation == resumed.generation)
        .expect("resumed generation is projected after publication");
    let source = PathBuf::from(row.source_path.as_deref().unwrap());
    let source_sha256 = row.source_sha256.clone();
    let old = crate::archive::ArchiveStore::scan_read_only(&PathBuf::from(&resumed.destination))
        .unwrap()
        .into_iter()
        .find(|entry| entry.job_id == resumed.job_id && entry.generation == prepared.generation)
        .expect("old checkpoint remains visible to cascade planning");
    assert!(!old.complete);

    let preview = prepare_app_cascade(&mut app, cascade_request(&resumed, source_sha256, &source));
    assert_eq!(
        preview.stage,
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
    );
    assert_eq!(preview.treatment_count, 2);
    app.dispatch(AppCommand::ConfirmCascadeRemoval {
        operation: preview.operation,
    })
    .unwrap();
    wait_for_cascade_complete(&mut app, preview.operation);
    wait_for_history_removal(&mut app, resumed.job_id, prepared.generation);
    wait_for_history_removal(&mut app, resumed.job_id, resumed.generation);
    assert!(!source.exists());
    assert!(
        crate::archive::ArchiveStore::scan_read_only(&PathBuf::from(&resumed.destination))
            .unwrap()
            .iter()
            .all(|entry| entry.job_id != resumed.job_id)
    );
    assert!(
        crate::source_provenance::all_admissions(&settings_root)
            .unwrap()
            .1
            .is_empty()
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn unified_capture_resume_fails_closed_when_the_admitted_wav_changes() {
    let SegmentedCaptureFixture {
        root,
        settings_root,
        prepared,
        runtime,
        ..
    } = stop_segmented_capture_fixture();
    let admissions = crate::source_provenance::all_admissions(&settings_root)
        .unwrap()
        .1;
    let source = PathBuf::from(&admissions[0].source_path);
    drop(runtime);
    std::fs::write(&source, vec![0_u8; 128]).unwrap();
    drop(attempt_unified_capture_resume(
        &settings_root,
        &prepared,
        false,
    ));
    std::fs::remove_dir_all(root).unwrap();
}

fn create_ordinary_bounded_checkpoint(
    root: &Path,
) -> (ImportRequest, ImportRuntime, PathBuf, PathBuf) {
    let archive_root = root.join("archive");
    let settings_root = root.join("settings/reprocessing-snapshots");
    std::fs::create_dir_all(&archive_root).unwrap();
    std::fs::create_dir_all(&settings_root).unwrap();
    crate::source_provenance::initialize(&settings_root).unwrap();

    let source = root.join("ordinary.wav");
    let checkpoint_samples = whisper_core::parakeet_windows::WINDOW_MIN_SAMPLES;
    let total_samples = checkpoint_samples + 32_000;
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(&source).unwrap();
    writer.append(&vec![0_i16; total_samples as usize]).unwrap();
    writer.finish().unwrap();

    let mut request = super::unified_import_request(&archive_root, &source, 0x71_074);
    let (model_path, model_sha256) = super::registered_parakeet_model();
    request.model_path = model_path.to_string_lossy().into_owned();
    request.model_sha256 = model_sha256;
    let mut runtime = resume_runtime(&settings_root);
    let mut events = VecDeque::new();
    runtime.prepare(request, None, &mut events).unwrap();
    let prepared = events
        .iter()
        .find_map(|event| match event {
            ImportEvent::Prepared(request) => Some(request.clone()),
            _ => None,
        })
        .expect("real bounded import preparation emits its durable request");
    let prefix = whisper_core::ports::WorkerSegment {
        job_id: prepared.job_id,
        generation: prepared.generation,
        instance_id: 1,
        segment_id: whisper_core::SegmentId(1),
        range: whisper_core::SourceRange::new(
            checkpoint_samples - 6_400,
            checkpoint_samples - 3_200,
            16_000,
        )
        .unwrap(),
        text: "ordinary confirmed prefix".into(),
    };
    runtime
        .persist_segment(prefix.clone(), &mut events)
        .unwrap();
    let document_directory = Path::new(&prepared.destination)
        .join("transcriptions")
        .join(format!("{:032x}", prepared.job_id.0))
        .join(prepared.generation.get().to_string())
        .join("parakeet-unified/document");
    let mut document = crate::parakeet_document::ParakeetDocumentStore::create(
        &document_directory,
        prepared.job_id,
        prepared.generation,
    )
    .unwrap();
    document.append_final(prefix).unwrap();
    document
        .record_coverage(whisper_core::ports::ParakeetWindowCoverage {
            sequence: 1,
            range: whisper_core::SourceRange::new(0, checkpoint_samples, 16_000).unwrap(),
            last_segment_sequence: 1,
        })
        .unwrap();
    drop(document);
    enqueue_interrupted_capture(&prepared);
    (prepared, runtime, source, settings_root)
}

fn resume_ordinary_bounded_checkpoint(
    prepared: &ImportRequest,
    settings_root: &Path,
) -> (ImportApplication<RuntimeImportPort>, ImportRequest) {
    let resumed = next_capture_generation(prepared);
    let mut app = scanned_interrupted_application(prepared, settings_root);
    app.dispatch(AppCommand::ResumeInterrupted {
        request: prepared.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    (app, resumed)
}

fn scanned_interrupted_application(
    prepared: &ImportRequest,
    settings_root: &Path,
) -> ImportApplication<RuntimeImportPort> {
    let mut app = ImportApplication::new(RuntimeImportPort {
        runtime: resume_runtime(settings_root),
        events: VecDeque::new(),
        capture_progress: None,
        document_revision: None,
        unified_stop_submissions: None,
        controlled_capture_blocks: None,
    });
    app.dispatch(AppCommand::ScanQueue {
        destination: prepared.destination.clone(),
    })
    .unwrap();
    wait_for_queue_entry(
        &mut app,
        prepared.job_id,
        prepared.generation,
        crate::queue_store::QueueStatus::Interrupted,
    );
    app
}

fn wait_for_resume_refusal(app: &mut ImportApplication<RuntimeImportPort>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if resume_refusal_visible(&app.dispatch(AppCommand::Refresh).unwrap()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!(
        "failed resume refusal did not become visible: {:?}",
        app.view()
    );
}

#[test]
fn ordinary_bounded_checkpoint_resumes_through_application_and_cascades_both_generations() {
    let root = std::env::temp_dir().join(format!(
        "ordinary-bounded-resume-cascade-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (prepared, runtime, source, settings_root) = create_ordinary_bounded_checkpoint(&root);
    drop(runtime);
    checkpoint_tests::seed_verified_ordinary_resume_checkpoint(&prepared, 0);
    let (mut app, resumed) = resume_ordinary_bounded_checkpoint(&prepared, &settings_root);
    wait_for_published_capture_history(
        &mut app,
        resumed.job_id,
        resumed.generation,
        resumed.destination.clone(),
    );
    wait_for_published_queue_ack(
        &mut app,
        resumed.job_id,
        resumed.generation,
        &resumed.destination,
    );
    let published = app
        .view()
        .history
        .into_iter()
        .find(|row| row.job_id == resumed.job_id && row.generation == resumed.generation)
        .expect("ordinary resumed import is visible in history");
    let original_sha256 = published.source_sha256;
    let foreign_document = Path::new(&resumed.destination)
        .join("transcriptions")
        .join(format!("{:032x}", resumed.job_id.0))
        .join(resumed.generation.get().to_string())
        .join("parakeet-unified/document/user-note.keep");
    std::fs::write(&foreign_document, b"keep unrelated document").unwrap();
    let preview = prepare_app_cascade(
        &mut app,
        cascade_request(&resumed, original_sha256, &source),
    );
    assert_eq!(preview.treatment_count, 2);
    app.dispatch(AppCommand::ConfirmCascadeRemoval {
        operation: preview.operation,
    })
    .unwrap();
    wait_for_cascade_complete(&mut app, preview.operation);
    wait_for_history_removal(&mut app, resumed.job_id, prepared.generation);
    wait_for_history_removal(&mut app, resumed.job_id, resumed.generation);
    assert!(!source.exists());
    assert!(foreign_document.is_file());
    assert!(
        ArchiveStore::scan_read_only(&PathBuf::from(&resumed.destination))
            .unwrap()
            .iter()
            .all(|entry| entry.job_id != resumed.job_id)
    );
    assert!(
        crate::source_provenance::all_admissions(&settings_root)
            .unwrap()
            .1
            .is_empty()
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn foreign_next_generation_path_keeps_previous_checkpoint_and_publication_reservation() {
    let SegmentedCaptureFixture {
        root,
        settings_root,
        prepared,
        runtime,
        ..
    } = stop_segmented_capture_fixture();
    drop(runtime);
    enqueue_interrupted_capture(&prepared);
    let resumed = next_capture_generation(&prepared);
    let resumed_directory = Path::new(&prepared.destination)
        .join("transcriptions")
        .join(format!("{:032x}", prepared.job_id.0))
        .join(resumed.generation.get().to_string());
    std::fs::create_dir_all(&resumed_directory).unwrap();
    let foreign_file = resumed_directory.join("keep-foreign.bin");
    std::fs::write(&foreign_file, b"foreign generation content").unwrap();

    let reservation_directory =
        Path::new(&prepared.destination).join(".whisper-publications/reservations");
    let reservation_name = |generation: Generation| {
        reservation_directory.join(format!(
            "{:032x}-{}.json",
            prepared.job_id.0,
            generation.get()
        ))
    };
    let previous_reservation = reservation_name(prepared.generation);
    let previous_reservation_before = std::fs::read(&previous_reservation).unwrap();
    let resumed_reservation = reservation_name(resumed.generation);
    let mut app = scanned_interrupted_application(&prepared, &settings_root);
    app.dispatch(AppCommand::ResumeInterrupted {
        request: prepared.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    wait_for_resume_refusal(&mut app);

    let queue = crate::queue_store::QueueStore::inspect_read_only(&prepared.destination).unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].request.generation, prepared.generation);
    assert_eq!(
        queue[0].status,
        crate::queue_store::QueueStatus::Interrupted
    );
    assert!(queue[0].intent.is_none());
    assert!(foreign_file.is_file());
    assert_eq!(
        std::fs::read(previous_reservation).unwrap(),
        previous_reservation_before
    );
    assert!(!resumed_reservation.exists());
    let admissions = crate::source_provenance::all_admissions(&settings_root)
        .unwrap()
        .1;
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].generation, prepared.generation);
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
fn corrupt_checkpoint_after_resume_admission(
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    settings_root: PathBuf,
    checkpoint: PathBuf,
    resumed_generation: Generation,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let (ready_mutex, changed) = &*gate;
        let ready_guard = ready_mutex.lock().expect("resume gate lock");
        let (ready, timeout) = changed
            .wait_timeout_while(ready_guard, std::time::Duration::from_secs(10), |ready| {
                !*ready
            })
            .expect("resume gate wait");
        assert!(
            !timeout.timed_out() && *ready,
            "resume did not register N+1"
        );
        let admissions = crate::source_provenance::all_admissions(&settings_root)
            .unwrap()
            .1;
        assert!(
            admissions
                .iter()
                .any(|admission| admission.generation == resumed_generation)
        );
        drop(ready);
        std::fs::write(checkpoint, b"{broken checkpoint}\n").unwrap();
        *ready_mutex.lock().expect("resume gate release lock") = false;
        changed.notify_all();
    })
}

#[cfg(windows)]
fn assert_resume_failed_without_archive_effects(
    app: &mut ImportApplication<RuntimeImportPort>,
    previous: &ImportRequest,
    resumed: &ImportRequest,
    settings_root: &Path,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if resume_refusal_visible(&view) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "late resume failure did not become visible: {view:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let queue = crate::queue_store::QueueStore::inspect_read_only(&previous.destination).unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].request.generation, previous.generation);
    assert_eq!(
        queue[0].status,
        crate::queue_store::QueueStatus::Interrupted
    );
    assert!(queue[0].intent.is_none());
    let admissions = crate::source_provenance::all_admissions(settings_root)
        .unwrap()
        .1;
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].generation, previous.generation);
    let resumed_dir = Path::new(&previous.destination)
        .join("transcriptions")
        .join(format!("{:032x}", previous.job_id.0))
        .join(resumed.generation.get().to_string());
    assert!(!resumed_dir.exists());
}

#[test]
fn failed_resume_before_archive_effect_restores_queue_and_removes_new_admission() {
    let SegmentedCaptureFixture {
        root,
        settings_root,
        prepared,
        runtime,
        ..
    } = stop_segmented_capture_fixture();
    drop(runtime);
    enqueue_interrupted_capture(&prepared);
    let resumed = next_capture_generation(&prepared);
    let transfer_gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let runtime = resume_runtime(&settings_root)
        .with_resume_binding_transfer_gate(Arc::clone(&transfer_gate));
    let mut app = ImportApplication::new(RuntimeImportPort {
        runtime,
        events: VecDeque::new(),
        capture_progress: None,
        document_revision: None,
        unified_stop_submissions: None,
        controlled_capture_blocks: None,
    });
    app.dispatch(AppCommand::ScanQueue {
        destination: prepared.destination.clone(),
    })
    .unwrap();
    wait_for_queue_entry(
        &mut app,
        prepared.job_id,
        prepared.generation,
        crate::queue_store::QueueStatus::Interrupted,
    );

    let checkpoint = Path::new(&prepared.destination)
        .join("transcriptions")
        .join(format!("{:032x}", prepared.job_id.0))
        .join(prepared.generation.get().to_string())
        .join("segments.jsonl");
    let watcher = corrupt_checkpoint_after_resume_admission(
        Arc::clone(&transfer_gate),
        settings_root.clone(),
        checkpoint,
        resumed.generation,
    );
    app.dispatch(AppCommand::ResumeInterrupted {
        request: prepared.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    watcher
        .join()
        .expect("checkpoint corruption watcher succeeds");

    assert_resume_failed_without_archive_effects(&mut app, &prepared, &resumed, &settings_root);
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

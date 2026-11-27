use super::*;

#[cfg(windows)]
struct SegmentedCaptureFixture {
    root: PathBuf,
    settings_root: PathBuf,
    request: LiveRequest,
    prepared: ImportRequest,
    runtime: ImportRuntime,
}

#[cfg(windows)]
fn stop_segmented_capture_fixture() -> SegmentedCaptureFixture {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "unified-cascade-admission-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&root).unwrap();
    let archive_root = root.join("archive");
    let settings_root = root.join("settings/reprocessing-snapshots");
    std::fs::create_dir_all(&archive_root).unwrap();
    std::fs::create_dir_all(&settings_root).unwrap();
    crate::source_provenance::initialize(&settings_root).unwrap();

    let mut request = unified_live_request(&archive_root, 9_499);
    let (model_path, model_sha256) = super::registered_parakeet_model();
    request.model_path = model_path.to_string_lossy().into_owned();
    request.model_sha256 = model_sha256;
    let mut capture = CaptureStream::empty_test_capture(16_000, 1, "test:cascade-admission");
    capture.enqueue_test_block(vec![0.125; 4 * 16_000]);
    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    )
    .with_controlled_transcriber(Box::new(TailAwareUnifiedWorker));
    runtime.snapshot_registry_root = Some(settings_root.clone());
    runtime
        .start_unified_capture(&request, capture, Some(32_000), None)
        .unwrap();
    let mut events = VecDeque::new();
    runtime
        .stop_controlled_unified_capture(request.job_id, request.generation, &mut events)
        .unwrap();
    let prepared = events
        .into_iter()
        .find_map(|event| match event {
            ImportEvent::Prepared(request) => Some(request),
            _ => None,
        })
        .expect("stopped capture emits its finalized source request");
    SegmentedCaptureFixture {
        root,
        settings_root,
        request,
        prepared,
        runtime,
    }
}

fn assert_capture_admission(
    root: &Path,
    settings_root: &Path,
    request: &LiveRequest,
    prepared: &ImportRequest,
) -> PathBuf {
    let (destinations, admissions) =
        crate::source_provenance::all_admissions(settings_root).unwrap();
    assert_eq!(
        destinations,
        vec![
            root.join("archive")
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        ]
    );
    assert_eq!(admissions.len(), 1);
    let admission = &admissions[0];
    let capture_source = PathBuf::from(&admission.source_path);
    assert!(capture_source.is_file());
    assert_eq!(admission.job_id, request.job_id);
    assert_eq!(admission.generation, request.generation);
    assert_eq!(
        admission.source_sha256,
        prepared
            .source_sha256
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let file_sha256 = crate::archive::sha256_file(&capture_source)
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(
        admission.source_file_sha256.as_deref(),
        Some(file_sha256.as_str())
    );
    assert_ne!(admission.source_sha256, file_sha256);
    let capture_manifest = capture_source
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("captured-source-parts.json");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(capture_manifest).unwrap()).unwrap();
    assert!(manifest["parts"].as_array().unwrap().len() > 1);

    capture_source
}

#[cfg(windows)]
fn attempt_unified_capture_resume(
    settings_root: &Path,
    previous: &ImportRequest,
    expected_success: bool,
) -> Option<(ImportApplication<RuntimeImportPort>, ImportRequest)> {
    enqueue_interrupted_capture(previous);
    let resumed = next_capture_generation(previous);
    let runtime = resume_runtime(settings_root);
    let mut app = ImportApplication::new(RuntimeImportPort {
        runtime,
        events: VecDeque::new(),
        capture_progress: None,
        document_revision: None,
        unified_stop_submissions: None,
        controlled_capture_blocks: None,
    });
    app.dispatch(AppCommand::ScanQueue {
        destination: previous.destination.clone(),
    })
    .unwrap();
    wait_for_queue_entry(
        &mut app,
        previous.job_id,
        previous.generation,
        crate::queue_store::QueueStatus::Interrupted,
    );
    app.dispatch(AppCommand::ResumeInterrupted {
        request: previous.clone(),
    })
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let view = loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        let queue_ready = view.queue.iter().any(|entry| {
            entry.request.job_id == resumed.job_id
                && entry.request.generation == resumed.generation
                && entry.status == crate::queue_store::QueueStatus::Running
        });
        let refusal_visible = resume_refusal_visible(&view);
        if (expected_success && queue_ready) || (!expected_success && refusal_visible) {
            break view;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "resume did not reach its expected visible result: {view:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let admissions = crate::source_provenance::all_admissions(settings_root)
        .unwrap()
        .1;
    let queue = crate::queue_store::QueueStore::inspect_read_only(&previous.destination).unwrap();
    if expected_success {
        assert!(view.queue.iter().any(|entry| {
            entry.request.job_id == resumed.job_id
                && entry.request.generation == resumed.generation
                && entry.status == crate::queue_store::QueueStatus::Running
        }));
        assert_eq!(admissions.len(), 2);
        assert!(admissions.iter().any(|admission| {
            admission.job_id == resumed.job_id && admission.generation == resumed.generation
        }));
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].request.generation, resumed.generation);
        assert_eq!(queue[0].status, crate::queue_store::QueueStatus::Running);
        Some((app, resumed))
    } else {
        assert!(resume_refusal_visible(&view));
        assert!(view.unified_parakeet_sessions.iter().any(|session| {
            session.message.as_deref().is_some_and(|message| {
                message.contains("AudioSource: captured part 1 has an invalid length")
            })
        }));
        assert_eq!(
            admissions.len(),
            1,
            "failed resume adds no generation admission"
        );
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].request.generation, previous.generation);
        assert_eq!(
            queue[0].status,
            crate::queue_store::QueueStatus::Interrupted
        );
        assert!(view.queue.iter().any(|entry| {
            entry.request.job_id == previous.job_id
                && entry.request.generation == previous.generation
                && entry.status == crate::queue_store::QueueStatus::Interrupted
                && entry.intent.is_none()
        }));
        None
    }
}

#[cfg(windows)]
fn resume_refusal_visible(view: &whisper_core::AppView) -> bool {
    let is_refusal = |message: &str| {
        [
            "SourceProvenance",
            "SourceSnapshot",
            "StorageCorrupt",
            "AudioSource",
            "SourceChanged",
        ]
        .iter()
        .any(|marker| message.contains(marker))
    };
    view.message.as_deref().is_some_and(is_refusal)
        || view
            .unified_parakeet_sessions
            .iter()
            .filter_map(|session| session.message.as_deref())
            .any(is_refusal)
}

#[cfg(windows)]
fn cascade_request(
    request: &ImportRequest,
    source_sha256: String,
    source: &Path,
) -> whisper_core::ports::CascadeRemovalRequest {
    whisper_core::ports::CascadeRemovalRequest {
        target: whisper_core::ports::TreatmentIdentity {
            destination: request.destination.clone(),
            job_id: request.job_id,
            generation: request.generation,
        },
        expected_source_sha256: source_sha256,
        source_path: Some(source.to_string_lossy().into_owned()),
    }
}

#[cfg(windows)]
fn wait_for_queue_entry(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
    expected: crate::queue_store::QueueStatus,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view.queue.iter().any(|entry| {
            entry.request.job_id == job_id
                && entry.request.generation == generation
                && entry.status == expected
        }) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("requested queue entry did not become visible before resume");
}

#[cfg(windows)]
fn enqueue_interrupted_capture(previous: &ImportRequest) {
    let mut queue = crate::queue_store::QueueStore::open(&previous.destination).unwrap();
    queue
        .enqueue_with_intent(
            previous.clone(),
            Some(whisper_core::ports::ImportQueueIntent::Transcribe),
        )
        .unwrap();
    queue
        .set_status(
            previous.job_id,
            previous.generation,
            crate::queue_store::QueueStatus::Interrupted,
        )
        .unwrap();
}

#[cfg(windows)]
fn next_capture_generation(previous: &ImportRequest) -> ImportRequest {
    ImportRequest {
        generation: previous.generation.next().unwrap(),
        ..previous.clone()
    }
}

#[cfg(windows)]
fn resume_runtime(settings_root: &Path) -> ImportRuntime {
    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    )
    .with_controlled_transcriber(Box::new(TailAwareUnifiedWorker));
    runtime.snapshot_registry_root = Some(settings_root.to_path_buf());
    runtime.require_snapshot_registry = true;
    runtime
}

#[cfg(windows)]
struct PublishedCaptureApp {
    root: PathBuf,
    settings_root: PathBuf,
    request: LiveRequest,
    app: ImportApplication<RuntimeImportPort>,
}

#[cfg(windows)]
#[test]
fn published_unified_capture_cascade_removes_all_parts_and_preserves_foreign_files() {
    let PublishedCaptureApp {
        root,
        settings_root,
        request,
        mut app,
    } = publish_segmented_capture_through_application();
    let view = app.view();
    let history = view
        .history
        .iter()
        .find(|row| row.job_id == request.job_id && row.generation == request.generation)
        .expect("publication is projected into application history in the same session");
    let source = PathBuf::from(history.source_path.as_deref().unwrap());
    let generation_dir = Path::new(&request.destination)
        .join("transcriptions")
        .join(format!("{:032x}", request.job_id.0))
        .join(request.generation.get().to_string());
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(generation_dir.join("captured-source-parts.json")).unwrap(),
    )
    .unwrap();
    let index = PathBuf::from(manifest["index_path"].as_str().unwrap());
    let parts = manifest["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| PathBuf::from(part["path"].as_str().unwrap()))
        .collect::<Vec<_>>();
    let foreign = source.parent().unwrap().join("foreign.keep");
    std::fs::write(&foreign, b"preserve unrelated capture artifact").unwrap();

    let target = whisper_core::ports::CascadeRemovalRequest {
        target: whisper_core::ports::TreatmentIdentity {
            destination: request.destination.clone(),
            job_id: history.job_id,
            generation: history.generation,
        },
        expected_source_sha256: history.source_sha256.clone(),
        source_path: Some(source.to_string_lossy().into_owned()),
    };
    let preview = prepare_app_cascade(&mut app, target.clone());
    assert_eq!(
        preview.stage,
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
    );
    app.dispatch(AppCommand::CancelCascadeRemoval {
        operation: preview.operation,
    })
    .unwrap();
    assert!(
        source.is_file(),
        "cancelling preview preserves the source WAV"
    );
    let confirmed_preview = prepare_app_cascade(&mut app, target);
    app.dispatch(AppCommand::ConfirmCascadeRemoval {
        operation: confirmed_preview.operation,
    })
    .unwrap();
    wait_for_cascade_complete(&mut app, confirmed_preview.operation);
    wait_for_history_removal(&mut app, request.job_id, request.generation);

    assert!(!source.exists());
    assert!(!index.exists());
    assert!(parts.iter().all(|path| !path.exists()));
    assert_eq!(
        std::fs::read(&foreign).unwrap(),
        b"preserve unrelated capture artifact"
    );
    assert!(
        app.view()
            .history
            .iter()
            .all(|row| { row.job_id != request.job_id || row.generation != request.generation })
    );
    assert_eq!(
        crate::source_provenance::all_admissions(&settings_root)
            .unwrap()
            .1
            .len(),
        0
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
fn publish_segmented_capture_through_application() -> PublishedCaptureApp {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("published-capture-cascade-{nonce}"));
    std::fs::create_dir_all(&root).unwrap();
    let archive = root.join("archive");
    let settings_root = root.join("settings/reprocessing-snapshots");
    std::fs::create_dir_all(&archive).unwrap();
    std::fs::create_dir_all(&settings_root).unwrap();
    crate::source_provenance::initialize(&settings_root).unwrap();
    let mut request = unified_live_request(&archive, 9_510);
    let (model_path, model_sha256) = registered_parakeet_model();
    request.model_path = model_path.to_string_lossy().into_owned();
    request.model_sha256 = model_sha256;
    request.microphone = whisper_core::MicrophoneChoice::Device("test:cascade-live".into());
    request.config.compute = whisper_core::ComputeChoice::Cpu;
    let capture = CaptureStream::empty_test_capture(16_000, 1, "test:cascade-live");
    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    )
    .with_controlled_transcriber(Box::new(TailAwareUnifiedWorker))
    .with_controlled_capture(capture, Some(32_000));
    runtime.snapshot_registry_root = Some(settings_root.clone());
    runtime.require_snapshot_registry = true;
    let blocks = Arc::new(Mutex::new(VecDeque::new()));
    let mut app = ImportApplication::new(RuntimeImportPort {
        runtime,
        events: VecDeque::new(),
        capture_progress: None,
        document_revision: None,
        unified_stop_submissions: None,
        controlled_capture_blocks: Some(Arc::clone(&blocks)),
    });
    app.dispatch(AppCommand::StartUnifiedLiveConfigured {
        request: request.clone(),
    })
    .unwrap();
    blocks
        .lock()
        .unwrap()
        .push_back((request.job_id, request.generation, vec![0.125; 4 * 16_000]));
    wait_for_capture_samples(&mut app, request.job_id, request.generation);
    app.dispatch(AppCommand::StopUnifiedLive {
        job_id: request.job_id,
        generation: request.generation,
    })
    .unwrap();
    resume_cascade::wait_for_published_capture_history(
        &mut app,
        request.job_id,
        request.generation,
        request.destination.clone(),
    );
    PublishedCaptureApp {
        root,
        settings_root,
        request,
        app,
    }
}

#[cfg(windows)]
fn prepare_app_cascade(
    app: &mut ImportApplication<RuntimeImportPort>,
    request: whisper_core::ports::CascadeRemovalRequest,
) -> whisper_core::ports::CascadeRemovalView {
    app.dispatch(AppCommand::PrepareCascadeRemoval {
        request: Box::new(request),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    app.view()
        .cascade_removal
        .clone()
        .expect("cascade preparation is visible to the application")
}

#[cfg(windows)]
fn wait_for_capture_samples(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view.unified_parakeet_sessions.iter().any(|session| {
            session.job_id == job_id
                && session.generation == generation
                && session.captured_samples > 0
        }) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("synthetic unified capture did not advance");
}

#[cfg(windows)]
#[cfg(windows)]
fn wait_for_cascade_complete(
    app: &mut ImportApplication<RuntimeImportPort>,
    operation: whisper_core::ports::OperationIdentity,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view.cascade_removal.as_ref().is_some_and(|removal| {
            removal.operation == operation
                && removal.stage == whisper_core::ports::CascadeRemovalStage::Complete
        }) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("cascade removal did not complete in the application");
}

#[cfg(windows)]
fn wait_for_history_removal(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view
            .history
            .iter()
            .all(|row| row.job_id != job_id || row.generation != generation)
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("removed archive row remained visible in the application history");
}

#[cfg(windows)]
#[path = "unified_cascade_admission/resume_cascade.rs"]
mod resume_cascade;

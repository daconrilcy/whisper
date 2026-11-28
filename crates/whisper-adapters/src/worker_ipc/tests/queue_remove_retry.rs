#[test]
fn cancelled_queue_removal_retries_binding_release_without_touching_audio_or_publication() {
    use std::{collections::VecDeque, fs, sync::Arc};

    let destination = test_artifact_root("queue-remove-release-retry");
    fs::create_dir_all(&destination).unwrap();
    let source = destination.join("source.wav");
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(&source).unwrap();
    writer.append(&vec![321_i16; 1_600]).unwrap();
    writer.finish().unwrap();
    let source_before = fs::read(&source).unwrap();
    let prior_publication = destination.join("older-publication.txt");
    fs::write(&prior_publication, b"previously published transcript").unwrap();
    let registry_root = destination.join("settings");
    crate::source_provenance::initialize(&registry_root).unwrap();
    let mut request = unified_import_request(&destination, &source, 0xd7e1);
    request.destination = destination.to_string_lossy().into_owned();
    let identity = (request.job_id, request.generation);
    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: destination.join("unused-cpu"),
            gpu: destination.join("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    );
    runtime.snapshot_registry_root = Some(registry_root.clone());
    runtime.ensure_source_binding(&mut request).unwrap();
    let snapshot = runtime.source_bindings[&(identity.0, identity.1.get())]
        .snapshot_path()
        .to_path_buf();
    crate::queue_store::QueueStore::open(&destination)
        .unwrap()
        .enqueue(request.clone())
        .unwrap();
    let registry_file = registry_root.join("reprocessing-snapshots.json");
    let registry_contents = fs::read(&registry_file).unwrap();
    let destination_text = destination.to_string_lossy().into_owned();
    let mut events = VecDeque::new();

    runtime.active = Some(ImportRequestState {
        job_id: identity.0,
        generation: identity.1,
        instance_id: 1,
        backend: BackendKind::Cpu,
        attempt_number: 1,
        import_request: Some(request.clone()),
        recovery: LiveRecoveryState::None,
        startup_ready: false,
        gpu_candidate: None,
        gpu_attested: false,
    });
    assert!(
        runtime
            .remove_queued(
                identity.0,
                identity.1,
                destination_text.clone(),
                &mut events,
            )
            .is_err()
    );
    assert_queue_status(&destination, crate::queue_store::QueueStatus::Imported);
    assert!(snapshot.is_file());
    runtime.active = None;

    fs::remove_file(&registry_file).unwrap();
    fs::create_dir(&registry_file).unwrap();
    assert!(
        runtime
            .remove_queued(
                identity.0,
                identity.1,
                destination_text.clone(),
                &mut events,
            )
            .is_err()
    );
    let cancelled = crate::queue_store::QueueStore::open(&destination)
        .unwrap()
        .entries()
        .remove(0);
    assert_eq!(cancelled.request.job_id, identity.0);
    assert_eq!(cancelled.request.generation, identity.1);
    assert_eq!(cancelled.request.destination, destination_text);
    assert_eq!(cancelled.status, crate::queue_store::QueueStatus::Cancelled);
    assert!(snapshot.is_file());
    assert_audio_and_publication_unchanged(&source, &source_before, &prior_publication);

    fs::remove_dir(&registry_file).unwrap();
    fs::write(&registry_file, registry_contents).unwrap();
    runtime
        .remove_queued(identity.0, identity.1, destination_text, &mut events)
        .unwrap();

    assert_queue_status(&destination, crate::queue_store::QueueStatus::Cancelled);
    assert!(!snapshot.exists());
    assert!(source.is_file());
    assert_audio_and_publication_unchanged(&source, &source_before, &prior_publication);
    drop(runtime);
    fs::remove_dir_all(destination).unwrap();
}

fn assert_queue_status(destination: &std::path::Path, expected: crate::queue_store::QueueStatus) {
    assert_eq!(
        crate::queue_store::QueueStore::open(destination)
            .unwrap()
            .entries()[0]
            .status,
        expected
    );
}

fn assert_audio_and_publication_unchanged(
    source: &std::path::Path,
    original_audio: &[u8],
    prior_publication: &std::path::Path,
) {
    assert_eq!(std::fs::read(source).unwrap(), original_audio);
    assert_eq!(
        std::fs::read(prior_publication).unwrap(),
        b"previously published transcript"
    );
}

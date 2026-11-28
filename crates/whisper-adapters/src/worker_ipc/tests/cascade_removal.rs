#[cfg(windows)]
struct CascadeFixture {
    root: PathBuf,
    original: PathBuf,
    copy: PathBuf,
    registry: PathBuf,
    destinations: [PathBuf; 3],
    first: ImportRequest,
    second: ImportRequest,
    independent: ImportRequest,
    original_sha: String,
    export_basenames: [String; 2],
    foreign_export: PathBuf,
}

#[cfg(windows)]
fn setup_cascade_fixture() -> CascadeFixture {
    let root = std::env::temp_dir().join(format!(
        "whisper-cascade-e2e-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let original = root.join("external.wav");
    let copy = root.join("managed-copy.wav");
    let registry = root.join("profile/settings/reprocessing-snapshots");
    let destinations = [
        root.join("destination-a"),
        root.join("destination-b"),
        root.join("copy-destination"),
    ];
    std::fs::create_dir_all(&registry).unwrap();
    for destination in &destinations {
        std::fs::create_dir_all(destination).unwrap();
    }
    write_capture_wav(&original);
    std::fs::copy(&original, &copy).unwrap();
    let original_sha = cascade_sha256_hex(&original);
    assert_eq!(original_sha, cascade_sha256_hex(&copy));
    let original_id = crate::windows_file_identity::inspect(&original, false).unwrap();
    let copy_id = crate::windows_file_identity::inspect(&copy, false).unwrap();
    assert_ne!(
        (original_id.volume_serial, original_id.file_id),
        (copy_id.volume_serial, copy_id.file_id)
    );
    crate::source_provenance::initialize_current_profile_with_destinations(
        &registry,
        &destinations,
    )
    .unwrap();
    crate::source_provenance::initialize_current_profile_with_destinations(
        &registry,
        &destinations,
    )
    .unwrap();
    assert!(crate::source_provenance::profile_coverage_complete(&registry).unwrap());
    let (model_path, model_sha256) = registered_parakeet_model();
    let first = create_cascade_treatment(
        &registry,
        &original,
        &destinations[0],
        JobId(0xCA71),
        &model_path,
        model_sha256,
    );
    let second = create_cascade_treatment(
        &registry,
        &original,
        &destinations[1],
        JobId(0xCA72),
        &model_path,
        model_sha256,
    );
    let independent = create_cascade_treatment(
        &registry,
        &copy,
        &destinations[2],
        JobId(0xCA73),
        &model_path,
        model_sha256,
    );
    assert_eq!(first.source_sha256, second.source_sha256);
    assert_eq!(second.source_sha256, independent.source_sha256);
    drop(crate::source_binding::SourceBinding::acquire(&first, &registry).unwrap());
    drop(crate::source_binding::SourceBinding::acquire(&second, &registry).unwrap());
    let export_basenames = [
        ArchiveStore::scan(&destinations[0]).unwrap(),
        ArchiveStore::scan(&destinations[1]).unwrap(),
    ]
    .map(|entries| {
        entries
            .into_iter()
            .find(|entry| entry.complete)
            .unwrap()
            .export_basename
            .unwrap()
    });
    let foreign_export = destinations[0].join("exports/foreign.keep");
    std::fs::create_dir_all(foreign_export.parent().unwrap()).unwrap();
    std::fs::write(&foreign_export, b"unrelated export").unwrap();
    CascadeFixture {
        root,
        original,
        copy,
        registry,
        destinations,
        first,
        second,
        independent,
        original_sha,
        export_basenames,
        foreign_export,
    }
}

#[cfg(windows)]
fn cascade_request(request: &ImportRequest) -> whisper_core::ports::CascadeRemovalRequest {
    whisper_core::ports::CascadeRemovalRequest {
        target: whisper_core::ports::TreatmentIdentity {
            destination: request.destination.clone(),
            job_id: request.job_id,
            generation: request.generation,
        },
        expected_source_sha256: request
            .source_sha256
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        source_path: Some(request.source_path.clone()),
    }
}

#[cfg(windows)]
fn assert_live_cascade_is_exclusive(
    fixture: &CascadeFixture,
    operation: whisper_core::ports::OperationIdentity,
) {
    let mut runtime = new_cascade_runtime_with_registry(fixture.registry.clone());
    assert!(
        runtime.poll().is_none(),
        "second runtime must not recover a live preview"
    );
    let mut events = VecDeque::new();
    runtime
        .prepare_cascade_removal(cascade_request(&fixture.first), &mut events)
        .unwrap();
    assert!(matches!(
        events.pop_front(),
        Some(ImportEvent::CascadeRemovalPreparationFailed { reason, .. })
            if reason.starts_with("Busy:")
    ));
    assert!(
        runtime
            .confirm_cascade_removal(operation, &mut VecDeque::new())
            .is_err_and(|error| error.2.starts_with("Busy:"))
    );
    let mut racing = fixture.first.clone();
    racing.job_id = JobId(0xCA74);
    racing.destination = fixture.destinations[1].to_string_lossy().into_owned();
    assert!(
        runtime
            .ensure_source_binding(&mut racing)
            .is_err_and(|error| error.starts_with("Busy:"))
    );
    assert!(
        !fixture.destinations[1]
            .join(".whisper-source-snapshots")
            .join(format!("{:032x}-1.snapshot", racing.job_id.0))
            .exists()
    );
}

#[cfg(windows)]
fn assert_cascade_artifacts_removed(fixture: &CascadeFixture) {
    assert!(!fixture.original.exists());
    assert!(fixture.copy.is_file());
    assert_eq!(cascade_sha256_hex(&fixture.copy), fixture.original_sha);
    assert!(fixture.foreign_export.is_file());
    for (index, destination) in fixture.destinations[..2].iter().enumerate() {
        let job_id = if index == 0 {
            fixture.first.job_id
        } else {
            fixture.second.job_id
        };
        let job_dir = destination
            .join("transcriptions")
            .join(format!("{:032x}", job_id.0));
        assert!(!job_dir.exists(), "empty targeted job directory is removed");
        for extension in ["txt", "srt"] {
            assert!(
                !destination
                    .join(format!(
                        "exports/{}.{}",
                        fixture.export_basenames[index], extension
                    ))
                    .exists()
            );
        }
    }
    assert!(
        crate::source_binding::SourceBinding::inspect_recovery_candidates(&fixture.registry, &[])
            .unwrap()
            .is_empty(),
        "cascade retires source snapshot records for each admission"
    );
}

#[cfg(windows)]
fn assert_cascade_after_restart(fixture: &CascadeFixture) {
    let mut runtime = new_cascade_runtime_with_registry(fixture.registry.clone());
    assert!(
        runtime.poll().is_none(),
        "completed removal has no recovery event"
    );
    assert!(
        ArchiveStore::scan(&fixture.destinations[0])
            .unwrap()
            .is_empty()
    );
    assert!(
        ArchiveStore::scan(&fixture.destinations[1])
            .unwrap()
            .is_empty()
    );
    assert!(
        ArchiveStore::scan(&fixture.destinations[2])
            .unwrap()
            .iter()
            .any(|row| row.complete)
    );
    for destination in &fixture.destinations {
        assert!(
            crate::queue_store::QueueStore::inspect_read_only(destination)
                .unwrap()
                .is_empty()
        );
    }
    assert!(fixture.copy.is_file());
    drop(runtime);
}

#[cfg(windows)]
#[test]
fn cascade_cancel_then_confirm_removes_two_destinations_but_keeps_identical_copy_after_restart() {
    let fixture = setup_cascade_fixture();
    execute_cascade_for_fixture(&fixture);
    assert_cascade_artifacts_removed(&fixture);
    assert_cascade_after_restart(&fixture);
    std::fs::remove_dir_all(fixture.root).unwrap();
}

#[cfg(windows)]
#[test]
fn replaced_original_after_preview_blocks_before_any_treatment_is_removed() {
    let fixture = setup_cascade_fixture();
    let before = [
        ArchiveStore::scan(&fixture.destinations[0]).unwrap(),
        ArchiveStore::scan(&fixture.destinations[1]).unwrap(),
    ];
    let mut runtime = new_cascade_runtime_with_registry(fixture.registry.clone());
    let preview = prepare_cascade(&mut runtime, &fixture.first);
    assert_eq!(
        preview.stage,
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
    );
    std::fs::remove_file(&fixture.original).unwrap();
    std::fs::write(&fixture.original, b"replacement at the same path").unwrap();
    let replacement_id = crate::windows_file_identity::inspect(&fixture.original, false).unwrap();

    let mut events = VecDeque::new();
    runtime
        .confirm_cascade_removal(preview.operation, &mut events)
        .unwrap();
    assert!(
        events.iter().any(|event| matches!(
            event,
            ImportEvent::CascadeRemovalUpdated(view)
                if view.stage == whisper_core::ports::CascadeRemovalStage::Blocked
                    && view.reason.as_deref().is_some_and(|reason| {
                        reason.contains("remplacé")
                            || reason.contains("portée")
                            || reason.contains("identité")
                    })
        )),
        "replacement must be reported as a blocked cascade: {events:?}"
    );
    assert_eq!(
        std::fs::read(&fixture.original).unwrap(),
        b"replacement at the same path"
    );
    assert_eq!((replacement_id.volume_serial, replacement_id.file_id), {
        let actual = crate::windows_file_identity::inspect(&fixture.original, false).unwrap();
        (actual.volume_serial, actual.file_id)
    });
    assert_eq!(
        ArchiveStore::scan(&fixture.destinations[0]).unwrap(),
        before[0]
    );
    assert_eq!(
        ArchiveStore::scan(&fixture.destinations[1]).unwrap(),
        before[1]
    );
    drop(runtime);
    std::fs::remove_dir_all(fixture.root).unwrap();
}

#[cfg(windows)]
#[test]
fn absent_original_at_confirmation_is_reported_and_only_attested_treatments_are_removed() {
    let fixture = setup_cascade_fixture();
    let mut runtime = new_cascade_runtime_with_registry(fixture.registry.clone());
    let preview = prepare_cascade(&mut runtime, &fixture.first);
    assert!(preview.original_will_be_removed);
    std::fs::remove_file(&fixture.original).unwrap();

    runtime
        .confirm_cascade_removal(preview.operation, &mut VecDeque::new())
        .unwrap();

    assert!(!fixture.original.exists());
    assert!(fixture.copy.is_file());
    assert!(
        ArchiveStore::scan(&fixture.destinations[0])
            .unwrap()
            .is_empty()
    );
    assert!(
        ArchiveStore::scan(&fixture.destinations[1])
            .unwrap()
            .is_empty()
    );
    drop(runtime);
    std::fs::remove_dir_all(fixture.root).unwrap();
}

#[cfg(windows)]
#[test]
fn cascade_keeps_unselected_generation_directory_contents() {
    let fixture = setup_cascade_fixture();
    let job_directory = fixture.destinations[0]
        .join("transcriptions")
        .join(format!("{:032x}", fixture.first.job_id.0));
    let foreign = job_directory.join("999").join("unrelated.bin");
    std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();
    std::fs::write(&foreign, b"keep this unrelated generation").unwrap();

    execute_cascade_for_fixture(&fixture);

    assert!(!fixture.original.exists());
    assert!(fixture.copy.is_file());
    assert!(foreign.is_file());
    assert!(!job_directory.join("1").exists());
    assert!(
        !fixture.destinations[1]
            .join("transcriptions")
            .join(format!("{:032x}", fixture.second.job_id.0))
            .exists()
    );
    assert_cascade_after_restart(&fixture);
    std::fs::remove_dir_all(fixture.root).unwrap();
}

#[cfg(windows)]
fn execute_cascade_for_fixture(fixture: &CascadeFixture) {
    let initial_history = fixture.destinations[..2]
        .iter()
        .map(|destination| ArchiveStore::scan_read_only(destination).unwrap())
        .collect::<Vec<_>>();
    for destination in &fixture.destinations[..2] {
        assert_eq!(
            ArchiveStore::scan_read_only(destination)
                .unwrap()
                .iter()
                .filter(|item| item.complete)
                .count(),
            1,
            "each destination starts with one visible published row"
        );
    }
    let mut runtime = new_cascade_runtime_with_registry(fixture.registry.clone());
    let mut queue = crate::queue_store::QueueStore::open(&fixture.destinations[0]).unwrap();
    queue.enqueue(fixture.first.clone()).unwrap();
    queue
        .set_status(
            fixture.first.job_id,
            fixture.first.generation,
            whisper_core::ports::ImportQueueStatus::Published,
        )
        .unwrap();
    let preview = prepare_cascade(&mut runtime, &fixture.first);
    assert_eq!(preview.treatment_count, 2);
    assert_eq!(preview.destinations.len(), 2);
    assert_live_cascade_is_exclusive(fixture, preview.operation);
    runtime
        .cancel_cascade_removal(preview.operation, &mut VecDeque::new())
        .unwrap();
    assert!(fixture.original.is_file());
    assert!(
        ArchiveStore::scan(&fixture.destinations[0])
            .unwrap()
            .iter()
            .any(|row| row.complete)
    );
    assert!(
        ArchiveStore::scan(&fixture.destinations[1])
            .unwrap()
            .iter()
            .any(|row| row.complete)
    );
    let confirmed = prepare_cascade(&mut runtime, &fixture.first);
    let mut events = VecDeque::new();
    runtime
        .confirm_cascade_removal(confirmed.operation, &mut events)
        .unwrap();
    assert_incremental_archive_projection(
        &events,
        &fixture.destinations[..2],
        &initial_history,
        [&fixture.first, &fixture.second],
    );
    drop(runtime);
    for (destination, target) in fixture.destinations[..2]
        .iter()
        .zip([&fixture.first, &fixture.second])
    {
        assert!(ArchiveStore::scan_read_only(destination)
            .unwrap()
            .iter()
            .all(|entry| entry.job_id != target.job_id || entry.generation != target.generation));
    }
}

#[cfg(windows)]
fn assert_incremental_archive_projection(
    events: &VecDeque<ImportEvent>,
    destinations: &[PathBuf],
    initial: &[Vec<crate::archive::ArchiveEntry>],
    targets: [&ImportRequest; 2],
) {
    let removals = events
        .iter()
        .filter_map(|event| match event {
            ImportEvent::HistoryTreatmentRemoved {
                destination,
                job_id,
                generation,
            } if destinations.iter().any(|expected| {
                expected
                    .canonicalize()
                    .is_ok_and(|path| path.to_string_lossy() == destination.as_str())
            }) =>
            {
                Some((destination, *job_id, *generation))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(removals.len(), destinations.len());
    assert_ne!(removals[0].0, removals[1].0);
    for (index, (destination, job_id, generation)) in removals.iter().enumerate() {
        let target = targets[index];
        let expected_destination = destinations[index]
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(destination.as_str(), expected_destination.as_str());
        assert!(initial[index].iter().any(|row| {
            row.job_id == target.job_id
                && row.generation == target.generation
                && row.complete
                && row.source_sha256
                    == target
                        .source_sha256
                        .unwrap()
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect::<String>()
        }));
        assert_eq!(*job_id, target.job_id);
        assert_eq!(*generation, target.generation);
    }
}
#[cfg(windows)]
fn new_cascade_runtime_with_registry(registry: PathBuf) -> ImportRuntime {
    ImportRuntime::new_with_workers_and_parakeet_registry(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
        None,
        WorkerRuntimeConfig {
            snapshot_registry_root: Some(registry),
            require_snapshot_registry: true,
            ..WorkerRuntimeConfig::default()
        },
    )
}

#[cfg(windows)]
fn write_capture_wav(path: &Path) {
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(path).unwrap();
    writer.append(&vec![2_000_i16; 16_000]).unwrap();
    writer.finish().unwrap();
}

#[cfg(windows)]
fn create_cascade_treatment(
    registry: &Path,
    source: &Path,
    destination: &Path,
    job_id: JobId,
    model_path: &Path,
    model_sha256: [u8; 32],
) -> ImportRequest {
    let mut request = test_request(job_id, Generation::first());
    request.source_path = source.to_string_lossy().into_owned();
    request.destination = destination.to_string_lossy().into_owned();
    request.model_path = model_path.to_string_lossy().into_owned();
    request.model_sha256 = model_sha256;
    request.strategy = whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1;
    ArchiveStore::identify_source(&mut request).unwrap();
    publish_cascade_fixture(&request);
    register_cascade_admission(registry, &request);
    request
}

#[cfg(windows)]
fn registered_parakeet_model() -> (PathBuf, [u8; 32]) {
    let path = PathBuf::from(
        std::env::var_os("N1_TEST_PERSONAL_PARAKEET_MODEL")
            .expect("registered Parakeet model is supplied read-only by guard-level1"),
    );
    let record =
        whisper_core::model_registry::model(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3);
    assert_eq!(
        crate::parakeet_import::sha256_file(&path).unwrap(),
        record.artifact.sha256
    );
    let hash = (0..32)
        .map(|index| {
            u8::from_str_radix(&record.artifact.sha256[index * 2..index * 2 + 2], 16).unwrap()
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    (path, hash)
}

#[cfg(windows)]
fn register_cascade_admission(registry: &Path, request: &ImportRequest) {
    let identity =
        crate::windows_file_identity::inspect(Path::new(&request.source_path), false).unwrap();
    let file_identity = format!(
        "{:016x}:{}",
        identity.volume_serial,
        identity
            .file_id
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let source_sha256: String = request
        .source_sha256
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    crate::source_provenance::register_admission(
        registry,
        crate::source_provenance::SourceAdmission {
            file_identity: Some(file_identity),
            source_file_sha256: Some(source_sha256.clone()),
            created_unix_ms: None,
            creation_after_activation_candidate: false,
            source_path: request.source_path.clone(),
            source_sha256,
            destination: request.destination.clone(),
            job_id: request.job_id,
            generation: request.generation,
        },
    )
    .unwrap();
}

#[cfg(windows)]
fn publish_cascade_fixture(request: &ImportRequest) {
    let mut archive = ArchiveStore::new(&request.destination);
    archive.prepare(request.clone()).unwrap();
    archive
        .persist_segment(&whisper_core::ports::WorkerSegment {
            job_id: request.job_id,
            generation: request.generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: whisper_core::SourceRange::new(0, 16_000, 16_000).unwrap(),
            text: "cascade integration fixture".into(),
        })
        .unwrap();
    archive
        .publish(request.job_id, request.generation, 1)
        .unwrap();
}

#[cfg(windows)]
fn prepare_cascade(
    runtime: &mut ImportRuntime,
    request: &ImportRequest,
) -> whisper_core::ports::CascadeRemovalView {
    let mut events = VecDeque::new();
    runtime
        .prepare_cascade_removal(
            whisper_core::ports::CascadeRemovalRequest {
                target: whisper_core::ports::TreatmentIdentity {
                    destination: request.destination.clone(),
                    job_id: request.job_id,
                    generation: request.generation,
                },
                expected_source_sha256: request
                    .source_sha256
                    .unwrap()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                source_path: Some(request.source_path.clone()),
            },
            &mut events,
        )
        .unwrap();
    match events.pop_back().unwrap() {
        ImportEvent::CascadeRemovalUpdated(view) => view,
        event => panic!("unexpected cascade preview event: {event:?}"),
    }
}

#[cfg(windows)]
fn cascade_sha256_hex(path: &Path) -> String {
    crate::archive::sha256_file(path)
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

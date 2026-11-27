use super::*;

#[test]
fn invalid_source_document_checkpoint_refuses_resume_before_admission_transfer() {
    let root = std::env::temp_dir().join(format!(
        "resume-invalid-source-document-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (previous, runtime, source, settings_root) = create_ordinary_bounded_checkpoint(&root);
    drop(runtime);
    let document = Path::new(&previous.destination)
        .join("transcriptions")
        .join(format!("{:032x}", previous.job_id.0))
        .join(previous.generation.get().to_string())
        .join("parakeet-unified/document/coverage.jsonl");
    std::fs::write(&document, b"{broken checkpoint}\n").unwrap();
    let damaged_document = std::fs::read(&document).unwrap();
    let reservations_before = reservation_snapshot(&previous.destination);

    let mut app = scanned_interrupted_application(&previous, &settings_root);
    app.dispatch(AppCommand::ResumeInterrupted {
        request: previous.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    wait_for_resume_refusal(&mut app);

    assert_interrupted_source_is_unchanged(&previous, &settings_root);
    assert!(source.is_file());
    assert_eq!(std::fs::read(&document).unwrap(), damaged_document);
    assert_eq!(
        reservation_snapshot(&previous.destination),
        reservations_before
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn divergent_existing_resume_prefix_is_preserved_and_never_adopted() {
    let root = std::env::temp_dir().join(format!(
        "resume-divergent-prefix-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (previous, runtime, source, settings_root) = create_ordinary_bounded_checkpoint(&root);
    drop(runtime);
    let resumed = next_capture_generation(&previous);
    seed_verified_ordinary_resume_checkpoint(&previous, 1);
    let journal = generation_path(&previous, resumed.generation).join("segments.jsonl");
    let original = std::fs::read_to_string(&journal).unwrap();
    assert!(original.contains("ordinary confirmed prefix"));
    std::fs::write(
        &journal,
        original.replace("ordinary confirmed prefix", "foreign valid-looking segment"),
    )
    .unwrap();
    let foreign_journal = std::fs::read(&journal).unwrap();
    let reservations_before = reservation_snapshot(&previous.destination);

    let mut app = scanned_interrupted_application(&previous, &settings_root);
    app.dispatch(AppCommand::ResumeInterrupted {
        request: previous.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    wait_for_resume_refusal(&mut app);

    assert_interrupted_source_is_unchanged(&previous, &settings_root);
    assert!(source.is_file());
    assert_eq!(std::fs::read(&journal).unwrap(), foreign_journal);
    assert_eq!(
        reservation_snapshot(&previous.destination),
        reservations_before
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn surplus_existing_resume_segment_is_preserved_and_never_adopted() {
    let root = std::env::temp_dir().join(format!(
        "resume-surplus-segment-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (previous, runtime, source, settings_root) = create_ordinary_bounded_checkpoint(&root);
    drop(runtime);
    let resumed = next_capture_generation(&previous);
    seed_verified_ordinary_resume_checkpoint(&previous, 1);
    let journal = generation_path(&previous, resumed.generation).join("segments.jsonl");
    let surplus = crate::archive::SegmentRecord {
        sequence: 2,
        range: whisper_core::SourceRange::new(
            whisper_core::parakeet_windows::WINDOW_MIN_SAMPLES + 1_000,
            whisper_core::parakeet_windows::WINDOW_MIN_SAMPLES + 2_000,
            16_000,
        )
        .unwrap(),
        text: "unconfirmed surplus segment".into(),
    };
    let mut bytes = std::fs::read(&journal).unwrap();
    serde_json::to_writer(&mut bytes, &surplus).unwrap();
    bytes.push(b'\n');
    std::fs::write(&journal, bytes).unwrap();
    let foreign_journal = std::fs::read(&journal).unwrap();
    let reservations_before = reservation_snapshot(&previous.destination);

    let mut app = scanned_interrupted_application(&previous, &settings_root);
    app.dispatch(AppCommand::ResumeInterrupted {
        request: previous.clone(),
    })
    .unwrap();
    app.dispatch(AppCommand::Refresh).unwrap();
    wait_for_resume_refusal(&mut app);

    assert_interrupted_source_is_unchanged(&previous, &settings_root);
    assert!(source.is_file());
    assert_eq!(std::fs::read(&journal).unwrap(), foreign_journal);
    assert_eq!(
        reservation_snapshot(&previous.destination),
        reservations_before
    );
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resumed_silent_coverage_without_n_plus_one_document_is_not_adopted() {
    let root = std::env::temp_dir().join(format!(
        "resume-silent-coverage-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let (previous, runtime, _source, settings_root) = create_ordinary_bounded_checkpoint(&root);
    drop(runtime);
    let previous_directory = generation_path(&previous, previous.generation);
    std::fs::write(previous_directory.join("segments.jsonl"), b"").unwrap();
    let document = previous_directory.join("parakeet-unified/document");
    std::fs::remove_dir_all(&document).unwrap();
    let mut silent_document = crate::parakeet_document::ParakeetDocumentStore::create(
        &document,
        previous.job_id,
        previous.generation,
    )
    .unwrap();
    silent_document
        .record_coverage(whisper_core::ports::ParakeetWindowCoverage {
            sequence: 1,
            range: whisper_core::SourceRange::new(
                0,
                whisper_core::parakeet_windows::WINDOW_MIN_SAMPLES,
                16_000,
            )
            .unwrap(),
            last_segment_sequence: 0,
        })
        .unwrap();
    drop(silent_document);
    let resumed = next_capture_generation(&previous);
    seed_verified_ordinary_resume_checkpoint(&previous, 0);
    let queue_before =
        crate::queue_store::QueueStore::inspect_read_only(&previous.destination).unwrap();
    let admissions_before = crate::source_provenance::all_admissions(&settings_root).unwrap();
    let reservations_before = reservation_snapshot(&previous.destination);

    let result = ArchiveStore::verify_resume_generation(&previous, &resumed);

    assert!(
        result
            .unwrap_err()
            .contains("resumed document prefix is absent")
    );
    let queue_after =
        crate::queue_store::QueueStore::inspect_read_only(&previous.destination).unwrap();
    assert_eq!(queue_after, queue_before);
    assert_eq!(
        crate::source_provenance::all_admissions(&settings_root).unwrap(),
        admissions_before
    );
    assert_eq!(
        reservation_snapshot(&previous.destination),
        reservations_before
    );
    std::fs::remove_dir_all(root).unwrap();
}

fn assert_interrupted_source_is_unchanged(previous: &ImportRequest, settings_root: &Path) {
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
}

fn reservation_snapshot(
    destination: &str,
) -> std::collections::BTreeMap<std::ffi::OsString, Vec<u8>> {
    let root = Path::new(destination).join(".whisper-publications/reservations");
    let Ok(entries) = std::fs::read_dir(root) else {
        return std::collections::BTreeMap::new();
    };
    entries
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name(), std::fs::read(entry.path()).unwrap())
        })
        .collect()
}

pub(super) fn seed_verified_ordinary_resume_checkpoint(
    previous: &ImportRequest,
    retained_segments: usize,
) {
    let resumed = next_capture_generation(previous);
    let mut archive = ArchiveStore::new(&previous.destination);
    archive
        .resume_from_with_qualification(previous, resumed.clone(), Some(&previous.model_path), None)
        .unwrap();
    drop(archive);
    let journal = generation_path(&resumed, resumed.generation).join("segments.jsonl");
    match std::fs::read_to_string(&journal) {
        Ok(records) => {
            let prefix = records.lines().take(retained_segments).collect::<Vec<_>>();
            assert_eq!(prefix.len(), retained_segments);
            let truncated = if prefix.is_empty() {
                String::new()
            } else {
                format!("{}\n", prefix.join("\n"))
            };
            std::fs::write(&journal, truncated).unwrap();
        }
        Err(error) if retained_segments == 0 && error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("could not read seeded resume journal: {error}"),
    }
    let checkpoint = ArchiveStore::scan_read_only(Path::new(&previous.destination))
        .unwrap()
        .into_iter()
        .find(|entry| entry.job_id == resumed.job_id && entry.generation == resumed.generation)
        .expect("the interrupted resume wrote a verifiable N+1 checkpoint");
    assert!(!checkpoint.complete);
    assert_eq!(
        checkpoint.source_path.as_deref(),
        Some(previous.source_path.as_str())
    );
}

fn generation_path(request: &ImportRequest, generation: Generation) -> PathBuf {
    Path::new(&request.destination)
        .join("transcriptions")
        .join(format!("{:032x}", request.job_id.0))
        .join(generation.get().to_string())
}

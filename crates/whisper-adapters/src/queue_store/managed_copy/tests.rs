use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

fn fixture(stage: ManagedCopyStage) -> (PathBuf, PathBuf, PathBuf, PathBuf, ManagedCopyRecord) {
    let root = loop {
        let sequence = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let candidate = std::env::temp_dir().join(format!(
            "whisper-managed-copy-{}-{sequence}-{nonce}",
            std::process::id(),
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create unique managed-copy test root: {error}"),
        }
    };
    let root = fs::canonicalize(root).unwrap();
    let source = root.join("original.wav");
    let bytes = b"managed audio must be independent";
    fs::write(&source, bytes).unwrap();
    let source_sha = hex_sha256(&crate::archive::sha256_file(&source).unwrap());
    let source_identity = crate::archive::persisted_file_identity(&source).unwrap();
    let job_id = JobId(0x991);
    let generation = Generation::first();
    let target = managed_audio_path(&root, JobId(0x992), generation, "wav").unwrap();
    let staged = managed_audio_staging_path(&root, JobId(0x992), generation, "wav").unwrap();
    let staged_identity = if stage == ManagedCopyStage::Prepared {
        None
    } else {
        fs::copy(&source, &staged).unwrap();
        Some(crate::archive::persisted_file_identity(&staged).unwrap())
    };
    #[cfg(windows)]
    let staged_windows_file_identity = staged_identity.as_ref().map(|_| {
        let identity = crate::windows_file_identity::inspect(&staged, false).unwrap();
        format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        )
    });
    #[cfg(not(windows))]
    let staged_windows_file_identity = None;
    if matches!(stage, ManagedCopyStage::Copied | ManagedCopyStage::Queued) {
        fs::hard_link(&staged, &target).unwrap();
    }
    let request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(0x992),
        generation,
        source_path: target.to_string_lossy().into_owned(),
        source_sha256: Some(crate::archive::sha256_file(&source).unwrap()),
        source_samples: Some(16_000),
        model_path: String::new(),
        model_sha256: [0; 32],
        destination: root.to_string_lossy().into_owned(),
        config: whisper_core::JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: whisper_core::ComputeChoice::Auto,
        },
    };
    let record = ManagedCopyRecord {
        version: MANAGED_COPY_VERSION,
        source_job_id: job_id,
        source_generation: generation,
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: source_sha,
        source_file_identity: source_identity,
        staged_path: staged.to_string_lossy().into_owned(),
        staged_file_identity: staged_identity,
        staged_windows_file_identity,
        managed_path: target.to_string_lossy().into_owned(),
        request,
        stage,
        failure: None,
    };
    let journal = root
        .join(".whisper-publications")
        .join("managed-audio-operations")
        .join(format!("{:032x}-1.json", record.request.job_id.0));
    fs::create_dir_all(journal.parent().unwrap()).unwrap();
    create_record_without_replace(&journal, &record).unwrap();
    (root, source, staged, target, record)
}

#[cfg(windows)]
#[test]
fn managed_copy_removed_before_queue_compaction_is_not_replayed_after_restart() {
    let (root, _source, staged, target, record) = fixture(ManagedCopyStage::Copied);
    let mut queue = QueueStore::open(&root).unwrap();
    queue.enqueue(record.request.clone()).unwrap();
    queue
        .remove(record.request.job_id, record.request.generation)
        .unwrap();

    purge_for_cascade(&root, record.request.job_id, record.request.generation).unwrap();

    assert!(!staged.exists());
    assert!(!target.exists());
    assert!(!root.join("transcriptions/whisper-audio").exists());
    assert!(
        !root
            .join(".whisper-publications/managed-audio-operations")
            .exists()
    );
    let journal = root
        .join(".whisper-publications/managed-audio-operations")
        .join(format!(
            "{:032x}-{}.json",
            record.request.job_id.0,
            record.request.generation.get()
        ));
    assert!(!journal.exists());
    let reopened = QueueStore::open_and_reconcile_managed_copies(&root).unwrap();
    assert!(reopened.entries().is_empty());
    assert!(!target.exists());
    QueueStore::compact_after_cascade_removal(
        &root,
        record.request.job_id,
        record.request.generation,
    )
    .unwrap();
    let reopened = QueueStore::open_and_reconcile_managed_copies(&root).unwrap();
    assert!(reopened.entries().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn managed_copy_purge_preflights_locked_targets_then_can_be_retried() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let (root, _source, staged, target, record) = fixture(ManagedCopyStage::Copied);
    let mut queue = QueueStore::open(&root).unwrap();
    queue.enqueue(record.request.clone()).unwrap();
    queue
        .remove(record.request.job_id, record.request.generation)
        .unwrap();
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&staged)
        .unwrap();

    let error =
        purge_for_cascade(&root, record.request.job_id, record.request.generation).unwrap_err();

    assert!(error.contains("ouvrir l'objet exact"));
    assert!(staged.exists());
    assert!(target.exists());
    drop(locked);
    purge_for_cascade(&root, record.request.job_id, record.request.generation).unwrap();
    assert!(!staged.exists());
    assert!(!target.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovery_accepts_only_the_recorded_staged_hard_link_and_copy_stays_independent() {
    let (root, source, staged, target, mut record) = fixture(ManagedCopyStage::Staged);
    let bytes = fs::read(&source).unwrap();
    fs::hard_link(&staged, &target).unwrap();
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();

    reconcile_record(&root, &journal, &mut record, &mut queue, None).unwrap();

    assert_eq!(record.stage, ManagedCopyStage::Queued);
    assert!(same_file::is_same_file(&staged, &target).unwrap());
    assert!(!same_file::is_same_file(&source, &target).unwrap());
    fs::write(&source, b"source later changed").unwrap();
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert!(queue.entries()[0].request.is_model_unbound());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn managed_duplicate_is_provenanced_before_queue_commit() {
    let (root, _source, staged, target, mut record) = fixture(ManagedCopyStage::Staged);
    fs::hard_link(&staged, &target).unwrap();
    let registry = root.join("profile/settings/reprocessing-snapshots");
    fs::create_dir_all(&registry).unwrap();
    crate::source_provenance::initialize(&registry).unwrap();
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();

    reconcile_record(&root, &journal, &mut record, &mut queue, Some(&registry)).unwrap();

    let admissions = crate::source_provenance::all_admissions(&registry)
        .unwrap()
        .1;
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].job_id, record.request.job_id);
    assert_eq!(
        admissions[0].source_path,
        target.canonicalize().unwrap().to_string_lossy()
    );
    assert!(admissions[0].file_identity.is_some());
    assert_eq!(queue.entries().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovery_rejects_equal_bytes_at_a_foreign_target_path() {
    let (root, source, staged, target, mut record) = fixture(ManagedCopyStage::Staged);
    let bytes = fs::read(&source).unwrap();
    fs::write(&staged, &bytes).unwrap();
    fs::write(&target, &bytes).unwrap();
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();

    let error = reconcile_record(&root, &journal, &mut record, &mut queue, None).unwrap_err();

    assert!(error.contains("sans preuve d’installation"));
    assert!(queue.entries().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recovery_rejects_a_staging_path_replaced_with_the_original_audio() {
    let (root, source, staged, target, mut record) = fixture(ManagedCopyStage::Prepared);
    fs::hard_link(&source, &staged).unwrap();
    record.stage = ManagedCopyStage::Staged;
    record.staged_file_identity = Some(crate::archive::persisted_file_identity(&staged).unwrap());
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    write_record(&journal, &record).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();

    let error = reconcile_record(&root, &journal, &mut record, &mut queue, None).unwrap_err();

    assert!(error.contains("alias de la source"));
    assert!(!target.exists());
    assert!(queue.entries().is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn completed_stage_survives_source_path_replaced_by_a_new_file() {
    let (root, source, staged, target, mut record) = fixture(ManagedCopyStage::Staged);
    let bytes = fs::read(&source).unwrap();
    fs::hard_link(&staged, &target).unwrap();
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();
    reconcile_record(&root, &journal, &mut record, &mut queue, None).unwrap();
    assert_eq!(record.stage, ManagedCopyStage::Queued);

    let moved_source = root.join("original-before-replacement.wav");
    fs::rename(&source, &moved_source).unwrap();
    fs::write(&source, b"replacement has another file identity").unwrap();

    let reopened = QueueStore::open_and_reconcile_managed_copies(&root).unwrap();

    let persisted_record: ManagedCopyRecord =
        serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert_eq!(persisted_record.stage, ManagedCopyStage::Queued);
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert_ne!(
        crate::archive::persisted_file_identity(&source).unwrap(),
        persisted_record.source_file_identity
    );
    assert_eq!(reopened.entries().len(), 1);
    assert_eq!(reopened.entries()[0].request, persisted_record.request);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn replay_does_not_resurrect_a_removed_managed_copy() {
    let (root, source, _staged, target, mut record) = fixture(ManagedCopyStage::Copied);
    fs::remove_file(&source).unwrap();
    let mut queue = QueueStore::open(&root).unwrap();
    queue.enqueue(record.request.clone()).unwrap();
    queue
        .remove(record.request.job_id, record.request.generation)
        .unwrap();
    fs::remove_file(target).unwrap();
    fs::remove_file(record.staged_path.as_str()).unwrap();
    let journal = operation_path(&root, record.request.job_id, record.request.generation).unwrap();
    let mut reopened = QueueStore::open(&root).unwrap();

    reconcile_record(&root, &journal, &mut record, &mut reopened, None).unwrap();

    assert!(reopened.entries().is_empty());
    assert_eq!(record.stage, ManagedCopyStage::Queued);
    fs::remove_dir_all(root).unwrap();
}

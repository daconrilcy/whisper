use super::*;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct CascadeTree(PathBuf);

impl CascadeTree {
    fn new() -> Self {
        let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "cascade-recovery-{}-{sequence}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        crate::source_provenance::initialize(&path).unwrap();
        Self(path)
    }
}

impl Drop for CascadeTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn plan(
    operation: whisper_core::ports::OperationIdentity,
    stage: whisper_core::ports::CascadeRemovalStage,
    confirmed: bool,
) -> CascadePlan {
    let request = whisper_core::ports::CascadeRemovalRequest {
        target: whisper_core::ports::TreatmentIdentity {
            destination: "destination".into(),
            job_id: JobId(11),
            generation: Generation::first(),
        },
        expected_source_sha256: "ab".repeat(32),
        source_path: None,
    };
    CascadePlan {
        version: CASCADE_PLAN_VERSION,
        journal_operation: Some(operation),
        request,
        view: whisper_core::ports::CascadeRemovalView {
            operation,
            stage,
            original_path: None,
            original_will_be_removed: false,
            original_present: false,
            treatment_count: 0,
            destinations: Vec::new(),
            completed_targets: 0,
            remaining_targets: 0,
            can_resume: false,
            reason: None,
        },
        source_file_identity: Some("volume:file".into()),
        original_sha256: None,
        treatments: Vec::new(),
        queued: Vec::new(),
        source_bindings: Vec::new(),
        next_source_binding: 0,
        source_binding_intent: false,
        source_bindings_captured: true,
        next_target: 0,
        next_queue_target: 0,
        queue_remove_intent: false,
        confirmed,
        original_delete_intent: false,
        original_deleted: true,
        resume_confirmation: false,
    }
}

fn operation(job_id: u128) -> whisper_core::ports::OperationIdentity {
    whisper_core::ports::OperationIdentity {
        job_id: JobId(job_id),
        generation: Generation::first(),
    }
}

#[test]
fn startup_abandons_unconfirmed_plan_and_releases_reservation() {
    let tree = CascadeTree::new();
    let pending = plan(
        operation(21),
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation,
        false,
    );
    crate::source_provenance::reserve_identity(&tree.0, "volume:file", pending.view.operation)
        .unwrap();
    persist_cascade_plan_at(&tree.0, &pending).unwrap();

    let events = ImportRuntime::recover_cascade_removal(&tree.0).unwrap();

    assert!(events.is_empty());
    assert!(
        crate::source_provenance::reservations(&tree.0)
            .unwrap()
            .is_empty()
    );
    assert!(!cascade_plan_path(&tree.0.join("cascade-removals"), pending.view.operation).exists());
}

#[test]
fn startup_exposes_confirmed_interruption_for_explicit_resume() {
    let tree = CascadeTree::new();
    let mut interrupted = plan(
        operation(22),
        whisper_core::ports::CascadeRemovalStage::InProgress,
        true,
    );
    crate::source_provenance::reserve_identity(&tree.0, "volume:file", interrupted.view.operation)
        .unwrap();
    persist_cascade_plan_at(&tree.0, &interrupted).unwrap();

    let events = ImportRuntime::recover_cascade_removal(&tree.0).unwrap();

    assert_eq!(events.len(), 1);
    let ImportEvent::CascadeRemovalUpdated(view) = &events[0] else {
        panic!("expected cascade recovery event");
    };
    assert_eq!(view.operation, interrupted.view.operation);
    assert_eq!(
        view.stage,
        whisper_core::ports::CascadeRemovalStage::Blocked
    );
    assert!(view.can_resume);
    let stored: CascadePlan = serde_json::from_slice(
        &std::fs::read(cascade_plan_path(
            &tree.0.join("cascade-removals"),
            interrupted.view.operation,
        ))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(stored.view.operation, interrupted.view.operation);
    assert_eq!(
        stored.view.stage,
        whisper_core::ports::CascadeRemovalStage::Blocked
    );
    assert!(stored.view.can_resume);
    assert!(
        stored
            .view
            .reason
            .as_deref()
            .unwrap()
            .contains("fermée pendant le retrait")
    );
}

#[test]
fn restart_during_resume_preview_requires_a_fresh_confirmation() {
    let tree = CascadeTree::new();
    let mut preview = plan(
        operation(23),
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation,
        true,
    );
    preview.resume_confirmation = true;
    preview.view.can_resume = false;
    crate::source_provenance::reserve_identity(&tree.0, "volume:file", preview.view.operation)
        .unwrap();
    persist_cascade_plan_at(&tree.0, &preview).unwrap();

    let events = ImportRuntime::recover_cascade_removal(&tree.0).unwrap();

    assert_eq!(events.len(), 1);
    let ImportEvent::CascadeRemovalUpdated(view) = &events[0] else {
        panic!("expected a new explicit confirmation state");
    };
    assert_eq!(view.operation, preview.view.operation);
    assert_eq!(
        view.stage,
        whisper_core::ports::CascadeRemovalStage::Blocked
    );
    assert!(view.can_resume);
    let stored = recovery::load_cascade_plan(&cascade_plan_path(
        &tree.0.join("cascade-removals"),
        preview.view.operation,
    ))
    .unwrap();
    assert!(!stored.resume_confirmation);
    assert!(stored.confirmed);
}

#[cfg(windows)]
#[test]
fn managed_copy_queue_removal_resumes_after_row_was_removed_before_purge() {
    let fixture = managed_copy_cascade_fixture();
    let (managed, staged, journal) = managed_copy_artifact_paths(&fixture);
    assert!(managed.is_file() && staged.is_file() && journal.is_file());

    let mut runtime = managed_copy_runtime(&fixture.registry);
    let preview = prepare_managed_copy_removal(&mut runtime, &fixture.request);
    assert_eq!(preview.treatment_count, 1);
    assert_eq!(preview.remaining_targets, 2);
    let mut plan = recovery::load_cascade_plan(&cascade_plan_path(
        &fixture.registry.join("cascade-removals"),
        preview.operation,
    ))
    .unwrap();
    assert_eq!(plan.queued.len(), 1);
    plan.confirmed = true;
    plan.view.stage = whisper_core::ports::CascadeRemovalStage::InProgress;
    plan.queue_remove_intent = true;
    persist_cascade_plan_at(&fixture.registry, &plan).unwrap();
    crate::queue_store::QueueStore::open(&fixture.destination)
        .unwrap()
        .remove(fixture.request.job_id, fixture.request.generation)
        .unwrap();
    drop(runtime);

    let mut resumed = managed_copy_runtime(&fixture.registry);
    let ImportEvent::CascadeRemovalUpdated(interrupted) = resumed.poll().unwrap().unwrap() else {
        panic!("startup must expose the interrupted cascade");
    };
    assert_eq!(
        interrupted.stage,
        whisper_core::ports::CascadeRemovalStage::Blocked
    );
    assert!(interrupted.can_resume);
    let mut retry_events = VecDeque::new();
    resumed
        .retry_cascade_removal(interrupted.operation, &mut retry_events)
        .unwrap();
    let Some(ImportEvent::CascadeRemovalUpdated(retry)) = retry_events.pop_front() else {
        panic!("retry must request fresh confirmation");
    };
    assert_eq!(
        retry.stage,
        whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
    );
    assert_ne!(retry.operation, interrupted.operation);
    assert!(
        resumed
            .confirm_cascade_removal(interrupted.operation, &mut VecDeque::new())
            .is_err(),
        "the confirmation token from before the renewed preview must be stale"
    );
    let renewed = resumed
        .load_cascade_plan(retry.operation)
        .expect("the stable journal must resolve the renewed token");
    assert_eq!(renewed.view.operation, retry.operation);
    assert_eq!(renewed.journal_operation(), plan.journal_operation());
    resumed
        .confirm_cascade_removal(retry.operation, &mut VecDeque::new())
        .unwrap();

    assert!(!managed.exists() && !staged.exists() && !journal.exists());
    assert!(
        fixture.original.is_file(),
        "the independent original stays intact"
    );
    assert!(
        crate::queue_store::QueueStore::inspect_read_only(&fixture.destination)
            .unwrap()
            .is_empty()
    );
    assert!(
        ArchiveStore::scan(&fixture.destination)
            .unwrap()
            .iter()
            .any(|entry| entry.job_id == fixture.source_job && entry.complete)
    );
    drop(resumed);
    std::fs::remove_dir_all(fixture.root).unwrap();
}

#[cfg(windows)]
struct ManagedCopyCascadeFixture {
    root: PathBuf,
    registry: PathBuf,
    destination: PathBuf,
    original: PathBuf,
    source_job: JobId,
    request: ImportRequest,
}

#[cfg(windows)]
fn managed_copy_cascade_fixture() -> ManagedCopyCascadeFixture {
    let root = std::env::temp_dir().join(format!(
        "whisper-managed-cascade-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let destination = root.join("destination");
    let registry = root.join("profile/settings/reprocessing-snapshots");
    let original = root.join("original.wav");
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::create_dir_all(&registry).unwrap();
    crate::source_provenance::initialize(&registry).unwrap();
    let mut source = cascade_audio_request(&original, &destination, JobId(0xCB01));
    let mut archive = ArchiveStore::new(&destination);
    archive.prepare(source.clone()).unwrap();
    archive
        .persist_segment(&whisper_core::ports::WorkerSegment {
            job_id: source.job_id,
            generation: source.generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: whisper_core::SourceRange::new(0, 16_000, 16_000).unwrap(),
            text: "source retained".into(),
        })
        .unwrap();
    archive
        .publish(source.job_id, source.generation, 1)
        .unwrap();
    let mut admission_runtime = managed_copy_runtime(&registry);
    admission_runtime
        .ensure_source_binding(&mut source)
        .unwrap();
    admission_runtime
        .record_source_admission(&registry, &source)
        .unwrap();
    drop(admission_runtime);
    let mut duplicate = source.clone();
    duplicate.job_id = JobId(0xCB02);
    let source_hash = source.source_sha256.unwrap();
    let expected = source_hash
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let entries = crate::queue_store::QueueStore::duplicate_history_audio_for_profile(
        &destination,
        source.job_id,
        source.generation,
        &source.source_path,
        &expected,
        duplicate,
        Some(&registry),
    )
    .unwrap();
    let request = entries
        .into_iter()
        .find(|entry| entry.request.job_id == JobId(0xCB02))
        .unwrap()
        .request;
    ManagedCopyCascadeFixture {
        root,
        registry,
        destination,
        original,
        source_job: source.job_id,
        request,
    }
}

#[cfg(windows)]
fn cascade_audio_request(source: &Path, destination: &Path, job_id: JobId) -> ImportRequest {
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(source).unwrap();
    writer.append(&vec![1_000_i16; 16_000]).unwrap();
    writer.finish().unwrap();
    let (model_path, model_sha256) = managed_cascade_model();
    let mut request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1,
        job_id,
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: model_path.to_string_lossy().into_owned(),
        model_sha256,
        destination: destination.to_string_lossy().into_owned(),
        config: whisper_core::JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: whisper_core::ComputeChoice::Auto,
        },
    };
    ArchiveStore::identify_source(&mut request).unwrap();
    request
}

#[cfg(windows)]
fn managed_cascade_model() -> (PathBuf, [u8; 32]) {
    let path = PathBuf::from(
        std::env::var_os("N1_TEST_PERSONAL_PARAKEET_MODEL")
            .expect("approved Parakeet fixture is supplied read-only by guard-level1"),
    );
    let model =
        whisper_core::model_registry::model(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3);
    let actual = crate::parakeet_import::sha256_file(&path).unwrap();
    assert_eq!(actual, model.artifact.sha256);
    let hash = (0..32)
        .map(|index| {
            u8::from_str_radix(&model.artifact.sha256[index * 2..index * 2 + 2], 16).unwrap()
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    (path, hash)
}

#[cfg(windows)]
fn managed_copy_artifact_paths(fixture: &ManagedCopyCascadeFixture) -> (PathBuf, PathBuf, PathBuf) {
    let journal = fixture
        .destination
        .join(".whisper-publications/managed-audio-operations")
        .join(format!("{:032x}-1.json", fixture.request.job_id.0));
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    let managed = PathBuf::from(record["managed_path"].as_str().unwrap());
    let staged = PathBuf::from(record["staged_path"].as_str().unwrap());
    (managed, staged, journal)
}

#[cfg(windows)]
fn managed_copy_runtime(registry: &Path) -> ImportRuntime {
    ImportRuntime::new_with_workers_and_parakeet_registry(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        std::sync::Arc::new(crate::worker_ipc::PublicationGate::default()),
        None,
        crate::worker_ipc::runtime::WorkerRuntimeConfig {
            snapshot_registry_root: Some(registry.to_path_buf()),
            require_snapshot_registry: true,
            ..Default::default()
        },
    )
}

#[cfg(windows)]
fn prepare_managed_copy_removal(
    runtime: &mut ImportRuntime,
    request: &ImportRequest,
) -> whisper_core::ports::CascadeRemovalView {
    let sha = request.source_sha256.unwrap();
    let mut events = VecDeque::new();
    runtime
        .prepare_cascade_removal(
            whisper_core::ports::CascadeRemovalRequest {
                target: whisper_core::ports::TreatmentIdentity {
                    destination: request.destination.clone(),
                    job_id: request.job_id,
                    generation: request.generation,
                },
                expected_source_sha256: sha.iter().map(|byte| format!("{byte:02x}")).collect(),
                source_path: Some(request.source_path.clone()),
            },
            &mut events,
        )
        .unwrap();
    let Some(ImportEvent::CascadeRemovalUpdated(view)) = events.pop_front() else {
        panic!("managed copy should produce a removal plan");
    };
    view
}

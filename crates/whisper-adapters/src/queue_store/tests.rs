use super::*;
use whisper_core::{JobConfig, ports::ImportRequest};

fn root() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    std::env::temp_dir()
        .join("r10-queue-store-tests")
        .join(format!("{}-{nonce}", std::process::id()))
}

fn request(job_id: u128, destination: &Path) -> ImportRequest {
    ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(job_id),
        generation: Generation::first(),
        source_path: format!("source-{job_id}.wav"),
        source_sha256: Some([job_id as u8; 32]),
        source_samples: Some(16_000),
        model_path: "parakeet.gguf".into(),
        model_sha256: [9; 32],
        destination: destination.to_string_lossy().into_owned(),
        config: JobConfig {
            language: whisper_core::LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Gpu,
        },
    }
}

#[test]
fn pending_compute_change_persists_only_the_choice_and_keeps_fifo() {
    let root = root();
    let mut queue = QueueStore::open(&root).unwrap();
    let first = request(1, &root);
    let second = request(2, &root);
    let first_entry = queue
        .enqueue_with_intent(first.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();
    queue
        .enqueue_with_intent(second.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();

    let changed = queue
        .set_pending_compute(&first, ComputeChoice::Cpu)
        .unwrap();

    let mut expected = first;
    expected.config.compute = ComputeChoice::Cpu;
    assert_eq!(changed.request, expected);
    assert_eq!(changed.sequence, first_entry.sequence);
    assert_eq!(
        queue
            .entries()
            .iter()
            .map(|entry| entry.request.job_id)
            .collect::<Vec<_>>(),
        [JobId(1), JobId(2)]
    );
    let reopened = QueueStore::open(&root).unwrap();
    assert_eq!(reopened.entries()[0].request, expected);
    assert_eq!(reopened.entries()[1].request, second);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cascade_compaction_preserves_unrelated_retirement_tombstones() {
    let root = root();
    let mut queue = QueueStore::open(&root).unwrap();
    for job in [61, 62] {
        let request = request(job, &root);
        queue.enqueue(request).unwrap();
    }
    queue.remove(JobId(61), Generation::first()).unwrap();
    queue.remove(JobId(62), Generation::first()).unwrap();

    QueueStore::compact_after_cascade_removal(&root, JobId(61), Generation::first()).unwrap();

    let reopened = QueueStore::open(&root).unwrap();
    assert!(reopened.entries().is_empty());
    assert!(reopened.identity_is_terminal(JobId(62), Generation::first()));
    assert!(!reopened.identity_is_terminal(JobId(61), Generation::first()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_compute_change_rejects_identity_or_status_changes() {
    let root = root();
    let mut queue = QueueStore::open(&root).unwrap();
    let first = request(3, &root);
    queue
        .enqueue_with_intent(first.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();

    let mut altered = first.clone();
    altered.source_path.push_str("-changed");
    assert!(
        queue
            .set_pending_compute(&altered, ComputeChoice::Cpu)
            .is_err()
    );
    assert_eq!(queue.entries()[0].request, first);

    queue
        .set_status(first.job_id, first.generation, QueueStatus::Interrupted)
        .unwrap();
    assert!(
        queue
            .set_pending_compute(&first, ComputeChoice::Cpu)
            .unwrap_err()
            .contains("before processing")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn pending_compute_change_cannot_skip_the_fifo_head() {
    let root = root();
    let mut queue = QueueStore::open(&root).unwrap();
    let first = request(4, &root);
    let second = request(5, &root);
    queue
        .enqueue_with_intent(first.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();
    queue
        .enqueue_with_intent(second.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();

    assert!(
        queue
            .set_pending_compute(&second, ComputeChoice::Cpu)
            .unwrap_err()
            .contains("FIFO order")
    );
    assert_eq!(queue.entries()[1].request, second);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn intent_order_and_terminal_status_survive_reopen() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let imported = request(6, &destination);
    let scheduled = request(7, &destination);
    let manual = queue.enqueue(imported.clone()).unwrap();
    let waiting = queue
        .enqueue_with_intent(scheduled.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();
    assert_eq!(manual.status, QueueStatus::Imported);
    assert_eq!(manual.intent_order, None);
    assert_eq!(waiting.status, QueueStatus::Waiting);
    assert!(waiting.intent_order.unwrap() > 0);

    queue
        .set_status(
            scheduled.job_id,
            scheduled.generation,
            QueueStatus::Published,
        )
        .unwrap();
    let reopened = QueueStore::open(&destination).unwrap();
    let entries = reopened.entries();
    assert_eq!(entries[0].intent, None);
    assert_eq!(entries[1].status, QueueStatus::Published);
    assert_eq!(entries[1].intent, None);
    assert_eq!(entries[1].intent_order, None);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn only_reconfirmed_interrupted_jobs_participate_in_resume_fifo_after_reopen() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let first = request(71, &destination);
    let second = request(72, &destination);
    queue
        .enqueue_with_intent(first.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();
    queue
        .enqueue_with_intent(second.clone(), Some(ImportQueueIntent::Transcribe))
        .unwrap();
    queue
        .set_status(first.job_id, first.generation, QueueStatus::Interrupted)
        .unwrap();
    queue
        .set_status(second.job_id, second.generation, QueueStatus::Interrupted)
        .unwrap();

    let confirmed_generation = second.generation.next().unwrap();
    queue
        .set_intent(
            second.job_id,
            second.generation,
            Some(ImportQueueIntent::ResumeInterrupted {
                generation: confirmed_generation,
            }),
        )
        .unwrap();
    let reopened = QueueStore::open(&destination).unwrap();
    let mut resumed = second.clone();
    resumed.generation = confirmed_generation;

    assert!(
        reopened
            .validate_resume(first.job_id, first.generation, &{
                let mut request = first.clone();
                request.generation = request.generation.next().unwrap();
                request
            })
            .is_err()
    );
    assert_eq!(
        reopened.validate_resume(second.job_id, second.generation, &resumed),
        Ok(())
    );
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn confirmed_failed_queue_entry_can_be_cancelled_as_a_durable_tombstone() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let request = request(70, &destination);
    queue.enqueue(request.clone()).unwrap();
    queue
        .set_status(request.job_id, request.generation, QueueStatus::Failed)
        .unwrap();

    let cancelled = queue.cancel(request.job_id, request.generation).unwrap();

    assert_eq!(cancelled.status, QueueStatus::Cancelled);
    assert_eq!(cancelled.intent, None);
    assert_eq!(cancelled.intent_order, None);
    let reopened = QueueStore::open(&destination).unwrap();
    assert_eq!(reopened.entries(), [cancelled]);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn refused_resume_restores_only_the_matching_interrupted_queue_entry() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let request = request(73, &destination);
    queue.enqueue(request.clone()).unwrap();
    queue
        .set_status(request.job_id, request.generation, QueueStatus::Interrupted)
        .unwrap();
    let resumed_generation = request.generation.next().unwrap();
    queue
        .set_intent(
            request.job_id,
            request.generation,
            Some(ImportQueueIntent::ResumeInterrupted {
                generation: resumed_generation,
            }),
        )
        .unwrap();

    assert_eq!(
        queue
            .refuse_interrupted_resume(
                request.job_id,
                request.generation,
                resumed_generation.next().unwrap(),
            )
            .unwrap(),
        None,
        "a refusal for another generation must not rewrite the queue"
    );
    let restored = queue
        .refuse_interrupted_resume(request.job_id, request.generation, resumed_generation)
        .unwrap()
        .expect("the exact outstanding resume intent is restored");
    assert_eq!(restored.status, QueueStatus::Interrupted);
    assert_eq!(restored.intent, None);
    let reopened = QueueStore::open(&destination).unwrap();
    let persisted = reopened.entries();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].status, QueueStatus::Interrupted);
    assert_eq!(persisted[0].intent, None);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn durable_failed_resume_moves_the_exact_queue_row_to_the_new_interrupted_generation() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let request = request(74, &destination);
    queue.enqueue(request.clone()).unwrap();
    queue
        .set_status(request.job_id, request.generation, QueueStatus::Interrupted)
        .unwrap();
    let resumed_generation = request.generation.next().unwrap();
    queue
        .set_intent(
            request.job_id,
            request.generation,
            Some(ImportQueueIntent::ResumeInterrupted {
                generation: resumed_generation,
            }),
        )
        .unwrap();
    let mut resumed = request.clone();
    resumed.generation = resumed_generation;

    let recovered = queue
        .recover_interrupted_resume(request.job_id, request.generation, resumed.clone())
        .unwrap()
        .expect("durable N+1 checkpoint remains explicitly resumable");
    assert_eq!(recovered.request, resumed);
    assert_eq!(recovered.status, QueueStatus::Interrupted);
    assert_eq!(recovered.intent, None);
    let reopened = QueueStore::open(&destination).unwrap();
    assert_eq!(reopened.entries(), [recovered]);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn interrupted_queue_entry_can_be_cancelled_durably_without_losing_archive() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let request = request(73, &destination);
    let interrupted = queue.enqueue(request.clone()).unwrap();
    queue
        .set_status(request.job_id, request.generation, QueueStatus::Interrupted)
        .unwrap();

    let cancelled = queue.cancel(request.job_id, request.generation).unwrap();

    assert_eq!(cancelled.status, QueueStatus::Cancelled);
    assert_eq!(cancelled.request, interrupted.request);
    assert_eq!(cancelled.intent, None);
    let reopened = QueueStore::open(&destination).unwrap();
    assert_eq!(reopened.entries(), [cancelled]);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn recovery_inspection_is_read_only_for_missing_and_corrupt_queues() {
    let destination = root();
    assert_eq!(QueueStore::inspect_read_only(&destination).unwrap(), []);
    assert!(!destination.join("transcriptions").exists());

    let queue_path = destination.join("transcriptions/queue.jsonl");
    std::fs::create_dir_all(queue_path.parent().unwrap()).unwrap();
    let corrupt = b"{\"op\":\"upsert\",\"version\":1";
    std::fs::write(&queue_path, corrupt).unwrap();
    let before = std::fs::metadata(&queue_path).unwrap().modified().unwrap();
    assert!(
        QueueStore::inspect_read_only(&destination)
            .unwrap_err()
            .contains("StorageCorrupt: queue inspection")
    );
    assert_eq!(std::fs::read(&queue_path).unwrap(), corrupt);
    assert_eq!(
        std::fs::metadata(&queue_path).unwrap().modified().unwrap(),
        before
    );
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn unified_queue_schema_round_trips_strategy_and_rejects_legacy_schema_mismatch() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let mut request = request(88, &destination);
    request.strategy = whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1;
    queue.enqueue(request.clone()).unwrap();
    let journal = std::fs::read_to_string(destination.join("transcriptions/queue.jsonl")).unwrap();
    let record: serde_json::Value = serde_json::from_str(journal.lines().next().unwrap()).unwrap();
    assert_eq!(record["version"], 2);
    let mut reopened = QueueStore::open(&destination).unwrap();
    assert_eq!(reopened.entries()[0].request.strategy, request.strategy);
    reopened
        .set_status(request.job_id, request.generation, QueueStatus::Interrupted)
        .unwrap();
    let mut substituted = request.clone();
    substituted.generation = request.generation.next().unwrap();
    substituted.strategy = whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1;
    assert!(
        reopened
            .validate_resume(request.job_id, request.generation, &substituted)
            .is_err()
    );

    let mut invalid = record;
    invalid["version"] = serde_json::Value::from(1);
    std::fs::write(
        destination.join("transcriptions/queue.jsonl"),
        format!("{}\n", serde_json::to_string(&invalid).unwrap()),
    )
    .unwrap();
    assert!(
        QueueStore::open(&destination)
            .err()
            .unwrap()
            .contains("unsupported queue record")
    );
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn historical_queue_json_without_strategy_reads_as_legacy_without_rewriting() {
    let destination = root();
    let path = destination.join("transcriptions/queue.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut legacy = serde_json::to_value(QueueRecord::Upsert {
        version: QUEUE_LEGACY_SCHEMA,
        entry: Box::new(QueueEntry {
            sequence: 1,
            request: request(89, &destination),
            status: QueueStatus::Queued,
            intent: None,
            intent_order: None,
        }),
    })
    .unwrap();
    legacy["entry"]["request"]
        .as_object_mut()
        .unwrap()
        .remove("strategy");
    let bytes = format!("{}\n", serde_json::to_string(&legacy).unwrap());
    std::fs::write(&path, &bytes).unwrap();

    let entries = QueueStore::inspect_read_only(&destination).unwrap();
    assert_eq!(
        entries[0].request.strategy,
        whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
    std::fs::remove_dir_all(destination).unwrap();
}

#[test]
fn imported_copy_persists_selected_model_and_intent_atomically() {
    let destination = root();
    let mut queue = QueueStore::open(&destination).unwrap();
    let mut unbound = request(90, &destination);
    unbound.model_path.clear();
    unbound.model_sha256 = [0; 32];
    unbound.config.language = whisper_core::LanguageChoice::Automatic;
    unbound.config.compute = ComputeChoice::Auto;
    let imported = queue.enqueue(unbound.clone()).unwrap();
    assert_eq!(imported.status, QueueStatus::Imported);
    assert!(imported.request.is_model_unbound());

    let mut selected = unbound.clone();
    selected.model_path = "selected-model.gguf".into();
    selected.model_sha256 = [7; 32];
    selected.config.compute = ComputeChoice::Cpu;
    let mut mismatched = selected.clone();
    mismatched.source_path = "another-audio.wav".into();
    assert!(
        queue
            .set_intent_with_request(&mismatched, ImportQueueIntent::Transcribe)
            .is_err()
    );
    assert_eq!(queue.entries()[0].status, QueueStatus::Imported);
    assert!(queue.entries()[0].request.is_model_unbound());

    let bound = queue
        .set_intent_with_request(&selected, ImportQueueIntent::Transcribe)
        .unwrap();
    assert_eq!(bound.request, selected);
    assert_eq!(bound.status, QueueStatus::Waiting);
    assert_eq!(bound.intent, Some(ImportQueueIntent::Transcribe));
    let reopened = QueueStore::open(&destination).unwrap();
    assert_eq!(reopened.entries()[0].request, selected);
    assert_eq!(reopened.entries()[0].status, QueueStatus::Waiting);
    assert_eq!(
        reopened.entries()[0].intent,
        Some(ImportQueueIntent::Transcribe)
    );
    std::fs::remove_dir_all(destination).unwrap();
}

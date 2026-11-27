use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use whisper_adapters::{archive::sha256_file, worker_ipc::AsyncImportIo};
use whisper_core::{
    AppCommand, Application, ComputeChoice, Generation, ImportApplication, ImportRequest,
    JobConfig, JobId, JobState, LanguageChoice, SourceRange, ports::WorkerSegment,
};

#[test]
#[cfg_attr(
    not(feature = "native-tests"),
    ignore = "requires WHISPER_L02_MP3_FIXTURE and WHISPER_L01_MODEL or models/ggml-large-v3-turbo.bin"
)]
// TODO(DEBT-5): extract the synthetic duplicate archive flow from the real MP3/model fixtures.
fn r11_mp3_content_identity_is_independent_of_filename_and_destination() {
    let fixture = PathBuf::from(
        std::env::var_os("WHISPER_L02_MP3_FIXTURE")
            .expect("WHISPER_L02_MP3_FIXTURE is required for the real MP3 identity test"),
    );
    let root = std::env::temp_dir().join(format!(
        "whisper-r11-mp3-identity-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let (first, renamed) = copy_mp3_test_sources(&fixture, &root);
    assert_eq!(sha256_file(&first).unwrap(), sha256_file(&renamed).unwrap());
    let destination_a = root.join("destination-a");
    let destination_b = root.join("destination-b");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let model = std::env::var_os("WHISPER_L01_MODEL")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo.join("models/ggml-large-v3-turbo.bin"));
    if !model.is_file() {
        panic!("WHISPER_L01_MODEL or models/ggml-large-v3-turbo.bin is required");
    }
    let mut published_request = r11_mp3_request(301, &first, &destination_a, &model);
    whisper_adapters::archive::ArchiveStore::identify_source(&mut published_request).unwrap();
    let mut archive = whisper_adapters::archive::ArchiveStore::new(&destination_a);
    let prepared = archive.prepare(published_request).unwrap();
    archive
        .persist_segment(&WorkerSegment {
            job_id: prepared.job_id,
            generation: prepared.generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: SourceRange::new(0, prepared.source_samples.unwrap(), 16_000).unwrap(),
            text: "fixture publication for duplicate identity".into(),
        })
        .unwrap();
    archive
        .publish(prepared.job_id, prepared.generation, 1)
        .unwrap();
    let identity = hex(&sha256_file(&first).unwrap());
    let prior =
        whisper_adapters::archive::ArchiveStore::published_imports(&destination_a, &identity)
            .unwrap();
    assert_eq!(prior.len(), 1, "the MP3 fixture is published first");

    let mut app = ImportApplication::new(AsyncImportIo::start(root.join("unused-worker.exe")));
    app.dispatch(AppCommand::EnqueueImport {
        request: r11_mp3_request(302, &renamed, &destination_a, &model),
    })
    .unwrap();
    let same_destination_prompt = wait_r11_mp3_prompt(&mut app);
    assert_eq!(same_destination_prompt.publications, prior);
    assert!(app.dispatch(AppCommand::Refresh).unwrap().queue.is_empty());
    assert!(
        !whisper_adapters::archive::ArchiveStore::job_identity_exists(
            &destination_a,
            same_destination_prompt.request.job_id,
            same_destination_prompt.request.generation,
        )
    );
    app.dispatch(AppCommand::CancelDuplicateImport).unwrap();
    assert!(app.dispatch(AppCommand::Refresh).unwrap().queue.is_empty());

    app.dispatch(AppCommand::EnqueueImport {
        request: r11_mp3_request(303, &renamed, &destination_b, &model),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        assert!(view.duplicate_import_prompt.is_none());
        if !view.queue.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "other destination admission timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        whisper_adapters::archive::ArchiveStore::published_imports(&destination_a, &identity)
            .unwrap(),
        prior,
        "the first destination publication is independent"
    );
    assert!(
        whisper_adapters::archive::ArchiveStore::published_imports(&destination_b, &identity)
            .unwrap()
            .is_empty()
    );
    drop(app);
    let _ = std::fs::remove_dir_all(root);
}

fn copy_mp3_test_sources(fixture: &std::path::Path, root: &std::path::Path) -> (PathBuf, PathBuf) {
    std::fs::create_dir_all(root).unwrap();
    let first = root.join("original.mp3");
    let renamed = root.join("renamed.mp3");
    std::fs::copy(fixture, &first).unwrap();
    std::fs::copy(fixture, &renamed).unwrap();
    (first, renamed)
}

fn r11_mp3_request(
    serial: u128,
    source: &std::path::Path,
    destination: &std::path::Path,
    model: &std::path::Path,
) -> ImportRequest {
    ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: r11_mp3_job_id(serial),
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: model.to_string_lossy().into_owned(),
        model_sha256: [
            0x1f, 0xc7, 0x0f, 0x77, 0x4d, 0x38, 0xeb, 0x16, 0x99, 0x93, 0xac, 0x39, 0x1e, 0xea,
            0x35, 0x7e, 0xf4, 0x7c, 0x88, 0x75, 0x7e, 0xf7, 0x2e, 0xe5, 0x94, 0x38, 0x79, 0xb7,
            0xe8, 0xe2, 0xbc, 0x69,
        ],
        destination: destination.to_string_lossy().into_owned(),
        config: JobConfig {
            language: LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Cpu,
        },
    }
}

fn r11_mp3_job_id(serial: u128) -> JobId {
    JobId(((std::process::id() as u128) << 64) | serial)
}

fn wait_r11_mp3_prompt(
    app: &mut ImportApplication<AsyncImportIo>,
) -> whisper_core::ports::DuplicateImportPrompt {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(prompt) = app
            .dispatch(AppCommand::Refresh)
            .unwrap()
            .duplicate_import_prompt
        {
            return prompt;
        }
        assert!(Instant::now() < deadline, "MP3 duplicate prompt timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
#[cfg_attr(
    not(feature = "native-tests"),
    ignore = "requires the real WHISPER_L02_MP3_FIXTURE corpus"
)]
fn source_changed_after_queue_admission_is_refused_without_worker_launch() {
    let fixture = PathBuf::from(
        std::env::var_os("WHISPER_L02_MP3_FIXTURE")
            .expect("WHISPER_L02_MP3_FIXTURE is required for the source identity test"),
    );
    assert!(fixture.is_file());
    let root = std::env::temp_dir().join(format!(
        "whisper-l02-changed-mp3-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("queued.mp3");
    std::fs::copy(fixture, &source).unwrap();
    let destination = root.join("out");
    let request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(((std::process::id() as u128) << 64) | 3),
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: root.join("unused-model.bin").to_string_lossy().into_owned(),
        model_sha256: [0; 32],
        destination: destination.to_string_lossy().into_owned(),
        config: JobConfig {
            language: LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Cpu,
        },
    };
    let mut app = ImportApplication::new(AsyncImportIo::start(root.join("no-worker.exe")));
    app.dispatch(AppCommand::EnqueueImport { request }).unwrap();
    let queued = wait_for_mp3_view(
        &mut app,
        |view| !view.queue.is_empty(),
        "queue acknowledgment",
    )
    .queue[0]
        .request
        .clone();
    let mut changed = std::fs::read(&source).unwrap();
    changed.push(0);
    std::fs::write(&source, &changed).unwrap();
    app.dispatch(AppCommand::ProcessQueued {
        request: queued.clone(),
    })
    .unwrap();
    wait_for_mp3_view(
        &mut app,
        |view| {
            view.queue.iter().any(|entry| {
                entry.request.job_id == queued.job_id
                    && entry.request.generation == queued.generation
                    && entry.status == whisper_core::ports::ImportQueueStatus::Waiting
            })
        },
        "durable transcription intent",
    );
    app.dispatch(AppCommand::ProcessQueued {
        request: queued.clone(),
    })
    .unwrap();
    let changed_view = wait_for_mp3_view(
        &mut app,
        |view| {
            view.message
                .as_deref()
                .is_some_and(|message| message.contains("SourceChanged"))
        },
        "source change report",
    );
    assert!(
        changed_view
            .active_job
            .is_some_and(|(_, state)| state == JobState::Recoverable)
    );
    assert_eq!(std::fs::read(&source).unwrap(), changed);
    let history = whisper_adapters::archive::ArchiveStore::scan(&destination).unwrap();
    assert!(history.iter().all(|entry| !entry.complete));
    app.dispatch(AppCommand::RemoveQueued {
        job_id: queued.job_id,
        generation: queued.generation,
    })
    .unwrap();
    wait_for_cancelled_tombstone(&mut app, queued.job_id, queued.generation);
    std::fs::remove_dir_all(root).unwrap();
}

fn wait_for_mp3_view(
    app: &mut ImportApplication<AsyncImportIo>,
    mut ready: impl FnMut(&whisper_core::AppView) -> bool,
    description: &str,
) -> whisper_core::AppView {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if ready(&view) {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}: {:?}",
            view.message
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn failed_preparation_keeps_durable_row_actionable() {
    let root = std::env::temp_dir().join(format!(
        "whisper-l02-prepare-failure-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("source.wav");
    let samples = vec![0_u8; 32_000];
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36_u32 + samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&16_000_u32.to_le_bytes());
    wav.extend_from_slice(&32_000_u32.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(&samples);
    std::fs::write(&source, wav).unwrap();
    let destination = root.join("out");
    let request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(((std::process::id() as u128) << 64) | 4),
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: root
            .join("missing-model.bin")
            .to_string_lossy()
            .into_owned(),
        model_sha256: [0; 32],
        destination: destination.to_string_lossy().into_owned(),
        config: JobConfig {
            language: LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Cpu,
        },
    };
    let mut app = ImportApplication::new(AsyncImportIo::start(root.join("no-worker.exe")));
    app.dispatch(AppCommand::EnqueueImport { request }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let queued = loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if let Some(entry) = view.queue.first() {
            break entry.request.clone();
        }
        assert!(
            Instant::now() < deadline,
            "durable queue admission timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    app.dispatch(AppCommand::ProcessQueued {
        request: queued.clone(),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view
            .message
            .as_deref()
            .is_some_and(|message| message.contains("ModelMissing"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "preparation failure was not reported: message={:?}, active_job={:?}, queue={:?}",
            view.message,
            view.active_job,
            view.queue
                .iter()
                .map(|entry| entry.status)
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    app.dispatch(AppCommand::RemoveQueued {
        job_id: queued.job_id,
        generation: queued.generation,
    })
    .unwrap();
    wait_for_cancelled_tombstone(&mut app, queued.job_id, queued.generation);
    std::fs::remove_dir_all(root).unwrap();
}

fn wait_for_cancelled_tombstone(
    app: &mut ImportApplication<AsyncImportIo>,
    job_id: JobId,
    generation: Generation,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if let Some(entry) = view
            .queue
            .iter()
            .find(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
        {
            if entry.status == whisper_core::ports::ImportQueueStatus::Cancelled {
                assert_eq!(entry.intent, None);
                assert_eq!(entry.intent_order, None);
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "cancelled tombstone was not acknowledged"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg_attr(
    not(feature = "native-tests"),
    ignore = "requires WHISPER_L02_MP3_FIXTURE, WHISPER_L01_MODEL and whisper-worker-cpu.exe"
)]
fn real_mp3_runs_through_durable_choice_cpu_worker_and_txt_srt_archive() {
    let source = PathBuf::from(
        std::env::var_os("WHISPER_L02_MP3_FIXTURE")
            .expect("WHISPER_L02_MP3_FIXTURE is required for native MP3 decoding"),
    );
    let model = PathBuf::from(
        std::env::var_os("WHISPER_L01_MODEL")
            .expect("WHISPER_L01_MODEL is required for the approved Turbo model"),
    );
    assert!(source.is_file());
    assert!(model.is_file());
    let source_hash = sha256_file(&source).unwrap();
    let destination = std::env::temp_dir().join(format!(
        "whisper-l02-mp3-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&destination).unwrap();
    let worker = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("whisper-worker-cpu.exe");
    assert!(
        worker.is_file(),
        "CPU worker binary must exist at {}",
        worker.display()
    );
    let mut app = ImportApplication::new(AsyncImportIo::start(worker));
    let job_id = r11_mp3_job_id(2);
    let request = r11_mp3_request(2, &source, &destination, &model);
    app.dispatch(AppCommand::EnqueueImport { request }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let queued = loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if let Some(entry) = view.queue.first() {
            break entry.request.clone();
        }
        assert!(
            Instant::now() < deadline,
            "durable queue acknowledgment timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    app.dispatch(AppCommand::ProcessQueued { request: queued })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    loop {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        if view
            .active_job
            .is_some_and(|(_, state)| state == JobState::Complete)
        {
            break;
        }
        if view
            .active_job
            .is_some_and(|(_, state)| matches!(state, JobState::Recoverable | JobState::Cancelled))
        {
            panic!("MP3 import did not complete: {:?}", view.message);
        }
        assert!(
            Instant::now() < deadline,
            "MP3 import timed out: {:?}",
            view.message
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        sha256_file(&source).unwrap(),
        source_hash,
        "source remains unchanged"
    );
    let history = whisper_adapters::archive::ArchiveStore::scan(&destination).unwrap();
    assert!(
        history
            .iter()
            .any(|item| item.job_id == job_id && item.complete),
        "verified TXT/SRT archive is published"
    );
    std::fs::remove_dir_all(destination).unwrap();
}

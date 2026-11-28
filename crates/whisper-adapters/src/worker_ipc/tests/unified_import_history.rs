#[test]
#[cfg_attr(
    not(feature = "native-tests"),
    ignore = "requires models/parakeet-tdt-0.6b-v3.q8_0.gguf for model-catalogue archive preparation; mixed synthetic unified capture/import scenario"
)]
// TODO(DEBT-10): extract the synthetic scenario from its real model/catalogue prerequisite.
fn failed_unified_resume_preserves_interrupted_source_binding_and_queue_identity() {
    let root = test_artifact_root("queued-unified-resume-refused").join(format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source_path = root.join("source.wav");
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(&source_path).unwrap();
    writer.append(&vec![0_i16; 3 * 16_000]).unwrap();
    writer.finish().unwrap();
    let source_sha = hex_sha256(&source_path);
    let mut previous = unified_import_request(&root.join("archive"), &source_path, 0x44_200);
    assert_real_unified_model(&previous);
    ArchiveStore::identify_source(&mut previous).unwrap();
    let mut archive = ArchiveStore::new(&previous.destination);
    archive.prepare(previous.clone()).unwrap();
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
    let (settings_root, resumed_generation) =
        establish_conflicting_resume_binding(&previous, &root);

    let (observer, source_binding_events) = NativeQualificationObserver::channel();
    let runtime = ImportRuntime::new_with_workers_and_parakeet_registry(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
        None,
        WorkerRuntimeConfig {
            snapshot_registry_root: Some(settings_root.clone()),
            require_snapshot_registry: true,
            ..WorkerRuntimeConfig::default()
        },
    )
    .with_controlled_transcriber(controlled_worker().0)
    .with_native_harness_observer(observer);
    let mut app = ImportApplication::new(RuntimeImportPort {
        runtime,
        events: VecDeque::new(),
        capture_progress: None,
        document_revision: None,
        unified_stop_submissions: None,
        controlled_capture_blocks: None,
    });

    app.dispatch(AppCommand::ResumeInterrupted {
        request: previous.clone(),
    })
    .unwrap();
    let mut observed_message = None;
    let mut observed_recoverable = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let view = app.dispatch(AppCommand::Refresh).unwrap();
        observed_message = view.message.clone();
        observed_recoverable = view.unified_parakeet_sessions.iter().any(|session| {
            (session.job_id, session.generation) == (previous.job_id, resumed_generation)
                && session.phase == whisper_core::ports::UnifiedSessionPhase::Recoverable
        });
        if observed_recoverable {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        observed_recoverable,
        "resume conflict must become terminal and visible: {observed_message:?}"
    );
    assert_failed_resume_preserved_bindings(
        &previous,
        resumed_generation,
        &settings_root,
        &source_path,
        source_sha,
        &observed_message,
        &source_binding_events,
    );
    assert_failed_resume_artifacts_are_retained(
        app,
        &previous,
        &settings_root,
        resumed_generation,
        &root,
    );
}

#[test]
fn published_archive_txt_srt_and_wav_are_projected_into_same_session_history() {
    let root = test_artifact_root("published-history-same-session");
    std::fs::create_dir_all(&root).unwrap();
    let destination = root.join("archive");
    std::fs::create_dir_all(&destination).unwrap();
    let source = root.join("source.wav");
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(&source).unwrap();
    writer.append(&vec![42_i16; 16_000]).unwrap();
    writer.finish().unwrap();
    let job_id = JobId(0x71_900);
    let import_job = JobId(0x71_901);
    let generation = Generation::first();
    let automatic = whisper_core::ports::AutomaticFinalImport {
        request: ImportRequest {
            strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id: import_job,
            generation,
            source_path: source.to_string_lossy().into_owned(),
            source_sha256: None,
            source_samples: None,
            model_path: "fixture-model.bin".into(),
            model_sha256: [7; 32],
            destination: destination.to_string_lossy().into_owned(),
            config: whisper_core::JobConfig {
                language: whisper_core::LanguageChoice::Automatic,
                compute: whisper_core::ComputeChoice::Auto,
            },
        },
        outputs: whisper_core::ports::AutomaticFinalOutputPaths {
            txt_path: "automatic-final.txt".into(),
            srt_path: "automatic-final.srt".into(),
            companion_json_path: "automatic-final.json".into(),
        },
        gpu_candidate: None,
    };
    let runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: root.join("unused-cpu"),
            gpu: root.join("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    );
    let mut app = ImportApplication::new(AutomaticFinalProjectionIo {
        runtime,
        events: VecDeque::new(),
        next_automatic: Some(automatic),
        automatic_source: source.clone(),
        automatic_destination: None,
    });
    let destination_text = destination.to_string_lossy().into_owned();
    app.dispatch(AppCommand::ScanHistory {
        destination: destination_text.clone(),
    })
    .unwrap();
    let initial = app.dispatch(AppCommand::Refresh).unwrap();
    assert!(initial.history.is_empty());
    app.dispatch(AppCommand::StartDirectLiveConfigured {
        request: whisper_core::LiveRequest {
            job_id,
            generation,
            model_path: "fixture-model.bin".into(),
            model_sha256: [7; 32],
            destination: destination_text,
            group_offset_samples: 0,
            auto_stop_after_speech_samples: None,
            microphone: Default::default(),
            microphone_gain_db: 0,
            config: whisper_core::JobConfig {
                language: whisper_core::LanguageChoice::Automatic,
                compute: whisper_core::ComputeChoice::Auto,
            },
        },
    })
    .unwrap();
    let mut view = initial;
    for _ in 0..12 {
        view = app.dispatch(AppCommand::Refresh).unwrap();
        if view.history.iter().any(|item| item.job_id == import_job) {
            break;
        }
    }
    assert_published_history_projection(&view, &source, import_job, generation);
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

fn assert_published_history_projection(
    view: &whisper_core::AppView,
    source: &Path,
    import_job: JobId,
    generation: Generation,
) {
    let source_sha = crate::archive::test_support::sha256_hex(source).unwrap();
    let item = view
        .history
        .iter()
        .filter(|item| {
            item.job_id == import_job
                && item.generation == generation
                && item.source_sha256 == source_sha
        })
        .next()
        .expect("the just-published archive appears without restarting the application");
    assert_eq!(
        view.history
            .iter()
            .filter(|item| {
                item.job_id == import_job
                    && item.generation == generation
                    && item.source_sha256 == source_sha
            })
            .count(),
        1,
        "publication refresh must add one exact history row"
    );
    assert!(item.complete);
    let wav = item
        .source_path
        .as_deref()
        .expect("history exposes source WAV");
    let txt = item
        .text_path
        .as_deref()
        .expect("history exposes published TXT");
    assert!(Path::new(wav).is_file());
    assert!(Path::new(txt).is_file());
    assert!(Path::new(txt).with_extension("srt").is_file());
    assert!(
        std::fs::read_to_string(txt)
            .unwrap()
            .contains("A real archive publication appears in history.")
    );
    assert!(!view.history_scan_pending);
}

struct AutomaticFinalProjectionIo {
    runtime: ImportRuntime,
    events: VecDeque<ImportEvent>,
    next_automatic: Option<whisper_core::ports::AutomaticFinalImport>,
    automatic_source: PathBuf,
    automatic_destination: Option<(JobId, Generation, String)>,
}

impl ImportIoPort for AutomaticFinalProjectionIo {
    fn submit(&mut self, effect: ImportEffect) -> Result<(), PortError> {
        match effect {
            ImportEffect::StartDirectLive(request) => self.schedule_capture_events(request),
            ImportEffect::StartAutomaticFinalTranscription(import) => {
                self.schedule_automatic_final(import)?;
            }
            ImportEffect::StartWorker(request) => self.schedule_worker_events(request)?,
            ImportEffect::PersistSegment(segment) => {
                self.events.push_back(ImportEvent::Persisted {
                    job_id: segment.job_id,
                    generation: segment.generation,
                    sequence: segment.segment_id.0,
                });
            }
            ImportEffect::Publish {
                job_id, generation, ..
            } => self.publish_archive(job_id, generation)?,
            ImportEffect::ScanHistory { destination } => self
                .runtime
                .effect(ImportEffect::ScanHistory { destination }, &mut self.events),
            _ => {}
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<ImportEvent>, PortError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(Some(event));
        }
        self.runtime
            .poll()
            .transpose()
            .map_err(|_| PortError::Unavailable)
    }
}

impl AutomaticFinalProjectionIo {
    fn schedule_capture_events(&mut self, request: whisper_core::LiveRequest) {
        self.events.push_back(ImportEvent::ParakeetLiveStarted {
            job_id: request.job_id,
            generation: request.generation,
            session_id: 1,
            backend: "CPU".into(),
        });
        self.events.push_back(ImportEvent::ParakeetCaptureStopped {
            job_id: request.job_id,
            generation: request.generation,
            session_id: 1,
            wav_path: self.automatic_source.to_string_lossy().into_owned(),
            txt_path: None,
            srt_path: None,
            complete: false,
            final_segments: Vec::new(),
            unresolved: Vec::new(),
            diagnostic: None,
            automatic_final: self.next_automatic.take(),
        });
    }

    fn schedule_automatic_final(
        &mut self,
        import: whisper_core::ports::AutomaticFinalImport,
    ) -> Result<(), PortError> {
        let mut request = import.request;
        self.automatic_destination = Some((
            request.job_id,
            request.generation,
            request.destination.clone(),
        ));
        request.source_sha256 = Some(
            crate::archive::sha256_file(&self.automatic_source)
                .map_err(|_| PortError::Unavailable)?,
        );
        request.source_samples = Some(
            crate::archive::source_output_samples(&self.automatic_source)
                .map_err(|_| PortError::Unavailable)?,
        );
        self.events.push_back(ImportEvent::Prepared(request));
        Ok(())
    }

    fn schedule_worker_events(&mut self, request: ImportRequest) -> Result<(), PortError> {
        let samples = request.source_samples.ok_or(PortError::Unavailable)?;
        self.events.push_back(ImportEvent::Ready {
            job_id: request.job_id,
            generation: request.generation,
            backend: "CPU".into(),
        });
        self.events.push_back(ImportEvent::Segment(WorkerSegment {
            job_id: request.job_id,
            generation: request.generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: whisper_core::SourceRange::new(0, samples, 16_000)
                .ok_or(PortError::Unavailable)?,
            text: "A real archive publication appears in history.".into(),
        }));
        self.events.push_back(ImportEvent::End {
            job_id: request.job_id,
            generation: request.generation,
            last_sequence: 1,
            last_offset: samples,
        });
        Ok(())
    }

    fn publish_archive(&mut self, job_id: JobId, generation: Generation) -> Result<(), PortError> {
        let (_, _, destination) = self
            .automatic_destination
            .as_ref()
            .filter(|(job, current_generation, _)| {
                *job == job_id && *current_generation == generation
            })
            .ok_or(PortError::Unavailable)?;
        crate::archive::test_support::publish_history_fixture(
            Path::new(destination),
            &self.automatic_source,
            job_id,
        )
        .map_err(|_| PortError::Unavailable)?;
        self.events
            .push_back(ImportEvent::Published { job_id, generation });
        Ok(())
    }
}

fn assert_failed_resume_artifacts_are_retained(
    app: ImportApplication<RuntimeImportPort>,
    previous: &ImportRequest,
    settings_root: &Path,
    resumed_generation: Generation,
    root: &Path,
) {
    drop(app);
    let retained = crate::source_binding::SourceBinding::reopen_for_identity(
        &settings_root,
        Path::new(&previous.destination),
        previous.job_id,
        previous.generation,
    )
    .unwrap()
    .expect("the original binding remains available after the refusal");
    retained.retire().unwrap();
    retire_conflicting_resume_binding(&previous, &settings_root, resumed_generation);
    std::fs::remove_dir_all(root).unwrap();
}

fn assert_failed_resume_preserved_bindings(
    previous: &ImportRequest,
    resumed_generation: Generation,
    settings_root: &Path,
    source_path: &Path,
    source_sha: [u8; 32],
    observed_message: &Option<String>,
    source_binding_events: &Receiver<NativeQualificationEvent>,
) {
    let source_binding_maps = source_binding_map_events(source_binding_events);
    assert!(
        source_binding_maps.iter().any(|(operation, bindings)| {
            *operation == "resume-transfer"
                && bindings.contains(&(previous.job_id, previous.generation.get()))
                && bindings.contains(&(previous.job_id, resumed_generation.get()))
        }),
        "conflict must retain both in-memory identities: {source_binding_maps:?}"
    );
    assert_interrupted_resume_remains_queued(previous);
    let old_binding = crate::source_binding::SourceBinding::reopen_for_identity(
        settings_root,
        Path::new(&previous.destination),
        previous.job_id,
        previous.generation,
    )
    .unwrap()
    .expect("failed resume must keep the original durable binding");
    assert_eq!(old_binding.source_sha256(), previous.source_sha256.unwrap());
    drop(old_binding);
    let conflicting_binding = crate::source_binding::SourceBinding::reopen_for_identity(
        settings_root,
        Path::new(&previous.destination),
        previous.job_id,
        resumed_generation,
    )
    .unwrap()
    .expect("an ambiguous resumed binding must not be silently removed");
    assert_eq!(
        conflicting_binding.source_sha256(),
        previous.source_sha256.unwrap()
    );
    drop(conflicting_binding);
    assert_eq!(hex_sha256(source_path), source_sha);
    assert!(
        observed_message
            .as_deref()
            .is_some_and(|message| message.contains("SourceSnapshotMismatch"))
    );
}

fn establish_conflicting_resume_binding(
    previous: &ImportRequest,
    root: &Path,
) -> (PathBuf, Generation) {
    let settings_root = root.join("settings");
    drop(crate::source_binding::SourceBinding::acquire(previous, &settings_root).unwrap());
    let resumed_generation = previous.generation.next().unwrap();
    let mut conflicting_resumed = previous.clone();
    conflicting_resumed.generation = resumed_generation;
    drop(
        crate::source_binding::SourceBinding::acquire(&conflicting_resumed, &settings_root)
            .unwrap(),
    );
    (settings_root, resumed_generation)
}

fn assert_interrupted_resume_remains_queued(previous: &ImportRequest) {
    let queue = crate::queue_store::QueueStore::open(&previous.destination).unwrap();
    assert!(queue.entries().iter().any(|entry| {
        (entry.request.job_id, entry.request.generation) == (previous.job_id, previous.generation)
            && entry.status == crate::queue_store::QueueStatus::Interrupted
    }));
}

fn retire_conflicting_resume_binding(
    previous: &ImportRequest,
    settings_root: &Path,
    resumed_generation: Generation,
) {
    crate::source_binding::SourceBinding::reopen_for_identity(
        settings_root,
        Path::new(&previous.destination),
        previous.job_id,
        resumed_generation,
    )
    .unwrap()
    .expect("conflicting resumed binding remains available for explicit recovery")
    .retire()
    .unwrap();
}

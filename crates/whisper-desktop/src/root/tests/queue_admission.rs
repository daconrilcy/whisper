#[test]
    fn active_job_still_admits_a_second_import_for_fifo_scheduling() {
        let model_root = fixture_root("active-queue-admission");
        std::fs::create_dir_all(&model_root).unwrap();
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let events = io.events.clone();
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let model_path = model_root
            .join(
                model_registry::model(ModelId::WhisperLargeV3Turbo)
                    .artifact
                    .file_name,
            )
            .to_string_lossy()
            .into_owned();
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver(snapshot),
        );
        let first = request(model_path.clone(), turbo_sha(), "archive".into());
        app.dispatch(AppCommand::StartImport {
            request: first.clone(),
        })
        .unwrap();
        events.lock().unwrap().push_back(ImportEvent::Queue(vec![
            whisper_core::ports::ImportQueueEntry {
                sequence: 1,
                request: first.clone(),
                status: whisper_core::ports::ImportQueueStatus::Waiting,
                intent: Some(whisper_core::ports::ImportQueueIntent::Transcribe),
                intent_order: Some(1),
            },
        ]));
        app.dispatch(AppCommand::Refresh).unwrap();
        let first_active = app.inner.view().active_job;
        assert!(first_active.is_some());

        let mut second = request(model_path, turbo_sha(), "archive".into());
        second.job_id = JobId(first.job_id.0 + 1);
        app.dispatch(AppCommand::StartImport {
            request: second.clone(),
        })
        .unwrap();

        assert_eq!(app.inner.view().active_job, first_active);
        assert!(effects.lock().unwrap().iter().any(|effect| matches!(
            effect,
            ImportEffect::EnqueueForTranscription(request) if request.job_id == second.job_id
        )));
        std::fs::remove_dir_all(model_root).unwrap();
    }

    #[test]
    fn deferred_gpu_proof_stays_with_second_import_until_fifo_start() {
        let model_root = fixture_root("deferred-gpu-proof-fifo");
        std::fs::create_dir_all(&model_root).unwrap();
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let events = io.events.clone();
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let model_path = model_root
            .join(
                model_registry::model(ModelId::WhisperLargeV3Turbo)
                    .artifact
                    .file_name,
            )
            .to_string_lossy()
            .into_owned();
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver(snapshot),
        );
        let mut first = request(model_path.clone(), turbo_sha(), "archive".into());
        first.config.compute = ComputeChoice::Gpu;
        let mut second = request(model_path, turbo_sha(), "archive".into());
        second.job_id = JobId(first.job_id.0 + 1);
        second.config.compute = ComputeChoice::Gpu;
        let first_proof = gpu_proof("gpu:first");
        let second_proof = gpu_proof("gpu:second");

        app.set_gpu_candidate(first.job_id, first.generation, Some(first_proof.clone()))
            .unwrap();
        app.dispatch(AppCommand::StartImport {
            request: first.clone(),
        })
        .unwrap();
        events.lock().unwrap().push_back(ImportEvent::Queue(vec![
            queue_waiting(&first, 1),
        ]));
        app.dispatch(AppCommand::Refresh).unwrap();
        let active_first = app.inner.view().active_job;
        assert_eq!(active_first.map(|(job_id, _)| job_id), Some(first.job_id));

        app.set_gpu_candidate(
            second.job_id,
            second.generation,
            Some(second_proof.clone()),
        )
        .unwrap();
        app.dispatch(AppCommand::StartImport {
            request: second.clone(),
        })
        .unwrap();
        assert_eq!(app.inner.view().active_job, active_first);

        events.lock().unwrap().push_back(ImportEvent::Published {
            job_id: first.job_id,
            generation: first.generation,
        });
        app.dispatch(AppCommand::Refresh).unwrap();
        assert_eq!(
            app.inner.view().active_job,
            Some((first.job_id, whisper_core::JobState::Complete))
        );
        assert!(app.inner.view().last_result.is_some());

        events.lock().unwrap().push_back(ImportEvent::Queue(vec![
            whisper_core::ports::ImportQueueEntry {
                sequence: 1,
                request: first.clone(),
                status: whisper_core::ports::ImportQueueStatus::Published,
                intent: None,
                intent_order: None,
            },
            queue_waiting(&second, 2),
        ]));
        app.dispatch(AppCommand::Refresh).unwrap();

        let effects = effects.lock().unwrap();
        let first_candidate = effects.iter().position(|effect| matches!(
            effect,
            ImportEffect::SetGpuCandidate { job_id, candidate: Some(actual), .. }
                if *job_id == first.job_id && actual == &first_proof
        )).unwrap();
        let second_candidate = effects.iter().position(|effect| matches!(
            effect,
            ImportEffect::SetGpuCandidate { job_id, candidate: Some(actual), .. }
                if *job_id == second.job_id && actual == &second_proof
        )).unwrap();
        let second_start = effects.iter().position(|effect| matches!(
            effect,
            ImportEffect::ProcessQueued(request) if request.job_id == second.job_id
        )).unwrap();
        assert!(first_candidate < second_candidate && second_candidate < second_start);
        assert_eq!(effects.iter().filter(|effect| matches!(
            effect,
            ImportEffect::ProcessQueued(request) if request.job_id == second.job_id
        )).count(), 1);
        assert_eq!(
            app.inner.view().active_job.map(|(job_id, _)| job_id),
            Some(second.job_id)
        );
        drop(effects);
        std::fs::remove_dir_all(model_root).unwrap();
    }

    #[test]
    fn restored_import_receives_gpu_proof_before_deferred_scheduler_start() {
        let mut fixture = RestoredImportFixture::new();
        fixture.defer_restored_request_while_first_is_active();
        fixture.acknowledge_restored_intent();
        fixture.finish_first_and_start_restored();
        let model_root = fixture.model_root.clone();
        drop(fixture);
        std::fs::remove_dir_all(model_root).unwrap();
    }

    struct RestoredImportFixture {
        model_root: std::path::PathBuf,
        app: DesktopAdmissionApplication<RecordingIo>,
        events: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<ImportEvent>>>,
        effects: std::sync::Arc<std::sync::Mutex<Vec<ImportEffect>>>,
        first: ImportRequest,
        restored: ImportRequest,
        first_proof: whisper_core::gpu_inventory::GpuRuntimeIdentity,
        restored_proof: whisper_core::gpu_inventory::GpuRuntimeIdentity,
    }

    impl RestoredImportFixture {
        fn new() -> Self {
            let model_root = fixture_root("restored-deferred-gpu-proof");
            std::fs::create_dir_all(&model_root).unwrap();
            let io = RecordingIo::default();
            let effects = io.effects.clone();
            let events = io.events.clone();
            let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
            let model_path = model_root
                .join(
                    model_registry::model(ModelId::WhisperLargeV3Turbo)
                        .artifact
                        .file_name,
                )
                .to_string_lossy()
                .into_owned();
            let app = guarded_application(
                io,
                &model_root,
                "C:/known/turbo.bin".into(),
                admission_receiver(snapshot),
            );
            let mut first = request(model_path.clone(), turbo_sha(), "archive".into());
            first.config.compute = ComputeChoice::Gpu;
            let mut restored = request(model_path, turbo_sha(), "archive".into());
            restored.job_id = JobId(first.job_id.0 + 1);
            restored.config.compute = ComputeChoice::Gpu;
            Self {
                model_root,
                app,
                events,
                effects,
                first,
                restored,
                first_proof: gpu_proof("gpu:first"),
                restored_proof: gpu_proof("gpu:restored"),
            }
        }

        fn defer_restored_request_while_first_is_active(&mut self) {
            self.app
                .set_gpu_candidate(
                    self.first.job_id,
                    self.first.generation,
                    Some(self.first_proof.clone()),
                )
                .unwrap();
            self.app
                .dispatch(AppCommand::StartImport {
                    request: self.first.clone(),
                })
                .unwrap();
            self.events.lock().unwrap().push_back(ImportEvent::Queue(vec![
                queue_waiting(&self.first, 1),
                whisper_core::ports::ImportQueueEntry {
                    sequence: 2,
                    request: self.restored.clone(),
                    status: whisper_core::ports::ImportQueueStatus::Imported,
                    intent: None,
                    intent_order: None,
                },
            ]));
            self.app.dispatch(AppCommand::Refresh).unwrap();
            assert_eq!(
                self.app.inner.view().active_job.map(|(job_id, _)| job_id),
                Some(self.first.job_id)
            );
            self.app
                .set_gpu_candidate(
                    self.restored.job_id,
                    self.restored.generation,
                    Some(self.restored_proof.clone()),
                )
                .unwrap();
            self.app
                .dispatch(AppCommand::ProcessQueued {
                    request: self.restored.clone(),
                })
                .unwrap();
            assert!(self.effects.lock().unwrap().iter().all(|effect| !matches!(
                effect,
                ImportEffect::SetGpuCandidate { job_id, .. }
                    if *job_id == self.restored.job_id
            )));
        }

        fn acknowledge_restored_intent(&mut self) {
            self.events.lock().unwrap().push_back(ImportEvent::Queue(vec![
                queue_waiting(&self.first, 1),
                queue_waiting(&self.restored, 2),
            ]));
            self.app.dispatch(AppCommand::Refresh).unwrap();
            assert_eq!(
                self.app.inner.view().active_job.map(|(job_id, _)| job_id),
                Some(self.first.job_id)
            );
            assert!(self.effects.lock().unwrap().iter().all(|effect| !matches!(
                effect,
                ImportEffect::ProcessQueued(request)
                    if request.job_id == self.restored.job_id
            )));
        }

        fn finish_first_and_start_restored(&mut self) {
            self.events.lock().unwrap().push_back(ImportEvent::Published {
                job_id: self.first.job_id,
                generation: self.first.generation,
            });
            self.events.lock().unwrap().push_back(ImportEvent::Queue(vec![
                whisper_core::ports::ImportQueueEntry {
                    sequence: 1,
                    request: self.first.clone(),
                    status: whisper_core::ports::ImportQueueStatus::Published,
                    intent: None,
                    intent_order: None,
                },
                queue_waiting(&self.restored, 2),
            ]));
            self.app.dispatch(AppCommand::Refresh).unwrap();
            self.assert_proofs_before_restored_start();
        }

        fn assert_proofs_before_restored_start(&self) {
            let effects = self.effects.lock().unwrap();
            let first_proofs = effects.iter().filter(|effect| matches!(
                effect,
                ImportEffect::SetGpuCandidate { job_id, candidate: Some(actual), .. }
                    if *job_id == self.first.job_id && actual == &self.first_proof
            )).count();
            let restored_candidate = effects.iter().position(|effect| matches!(
                effect,
                ImportEffect::SetGpuCandidate { job_id, candidate: Some(actual), .. }
                    if *job_id == self.restored.job_id && actual == &self.restored_proof
            )).unwrap();
            let restored_start = effects.iter().position(|effect| matches!(
                effect,
                ImportEffect::ProcessQueued(request)
                    if request.job_id == self.restored.job_id
            )).unwrap();
            assert_eq!(first_proofs, 1);
            assert!(restored_candidate < restored_start);
            assert_eq!(effects.iter().filter(|effect| matches!(
                effect,
                ImportEffect::SetGpuCandidate { job_id, candidate: Some(actual), .. }
                    if *job_id == self.restored.job_id && actual == &self.restored_proof
            )).count(), 1);
            assert_eq!(effects.iter().filter(|effect| matches!(
                effect,
                ImportEffect::ProcessQueued(request)
                    if request.job_id == self.restored.job_id
            )).count(), 1);
            assert_eq!(
                self.app.inner.view().active_job.map(|(job_id, _)| job_id),
                Some(self.restored.job_id)
            );
        }
    }

    fn queue_waiting(
        request: &ImportRequest,
        sequence: u64,
    ) -> whisper_core::ports::ImportQueueEntry {
        whisper_core::ports::ImportQueueEntry {
            sequence,
            request: request.clone(),
            status: whisper_core::ports::ImportQueueStatus::Waiting,
            intent: Some(whisper_core::ports::ImportQueueIntent::Transcribe),
            intent_order: Some(sequence),
        }
    }

    fn gpu_proof(pnp_instance_id: &str) -> whisper_core::gpu_inventory::GpuRuntimeIdentity {
        whisper_core::gpu_inventory::GpuRuntimeIdentity {
            generation: 1,
            pnp_instance_id: pnp_instance_id.into(),
            dxgi_rank: 0,
            luid: 1,
            pci_id: "0000:00:02.0".into(),
            cuda_ordinal: 0,
            ggml_ordinal: 0,
        }
    }

    
#[test]
fn terminal_job_state_allows_new_gpu_start_with_candidate_before_start_effect() {
    let model_root = fixture_root("terminal-gpu-restart");
    std::fs::create_dir_all(&model_root).unwrap();
    let io = RecordingIo::default();
    let effects = io.effects.clone();
    let events = io.events.clone();
    let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
    let model_path = model_root
        .join(
            model_registry::model(ModelId::WhisperLargeV3Turbo)
                .artifact
                .file_name,
        )
        .to_string_lossy()
        .into_owned();
    let mut app = guarded_application(
        io,
        &model_root,
        "C:/known/turbo.bin".into(),
        admission_receiver(snapshot),
    );
    let previous = request(model_path.clone(), turbo_sha(), "archive".into());
    app.dispatch(AppCommand::StartImport {
        request: previous.clone(),
    })
    .unwrap();
    events.lock().unwrap().push_back(ImportEvent::Queue(vec![
        whisper_core::ports::ImportQueueEntry {
            sequence: 1,
            request: previous.clone(),
            status: whisper_core::ports::ImportQueueStatus::Waiting,
            intent: Some(whisper_core::ports::ImportQueueIntent::Transcribe),
            intent_order: Some(1),
        },
    ]));
    app.dispatch(AppCommand::Refresh).unwrap();
    events.lock().unwrap().push_back(ImportEvent::Failed {
        job_id: previous.job_id,
        generation: previous.generation,
        message: "échec simulé".into(),
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    let mut terminal_queue = app.inner.view().queue;
    let entry = terminal_queue
        .iter_mut()
        .find(|entry| {
            entry.request.job_id == previous.job_id
                && entry.request.generation == previous.generation
        })
        .unwrap();
    entry.status = whisper_core::ports::ImportQueueStatus::Failed;
    entry.intent = None;
    entry.intent_order = None;
    events
        .lock()
        .unwrap()
        .push_back(ImportEvent::Queue(terminal_queue));
    let terminal = app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(
        terminal.active_job,
        Some((previous.job_id, whisper_core::JobState::Recoverable))
    );

    let mut next = request(model_path, turbo_sha(), "archive".into());
    next.job_id = JobId(902);
    next.config.compute = ComputeChoice::Gpu;
    let candidate = whisper_core::gpu_inventory::GpuRuntimeIdentity {
        generation: 1,
        pnp_instance_id: "PCI\\VEN_10DE&DEV_1B06".into(),
        dxgi_rank: 0,
        luid: 7,
        pci_id: "10DE:1B06".into(),
        cuda_ordinal: 0,
        ggml_ordinal: 0,
    };
    app.set_gpu_candidate(next.job_id, next.generation, Some(candidate.clone()))
        .unwrap();
    app.dispatch(AppCommand::StartImport {
        request: next.clone(),
    })
    .unwrap();

    assert_failed_terminal_effect_order(&effects, &previous, &next, &candidate);
}

fn assert_failed_terminal_effect_order(
    effects: &std::sync::Arc<std::sync::Mutex<Vec<ImportEffect>>>,
    previous: &ImportRequest,
    next: &ImportRequest,
    candidate: &whisper_core::gpu_inventory::GpuRuntimeIdentity,
) {
    let effects = effects.lock().unwrap();
    assert!(matches!(
        effects.as_slice(),
        [
            ImportEffect::EnqueueForTranscription(_),
            ImportEffect::ProcessQueued(_),
            ImportEffect::SetQueueStatus {
                job_id: failed_job_id,
                generation: failed_generation,
                status: whisper_core::ports::ImportQueueStatus::Failed,
                ..
            },
            ImportEffect::SetGpuCandidate {
                job_id,
                generation,
                candidate: Some(actual),
            },
            ImportEffect::EnqueueForTranscription(request),
        ] if *failed_job_id == previous.job_id
            && *failed_generation == previous.generation
            && *job_id == next.job_id
            && *generation == next.generation
            && actual == candidate
            && request == next
    ));
}


#[test]
fn active_job_refuses_interrupted_resume_without_gpu_candidate_effect() {
    let model_root = fixture_root("active-resume-admission");
    std::fs::create_dir_all(&model_root).unwrap();
    let io = RecordingIo::default();
    let effects = io.effects.clone();
    let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
    let model_path = model_root
        .join(
            model_registry::model(ModelId::WhisperLargeV3Turbo)
                .artifact
                .file_name,
        )
        .to_string_lossy()
        .into_owned();
    let mut app = guarded_application(
        io,
        &model_root,
        "C:/known/turbo.bin".into(),
        admission_receiver(snapshot),
    );
    let request = request(model_path, turbo_sha(), "archive".into());
    app.dispatch(AppCommand::StartImport {
        request: request.clone(),
    })
    .unwrap();
    app.set_gpu_candidate(request.job_id, request.generation, None)
        .unwrap();

    assert_eq!(
        app.dispatch(AppCommand::ResumeInterrupted { request }),
        Err(ApplicationError::InvalidCommand)
    );
    assert!(
        effects
            .lock()
            .unwrap()
            .iter()
            .all(|effect| !matches!(effect, ImportEffect::SetGpuCandidate { .. }))
    );
}


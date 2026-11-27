use super::*;

#[cfg(windows)]
#[test]
fn application_created_capture_wav_is_recorded_as_a_profile_admission() {
    let root = std::env::temp_dir().join(format!(
        "whisper-cascade-capture-provenance-{}-{}",
        std::process::id(),
        crate::worker_ipc::runtime::unix_time_ms()
    ));
    let archive = root.join("transcriptions");
    let registry = root.join("Whisper/settings/reprocessing-snapshots");
    std::fs::create_dir_all(&archive).unwrap();
    std::fs::create_dir_all(&registry).unwrap();
    let model_path = PathBuf::from(
        std::env::var_os("N1_TEST_PERSONAL_PARAKEET_MODEL")
            .expect("registered Parakeet model is supplied read-only by guard-level1"),
    );
    let model =
        whisper_core::model_registry::model(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3);
    assert_eq!(
        crate::parakeet_import::sha256_file(&model_path).unwrap(),
        model.artifact.sha256
    );
    let model_sha256 = (0..32)
        .map(|index| {
            u8::from_str_radix(&model.artifact.sha256[index * 2..index * 2 + 2], 16).unwrap()
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let capture_path = archive.join("micro-capture.wav");
    let mut writer = crate::parakeet_audio::PcmPartWriter::create(&capture_path).unwrap();
    writer.append(&vec![0_i16; 16_000]).unwrap();
    writer.finish().unwrap();

    crate::source_provenance::initialize(&registry).unwrap();
    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    );
    runtime.snapshot_registry_root = Some(registry.clone());
    let request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(0xCA7),
        generation: Generation::first(),
        source_path: capture_path.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: model_path.to_string_lossy().into_owned(),
        model_sha256,
        destination: archive.to_string_lossy().into_owned(),
        config: whisper_core::JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: whisper_core::ComputeChoice::Auto,
        },
    };
    let automatic = whisper_core::ports::AutomaticFinalImport {
        outputs: whisper_core::ports::AutomaticFinalOutputPaths {
            txt_path: root
                .join("capture-final.txt")
                .to_string_lossy()
                .into_owned(),
            srt_path: root
                .join("capture-final.srt")
                .to_string_lossy()
                .into_owned(),
            companion_json_path: root
                .join("capture-final.json")
                .to_string_lossy()
                .into_owned(),
        },
        request: request.clone(),
        gpu_candidate: None,
    };
    std::fs::write(
        &automatic.outputs.companion_json_path,
        br#"{"confirmed_intervals":[],"unresolved_intervals":[]}"#,
    )
    .unwrap();
    let mut events = VecDeque::new();
    runtime.effect(
        ImportEffect::StartAutomaticFinalTranscription(automatic),
        &mut events,
    );

    let admissions = crate::source_provenance::all_admissions(&registry)
        .unwrap()
        .1;
    assert_eq!(admissions.len(), 1, "ImportEvent values: {events:?}");
    assert_eq!(admissions[0].job_id, request.job_id);
    assert_eq!(
        admissions[0].source_path,
        capture_path.canonicalize().unwrap().to_string_lossy()
    );
    assert!(admissions[0].file_identity.is_some());
    let expected_sha = crate::archive::sha256_file(&capture_path)
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(admissions[0].source_sha256, expected_sha);

    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cascade_release_of_unreserved_capture_needs_no_snapshot_registry_lock() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "whisper-unreserved-capture-release-{}-{nonce}",
        std::process::id()
    ));
    let destination = root.join("archive");
    let registry = root.join("settings/reprocessing-snapshots");
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::create_dir_all(&registry).unwrap();
    crate::source_provenance::initialize(&registry).unwrap();
    assert!(!registry.join("reprocessing-snapshots.lock").exists());
    assert!(registry.join("cascade-source-index.json").exists());

    let mut runtime = ImportRuntime::new(
        WorkerPaths {
            cpu: PathBuf::from("unused-cpu"),
            gpu: PathBuf::from("unused-gpu"),
        },
        Arc::new(PublicationGate::default()),
    );
    runtime.snapshot_registry_root = Some(registry.clone());
    runtime
        .release_source_binding_inner(JobId(0xCA8), Generation::first(), &destination)
        .expect("an absent snapshot binding has no lock file to release");

    assert!(!registry.join("reprocessing-snapshots.lock").exists());
    assert!(registry.join("cascade-source-index.json").exists());
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}

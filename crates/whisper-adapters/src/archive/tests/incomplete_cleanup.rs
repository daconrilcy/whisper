use super::super::*;
use super::*;

#[test]
fn bounded_windows_ordinary_checkpoint_uses_its_single_file_source_proof() {
    let root = archive_characterization_root("bounded-windows-ordinary-checkpoint");
    let source = root.join("ordinary-source.wav");
    let model_path = PathBuf::from(
        std::env::var_os("N1_TEST_PERSONAL_PARAKEET_MODEL")
            .expect("registered personal Parakeet model is supplied read-only by guard-level1"),
    );
    let model =
        whisper_core::model_registry::model(whisper_core::model_catalog::ModelId::ParakeetTdt06BV3);
    assert_eq!(
        crate::parakeet_import::sha256_file(&model_path).unwrap(),
        model.artifact.sha256
    );
    let mut audio = crate::parakeet_audio::PcmPartWriter::create(&source).unwrap();
    audio.append(&vec![123_i16; 16_000]).unwrap();
    audio.finish().unwrap();
    let mut request = ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1,
        job_id: JobId(0x6107),
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: model_path.to_string_lossy().into_owned(),
        model_sha256: std::array::from_fn(|index| {
            u8::from_str_radix(&model.artifact.sha256[index * 2..index * 2 + 2], 16).unwrap()
        }),
        destination: root.to_string_lossy().into_owned(),
        config: whisper_core::JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: whisper_core::ComputeChoice::Cpu,
        },
    };
    ArchiveStore::identify_source(&mut request).unwrap();
    let mut archive = ArchiveStore::new(&root);
    archive.prepare(request.clone()).unwrap();
    archive
        .persist_segment(&whisper_core::ports::WorkerSegment {
            job_id: request.job_id,
            generation: request.generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: whisper_core::SourceRange::new(0, 16_000, 16_000).unwrap(),
            text: "ordinary bounded checkpoint".into(),
        })
        .unwrap();
    drop(archive);

    let entry = ArchiveStore::scan_read_only(&root)
        .unwrap()
        .into_iter()
        .find(|entry| entry.job_id == request.job_id && entry.generation == request.generation)
        .expect("ordinary pending archive is visible");
    assert!(!entry.complete);
    let target = ArchiveStore::capture_incomplete_cascade_target(&root, &entry).unwrap();
    assert!(target.objects.iter().any(|object| {
        object.relative_path
            == PathBuf::from("transcriptions")
                .join(format!("{:032x}", request.job_id.0))
                .join("1/pending.json")
            && object.owned
    }));
    assert!(
        target
            .objects
            .iter()
            .all(|object| !object.relative_path.ends_with("captured-source-parts.json"))
    );
    assert!(source.is_file(), "planning preserves the original audio");
    fs::remove_dir_all(root).unwrap();
}

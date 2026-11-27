use super::{
    ActiveArchive, ArchiveStore, LiveArchive, PendingRecord, PublicationIntent, SegmentRecord,
    generation_path, hex,
};
use std::{
    fs::{self, File},
    path::Path,
};
use whisper_core::{Generation, JobId, SourceRange, ports::DuplicateImportChoice};

pub(crate) fn replace_mp3_handle_with_read_only(archive: &mut LiveArchive) -> std::io::Result<()> {
    archive.mp3 = Some(File::open(&archive.mp3_pending_path)?);
    Ok(())
}

pub(crate) fn sha256_hex(path: &Path) -> Result<String, String> {
    super::sha256_file(path).map(|digest| hex(&digest))
}

pub(crate) fn publish_history_fixture(
    root: &Path,
    source_path: &Path,
    job_id: JobId,
) -> Result<(String, String), String> {
    let generation = Generation::first();
    let source_sha = super::sha256_file(source_path)?;
    let source_samples = super::source_output_samples(source_path)?;
    let directory = generation_path(root, job_id, generation);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let pending = PendingRecord {
        version: 1,
        job_id,
        generation,
        source_path: source_path.to_string_lossy().into_owned(),
        source_sha256: hex(&source_sha),
        source_samples,
        model_path: "fixture-model.bin".into(),
        model_sha256: super::APPROVED_MODEL_SHA256.into(),
        model_size: super::APPROVED_MODEL_SIZE,
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        qualification: None,
    };
    fs::write(
        directory.join("pending.json"),
        serde_json::to_vec(&pending).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        directory.join("segments.jsonl"),
        [
            serde_json::to_vec(&SegmentRecord {
                sequence: 1,
                range: SourceRange::new(0, source_samples, 16_000)
                    .ok_or_else(|| "invalid fixture audio range".to_owned())?,
                text: "A real archive publication appears in history.".into(),
            })
            .map_err(|error| error.to_string())?,
            vec![b'\n'],
        ]
        .concat(),
    )
    .map_err(|error| error.to_string())?;
    let publication = PublicationIntent {
        version: 1,
        operation_id: "history-projection-fixture".into(),
        choice: DuplicateImportChoice::CreateNew,
        source_sha256: hex(&source_sha),
        source_samples,
        expected_active: Vec::new(),
        export_basename: "history-projection-fixture".into(),
        internal_only: false,
        cleanup_id: None,
        cleanup_targets: Vec::new(),
    };
    let mut store = ArchiveStore::new(root);
    store.current = Some(ActiveArchive {
        job_id,
        generation,
        directory,
        source_sha256: source_sha,
        source_samples,
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        expected_sequence: 2,
        publication,
        segmented_source_manifest: None,
    });
    store.publish(job_id, generation, 1)?;
    Ok((hex(&source_sha), "history-projection-fixture".into()))
}

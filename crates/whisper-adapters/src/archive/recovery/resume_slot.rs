use super::resume_prefix::verify_resumed_prefix;
use super::{
    ArchiveStore, ImportRequest, Path, PendingRecord, PublicationIntent, fs, generation_path, hex,
    publication_reservation_path,
};

pub(super) fn ensure_resume_generation_slot(
    destination: &Path,
    previous: &ImportRequest,
    request: &ImportRequest,
) -> Result<(), String> {
    let directory = generation_path(destination, request.job_id, request.generation);
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: inspect resumed generation slot: {error}"
            ));
        }
        Ok(_) => {}
    }
    let evidence = verify_resume_generation(destination, request)?;
    if evidence == ResumeGenerationEvidence::Attested {
        verify_resumed_prefix(previous, request, false)?;
    }
    Ok(())
}

pub(crate) fn verify_resume_generation(
    destination: &Path,
    request: &ImportRequest,
) -> Result<ResumeGenerationEvidence, String> {
    let directory = generation_path(destination, request.job_id, request.generation);
    let metadata = match fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ResumeGenerationEvidence::Absent);
        }
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: inspect resumed generation slot: {error}"
            ));
        }
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(
            "StorageCorrupt: resumed generation slot is occupied by an unverified path".into(),
        );
    }
    let canonical_destination = destination
        .canonicalize()
        .map_err(|error| format!("StorageUnavailable: resolve archive destination: {error}"))?;
    let canonical_directory = directory
        .canonicalize()
        .map_err(|error| format!("StorageUnavailable: resolve resumed generation slot: {error}"))?;
    let expected_directory =
        generation_path(&canonical_destination, request.job_id, request.generation);
    if canonical_directory != expected_directory {
        return Err(
            "StorageCorrupt: resumed generation slot resolves through a reparse path".into(),
        );
    }
    verify_existing_generation(destination, request, &directory)?;
    Ok(ResumeGenerationEvidence::Attested)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResumeGenerationEvidence {
    Absent,
    Attested,
}

fn verify_existing_generation(
    destination: &Path,
    request: &ImportRequest,
    directory: &Path,
) -> Result<(), String> {
    let source_sha = request
        .source_sha256
        .map(|digest| hex(&digest))
        .ok_or_else(|| "SourceChanged: resumed source identity is absent".to_owned())?;
    let entries = ArchiveStore::scan_read_only(destination)
        .map_err(|error| format!("StorageUnavailable: inspect resumed generation: {error}"))?;
    let matching = entries
        .iter()
        .filter(|entry| entry.job_id == request.job_id && entry.generation == request.generation)
        .collect::<Vec<_>>();
    if matching.len() != 1 {
        return Err("StorageCorrupt: resumed generation checkpoint is missing or ambiguous".into());
    }
    let entry = matching[0];
    if entry.source_sha256 != source_sha
        || entry.source_path.as_deref() != Some(request.source_path.as_str())
        || entry.strategy != request.strategy
    {
        return Err("SourceChanged: resumed generation slot belongs to another identity".into());
    }
    verify_pending_identity(request, &source_sha, directory)
}

fn verify_pending_identity(
    request: &ImportRequest,
    source_sha: &str,
    directory: &Path,
) -> Result<(), String> {
    let pending: PendingRecord =
        serde_json::from_slice(&fs::read(directory.join("pending.json")).map_err(|error| {
            format!("StorageUnavailable: read resumed checkpoint identity: {error}")
        })?)
        .map_err(|error| format!("StorageCorrupt: resumed checkpoint identity: {error}"))?;
    if pending.job_id != request.job_id
        || pending.generation != request.generation
        || pending.source_sha256 != source_sha
        || pending.source_path != request.source_path
        || Some(pending.source_samples) != request.source_samples
        || pending.model_path != request.model_path
        || pending.model_sha256 != hex(&request.model_sha256)
        || pending.strategy != request.strategy
    {
        return Err("SourceChanged: resumed checkpoint identity does not match the request".into());
    }
    Ok(())
}

pub(super) fn remove_new_reservation_without_generation(
    destination: &Path,
    request: &ImportRequest,
    reservation_preexisted: bool,
) -> Result<(), String> {
    if reservation_preexisted {
        return Ok(());
    }
    let generation = generation_path(destination, request.job_id, request.generation);
    match fs::symlink_metadata(&generation) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: verify resumed generation before reservation rollback: {error}"
            ));
        }
    }
    let path = publication_reservation_path(destination, request.job_id, request.generation);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: inspect newly created publication reservation: {error}"
            ));
        }
    };
    let intent: PublicationIntent = serde_json::from_slice(&bytes)
        .map_err(|error| format!("StorageCorrupt: new publication reservation: {error}"))?;
    let expected_operation =
        if request.strategy == whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1 {
            format!("{:032x}-{}", request.job_id.0, request.generation.get())
        } else {
            format!(
                "{}-{:032x}-{}",
                request.strategy.stable_id(),
                request.job_id.0,
                request.generation.get()
            )
        };
    let expected_sha = request
        .source_sha256
        .map(|digest| hex(&digest))
        .ok_or_else(|| "SourceChanged: resumed source identity is absent".to_owned())?;
    if intent.operation_id != expected_operation
        || intent.source_sha256 != expected_sha
        || Some(intent.source_samples) != request.source_samples
    {
        return Err("StorageConflict: new reservation identity cannot be attributed".into());
    }
    fs::remove_file(path).map_err(|error| {
        format!("StorageUnavailable: remove uncommitted resume reservation: {error}")
    })
}

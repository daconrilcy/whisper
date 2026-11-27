use super::super::*;

pub(in crate::worker_ipc) fn register_live_audio_admission(
    registry_root: &Path,
    request: &LiveRequest,
    audio_path: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    #[cfg(windows)]
    let (file_identity, source_sha256) = {
        let mut file = crate::windows_file_identity::VerifiedFile::open(audio_path, false)?;
        let actual_sha256 = file.sha256()?;
        if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
            return Err(
                "SourceProvenanceConflict: live audio differs from its verified manifest".into(),
            );
        }
        let identity = &file.identity;
        let identity = format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
        (Some(identity), actual_sha256)
    };
    #[cfg(not(windows))]
    let (file_identity, source_sha256) = {
        let _ = (audio_path, expected_sha256);
        return Err("SourceProvenanceUnavailable: live audio identity requires Windows".into());
    };
    let created_unix_ms = std::fs::metadata(audio_path)
        .ok()
        .and_then(|metadata| metadata.created().ok())
        .and_then(|created| created.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis());
    crate::source_provenance::register_admission(
        registry_root,
        crate::source_provenance::SourceAdmission {
            file_identity,
            source_file_sha256: Some(source_sha256.clone()),
            created_unix_ms,
            creation_after_activation_candidate: false,
            source_path: audio_path.to_string_lossy().into_owned(),
            source_sha256,
            destination: request.destination.clone(),
            job_id: request.job_id,
            generation: request.generation,
        },
    )
}

pub(in crate::worker_ipc) fn register_unified_capture_admission(
    registry_root: &Path,
    request: &ImportRequest,
) -> Result<(), String> {
    register_unified_capture_admission_with_outcome(registry_root, request).map(|_| ())
}

pub(in crate::worker_ipc) fn register_unified_capture_admission_with_outcome(
    registry_root: &Path,
    request: &ImportRequest,
) -> Result<bool, String> {
    let source_path = Path::new(&request.source_path);
    let source_file_sha256 =
        crate::archive::ArchiveStore::verify_segmented_capture_source(request)?;
    #[cfg(windows)]
    let file_identity = {
        let identity = crate::windows_file_identity::inspect(source_path, false)?;
        format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        )
    };
    #[cfg(not(windows))]
    let file_identity =
        return Err("SourceProvenanceUnavailable: unified capture identity requires Windows".into());
    let created_unix_ms = std::fs::metadata(source_path)
        .ok()
        .and_then(|metadata| metadata.created().ok())
        .and_then(|created| created.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis());
    let source_sha256 = request
        .source_sha256
        .ok_or_else(|| "SourceProvenanceConflict: capture stream digest is absent".to_owned())?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let source_file_sha256 = source_file_sha256
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    crate::source_provenance::register_admission_with_outcome(
        registry_root,
        crate::source_provenance::SourceAdmission {
            file_identity: Some(file_identity),
            source_file_sha256: Some(source_file_sha256),
            created_unix_ms,
            creation_after_activation_candidate: false,
            source_path: request.source_path.clone(),
            source_sha256,
            destination: request.destination.clone(),
            job_id: request.job_id,
            generation: request.generation,
        },
    )
}

pub(in crate::worker_ipc) fn register_resumed_unified_capture_admission(
    registry_root: &Path,
    previous: &ImportRequest,
    resumed: &ImportRequest,
) -> Result<Option<bool>, String> {
    if previous.strategy != whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
        || !Path::new(&previous.source_path)
            .components()
            .any(|component| component.as_os_str() == "parakeet-unified")
    {
        return Ok(None);
    }
    if previous.job_id != resumed.job_id
        || previous.generation.next() != Some(resumed.generation)
        || previous.destination != resumed.destination
        || previous.source_path != resumed.source_path
        || previous.source_sha256 != resumed.source_sha256
        || previous.source_samples != resumed.source_samples
        || previous.strategy != resumed.strategy
    {
        return Err("SourceProvenanceConflict: resumed capture changed its source identity".into());
    }
    let expected_stream = previous
        .source_sha256
        .ok_or_else(|| "SourceProvenanceUnavailable: capture stream digest is absent".to_owned())?;
    let expected_stream = expected_stream
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let previous_admission = crate::source_provenance::admission_for_treatment(
        registry_root,
        &previous.destination,
        previous.job_id,
        previous.generation,
        &expected_stream,
    )?
    .ok_or_else(|| {
        "SourceProvenanceUnavailable: prior unified capture admission is missing".to_owned()
    })?;
    if previous_admission.source_file_sha256.is_none() {
        return Err(
            "SourceProvenanceUnavailable: prior capture does not separate stream and WAV digests"
                .into(),
        );
    }
    register_unified_capture_admission_with_outcome(registry_root, resumed).map(Some)
}

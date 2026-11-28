use super::{
    ArchiveStore, ImportRequest, Path, PendingRecord, SegmentRecord, WorkerSegment,
    generation_path, hex, read_import_vad_windows_mode, validate_pending,
    validate_unified_resume_prefix, visit_segments_read_only,
};

pub(super) fn copy_unified_resume_prefix(
    archive: &mut ArchiveStore,
    request: &ImportRequest,
    source_journal: &Path,
    confirmed_segments: u64,
) -> Result<(), String> {
    let target_journal = Path::new(&request.destination)
        .join("transcriptions")
        .join(format!("{:032x}", request.job_id.0))
        .join(request.generation.get().to_string())
        .join("segments.jsonl");
    let mut target = Vec::new();
    visit_segments_read_only(&target_journal, |_, record| {
        target.push(record);
        Ok(())
    })?;
    if target.len() as u64 > confirmed_segments {
        return Err("StorageCorrupt: resumed generation prefix exceeds confirmation".into());
    }
    let missing = read_missing_confirmed_prefix(source_journal, confirmed_segments, &target)?;
    for record in missing {
        archive.persist_segment(&WorkerSegment {
            job_id: request.job_id,
            generation: request.generation,
            instance_id: 0,
            segment_id: whisper_core::SegmentId(record.sequence),
            range: record.range,
            text: record.text,
        })?;
    }
    Ok(())
}

pub(super) fn verify_resumed_prefix(
    previous: &ImportRequest,
    resumed: &ImportRequest,
    require_complete_prefix: bool,
) -> Result<(), String> {
    if previous.strategy != resumed.strategy
        || previous.source_path != resumed.source_path
        || previous.source_sha256 != resumed.source_sha256
        || previous.source_samples != resumed.source_samples
        || previous.model_path != resumed.model_path
        || previous.model_sha256 != resumed.model_sha256
    {
        return Err("SourceChanged: resumed checkpoint does not match the previous request".into());
    }
    let (previous_prefix, expected_coverage) = load_confirmed_previous_prefix(previous)?;
    let resumed_directory = checked_generation_directory(resumed)?;
    let resumed_pending = read_generation_pending(resumed, &resumed_directory)?;
    let resumed_segments = read_verified_segments(
        &resumed_directory.join("segments.jsonl"),
        resumed_pending.source_samples,
    )?;
    if resumed_segments.len() > previous_prefix.len()
        || resumed_segments.as_slice() != &previous_prefix[..resumed_segments.len()]
        || (require_complete_prefix && resumed_segments.len() != previous_prefix.len())
    {
        return Err(
            "StorageCorrupt: resumed journal is divergent or its confirmed prefix is incomplete"
                .into(),
        );
    }
    verify_resumed_document(
        resumed,
        &resumed_directory,
        &resumed_segments,
        expected_coverage,
        require_complete_prefix,
    )
}

pub(super) fn verify_previous_checkpoint(previous: &ImportRequest) -> Result<(), String> {
    load_confirmed_previous_prefix(previous).map(|_| ())
}

fn load_confirmed_previous_prefix(
    previous: &ImportRequest,
) -> Result<
    (
        Vec<SegmentRecord>,
        Option<crate::parakeet_document::ResumeCoverageCheckpoint>,
    ),
    String,
> {
    let previous_directory = checked_generation_directory(previous)?;
    let previous_pending = read_generation_pending(previous, &previous_directory)?;
    let previous_segments = read_verified_segments(
        &previous_directory.join("segments.jsonl"),
        previous_pending.source_samples,
    )?;
    let (confirmed, coverage) = confirmed_prefix_count(
        previous,
        &previous_directory,
        &previous_pending,
        &previous_segments,
    )?;
    let prefix = previous_segments
        .get(..confirmed)
        .map(<[SegmentRecord]>::to_vec)
        .ok_or_else(|| "StorageCorrupt: confirmed source prefix is incomplete".to_owned())?;
    Ok((prefix, coverage))
}

fn checked_generation_directory(request: &ImportRequest) -> Result<std::path::PathBuf, String> {
    let destination = Path::new(&request.destination);
    let directory = generation_path(destination, request.job_id, request.generation);
    let metadata = std::fs::symlink_metadata(&directory)
        .map_err(|error| format!("StorageUnavailable: inspect resume generation: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("StorageCorrupt: resume generation is not a verified directory".into());
    }
    let expected = generation_path(
        &destination
            .canonicalize()
            .map_err(|error| format!("StorageUnavailable: resolve resume destination: {error}"))?,
        request.job_id,
        request.generation,
    );
    if directory
        .canonicalize()
        .map_err(|error| format!("StorageUnavailable: resolve resume generation: {error}"))?
        != expected
    {
        return Err("StorageCorrupt: resume generation resolves through a reparse path".into());
    }
    Ok(directory)
}

fn read_generation_pending(
    request: &ImportRequest,
    directory: &Path,
) -> Result<PendingRecord, String> {
    let pending: PendingRecord = serde_json::from_slice(
        &std::fs::read(directory.join("pending.json"))
            .map_err(|error| format!("StorageUnavailable: read resume checkpoint: {error}"))?,
    )
    .map_err(|error| format!("StorageCorrupt: resume checkpoint: {error}"))?;
    validate_pending(&pending, request.job_id, request.generation.get())?;
    if pending.source_path != request.source_path
        || Some(pending.source_sha256.as_str())
            != request.source_sha256.map(|sha| hex(&sha)).as_deref()
        || Some(pending.source_samples) != request.source_samples
        || pending.model_path != request.model_path
        || pending.model_sha256 != hex(&request.model_sha256)
        || pending.strategy != request.strategy
    {
        return Err("SourceChanged: resume checkpoint identity changed".into());
    }
    Ok(pending)
}

fn read_verified_segments(path: &Path, source_samples: u64) -> Result<Vec<SegmentRecord>, String> {
    let mut segments = Vec::new();
    visit_segments_read_only(path, |index, segment| {
        if segment.sequence != index as u64 + 1
            || segment.range.sample_rate_hz != 16_000
            || segment.range.start_sample >= segment.range.end_sample
            || segment.range.end_sample > source_samples
            || segment.text.trim().is_empty()
            || segments.last().is_some_and(|previous: &SegmentRecord| {
                segment.range.start_sample < previous.range.end_sample
            })
        {
            return Err(
                "StorageCorrupt: resume segment journal is not a valid ordered prefix".into(),
            );
        }
        segments.push(segment);
        Ok(())
    })?;
    Ok(segments)
}

fn confirmed_prefix_count(
    previous: &ImportRequest,
    directory: &Path,
    pending: &PendingRecord,
    segments: &[SegmentRecord],
) -> Result<
    (
        usize,
        Option<crate::parakeet_document::ResumeCoverageCheckpoint>,
    ),
    String,
> {
    if previous.strategy == whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
    {
        let document = directory.join("parakeet-unified").join("document");
        let checkpoint = crate::parakeet_document::ParakeetDocumentStore::latest_resume_checkpoint(
            &document,
            previous.job_id,
            previous.generation,
            pending.source_samples,
            segments.len() as u64,
        )?
        .unwrap_or(crate::parakeet_document::ResumeCoverageCheckpoint {
            window_sequence: 0,
            covered_samples: 0,
            confirmed_segments: 0,
        });
        validate_unified_resume_prefix(
            &directory.join("segments.jsonl"),
            &document,
            previous.job_id,
            previous.generation,
            pending.source_samples,
            checkpoint,
        )?;
        let confirmed = usize::try_from(checkpoint.confirmed_segments)
            .map_err(|_| "StorageCorrupt: resume prefix exceeds address space".to_owned())?;
        return Ok((confirmed, Some(checkpoint)));
    }
    if pending
        .qualification
        .as_ref()
        .is_some_and(|key| key.is_parakeet_vad_test())
    {
        return Ok((
            read_import_vad_windows_mode(directory, pending, true)?
                .last()
                .map_or(0, |window| window.last_segment_sequence as usize),
            None,
        ));
    }
    Ok((segments.len(), None))
}

fn verify_resumed_document(
    resumed: &ImportRequest,
    directory: &Path,
    segments: &[SegmentRecord],
    expected_coverage: Option<crate::parakeet_document::ResumeCoverageCheckpoint>,
    require_complete_prefix: bool,
) -> Result<(), String> {
    if resumed.strategy != whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1 {
        return Ok(());
    }
    let document = directory.join("parakeet-unified").join("document");
    if !document.exists() {
        return if require_complete_prefix
            && expected_coverage.is_some_and(|value| {
                value.confirmed_segments > 0
                    || value.covered_samples > 0
                    || value.window_sequence > 0
            }) {
            Err("StorageCorrupt: resumed document prefix is absent".into())
        } else {
            Ok(())
        };
    }
    let checkpoint = crate::parakeet_document::ParakeetDocumentStore::latest_resume_checkpoint(
        &document,
        resumed.job_id,
        resumed.generation,
        resumed.source_samples.unwrap_or(0),
        segments.len() as u64,
    )?;
    let Some(checkpoint) = checkpoint else {
        return Err("StorageCorrupt: resumed document has no confirmed checkpoint".into());
    };
    if expected_coverage.is_some_and(|expected| checkpoint != expected) {
        return Err("StorageCorrupt: resumed document lost the confirmed source prefix".into());
    }
    validate_unified_resume_prefix(
        &directory.join("segments.jsonl"),
        &document,
        resumed.job_id,
        resumed.generation,
        resumed.source_samples.unwrap_or(0),
        checkpoint,
    )?;
    Ok(())
}

fn read_missing_confirmed_prefix(
    source_journal: &Path,
    confirmed_segments: u64,
    target: &[SegmentRecord],
) -> Result<Vec<SegmentRecord>, String> {
    let mut observed = 0_u64;
    let mut missing = Vec::new();
    visit_segments_read_only(source_journal, |index, record| {
        let sequence = u64::try_from(index)
            .ok()
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| "StorageCorrupt: resume sequence overflow".to_owned())?;
        if sequence > confirmed_segments {
            return Ok(());
        }
        if record.sequence != sequence {
            return Err("StorageCorrupt: resumed prefix sequence changed".into());
        }
        if let Some(existing) = target.get(index)
            && existing != &record
        {
            return Err("StorageCorrupt: resumed generation contains a divergent prefix".into());
        }
        if index >= target.len() {
            missing.push(record);
        }
        observed = sequence;
        Ok(())
    })?;
    if observed != confirmed_segments {
        return Err("StorageCorrupt: confirmed resume prefix is incomplete".into());
    }
    Ok(missing)
}

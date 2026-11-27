use super::*;

pub(super) fn decode_import_source_to_parts(
    request: &ImportRequest,
    output: &mut crate::parakeet_audio::PcmPartWriter,
) -> Result<u64, String> {
    if !crate::archive::ArchiveStore::is_segmented_capture_source(request)? {
        return crate::parakeet_audio::decode_file_to_parts(&request.source_path, output);
    }
    let source = crate::parakeet_audio::PcmPartStore::open(&request.source_path);
    let total_samples = source
        .total_samples()
        .map_err(|error| format!("AudioSource: {error}"))?;
    if Some(total_samples) != request.source_samples {
        return Err("SourceProvenanceConflict: capture length differs from admission".into());
    }
    let mut start = 0_u64;
    while start < total_samples {
        let end = start.saturating_add(64_000).min(total_samples);
        let samples = source
            .read_window(start..end)
            .map_err(|error| format!("AudioSource: {error}"))?;
        output
            .append(&samples)
            .map_err(|error| format!("AudioSource: {error}"))?;
        start = end;
    }
    crate::archive::ArchiveStore::verify_segmented_capture_source(request)?;
    Ok(total_samples)
}

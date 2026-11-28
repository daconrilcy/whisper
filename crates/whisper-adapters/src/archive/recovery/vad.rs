use super::live::read_bounded_jsonl;
use super::{ImportVadWindowPayload, Path, PendingRecord, scan_segment_records};
use crate::archive::{ImportVadWindowRecord, Sha256};
use sha2::Digest;

pub(super) fn read_import_vad_windows_mode(
    directory: &Path,
    pending: &PendingRecord,
    read_only: bool,
) -> Result<Vec<ImportVadWindowPayload>, String> {
    let Some(qualification) = pending
        .qualification
        .as_ref()
        .filter(|key| key.is_parakeet_vad_test())
    else {
        if directory.join("vad-windows.jsonl").exists() {
            return Err("StorageCorrupt: VAD checkpoint exists without an import-vad key".into());
        }
        return Ok(Vec::new());
    };
    let path = directory.join("vad-windows.jsonl");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let entries = read_bounded_jsonl::<ImportVadWindowRecord>(&path)?;
    let segments = scan_segment_records(&directory.join("segments.jsonl"), read_only)?;
    let mut output = Vec::with_capacity(entries.len());
    let mut previous_end = 0_u64;
    let mut previous_segment_sequence = 0_u64;
    for (index, entry) in entries.into_iter().enumerate() {
        let canonical = serde_json::to_vec(&entry.payload).map_err(|error| error.to_string())?;
        let expected_hash = format!("{:x}", Sha256::digest(canonical));
        let payload = entry.payload;
        if entry.sha256 != expected_hash
            || payload.version != 1
            || payload.job_id != pending.job_id
            || payload.generation != pending.generation
            || payload.sequence != index as u64 + 1
            || payload.central_start_sample != previous_end
            || payload.central_start_sample >= payload.central_end_sample
            || payload.central_end_sample > pending.source_samples
            || payload.native_start_sample > payload.central_start_sample
            || payload.native_end_sample < payload.central_end_sample
            || payload.native_end_sample - payload.native_start_sample
                > whisper_core::parakeet_windows::MAX_NATIVE_SAMPLES
            || payload.last_segment_sequence < previous_segment_sequence
            || payload.last_segment_sequence > segments.len() as u64
            || payload.qualification != *qualification
        {
            return Err("StorageCorrupt: import-vad checkpoint identity/range is invalid".into());
        }
        let owned_segments = segments
            .get(previous_segment_sequence as usize..payload.last_segment_sequence as usize)
            .ok_or_else(|| {
                "StorageCorrupt: VAD window references missing transcript segments".to_owned()
            })?;
        if owned_segments.iter().any(|segment| {
            let center = segment.range.start_sample
                + (segment.range.end_sample - segment.range.start_sample) / 2;
            center < payload.central_start_sample || center >= payload.central_end_sample
        }) {
            return Err("StorageCorrupt: transcript segment belongs to another VAD window".into());
        }
        previous_end = payload.central_end_sample;
        previous_segment_sequence = payload.last_segment_sequence;
        output.push(payload);
    }
    Ok(output)
}

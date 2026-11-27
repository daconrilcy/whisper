use super::{
    ArchiveStore, CapturedPartReference, CapturedSourceManifest, Digest, File, ImportRequest, Path,
    Read, Sha256, fs,
};
use symphonia::core::audio::Channels;
use symphonia::core::codecs::CODEC_TYPE_MP3;
use symphonia::core::{
    formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

impl ArchiveStore {
    /// Captures the source identity at durable queue admission without creating an archive.
    pub fn identify_source(request: &mut ImportRequest) -> Result<(), String> {
        let source = Path::new(&request.source_path);
        if !source.is_file() {
            return Err("SourceMissing: selected audio source does not exist".into());
        }
        let source_sha = sha256_file(source)?;
        let source_samples = source_output_samples(source)?;
        if sha256_file(source)? != source_sha {
            return Err("SourceChanged: source changed while its identity was inspected".into());
        }
        request.source_sha256 = Some(source_sha);
        request.source_samples = Some(source_samples);
        Ok(())
    }

    /// Verifies a microphone capture's logical part-stream identity separately
    /// from the bytes and file identity of its first WAV part.
    pub(crate) fn verify_segmented_capture_source(
        request: &ImportRequest,
    ) -> Result<[u8; 32], String> {
        if request.strategy
            != whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
        {
            return Err("SourceProvenanceConflict: expected a segmented capture request".into());
        }
        let expected_sha = request.source_sha256.ok_or_else(|| {
            "SourceProvenanceConflict: capture stream digest is absent".to_owned()
        })?;
        let expected_samples = request
            .source_samples
            .ok_or_else(|| "SourceProvenanceConflict: capture sample count is absent".to_owned())?;
        Self::verify_segmented_capture_files(
            Path::new(&request.source_path),
            &hex(&expected_sha),
            expected_samples,
        )
    }

    pub(crate) fn is_segmented_capture_source(request: &ImportRequest) -> Result<bool, String> {
        let source_path = Path::new(&request.source_path);
        let is_unified_capture = request.strategy
            == whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
            && source_path
                .file_name()
                .is_some_and(|name| name == "source.wav")
            && source_path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "parakeet-unified");
        if !is_unified_capture {
            return Ok(false);
        }
        Self::verify_segmented_capture_source(request)?;
        Ok(true)
    }

    pub(crate) fn verify_segmented_capture_files(
        source_path: &Path,
        expected_stream_sha256: &str,
        expected_samples: u64,
    ) -> Result<[u8; 32], String> {
        let generation_directory =
            source_path.parent().and_then(Path::parent).ok_or_else(|| {
                "SourceProvenanceConflict: capture source is outside its archive".to_owned()
            })?;
        let manifest_path = generation_directory.join("captured-source-parts.json");
        let stored: CapturedSourceManifest =
            serde_json::from_slice(&fs::read(&manifest_path).map_err(|error| {
                format!("SourceProvenanceUnavailable: capture manifest: {error}")
            })?)
            .map_err(|error| format!("SourceProvenanceConflict: capture manifest: {error}"))?;
        let source = crate::parakeet_audio::PcmPartStore::open(source_path);
        let (stream_sha, samples, verified) = segmented_pcm_manifest(&source)?;
        if expected_stream_sha256.len() != 64
            || !expected_stream_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("SourceProvenanceConflict: invalid capture stream digest".into());
        }
        let expected_sha: [u8; 32] = (0..32)
            .map(|index| {
                u8::from_str_radix(&expected_stream_sha256[index * 2..index * 2 + 2], 16).map_err(
                    |error| format!("SourceProvenanceConflict: invalid stream digest: {error}"),
                )
            })
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .map_err(|_| "SourceProvenanceConflict: invalid capture stream digest".to_owned())?;
        if stored.version != 1
            || stored.source_sha256 != hex(&expected_sha)
            || stream_sha != expected_sha
            || expected_samples != samples
            || stored.source_samples != samples
            || stored.index_sha256 != verified.index_sha256
            || !captured_parts_match(&stored.parts, &verified.parts)
            || !same_canonical_file(
                Path::new(&stored.index_path),
                Path::new(&verified.index_path),
            )
        {
            return Err("SourceProvenanceConflict: captured PCM part stream changed".into());
        }
        sha256_file(source_path)
    }
}

fn captured_parts_match(
    stored: &[CapturedPartReference],
    verified: &[CapturedPartReference],
) -> bool {
    stored.len() == verified.len()
        && stored.iter().zip(verified).all(|(stored, verified)| {
            stored.number == verified.number
                && stored.start_sample == verified.start_sample
                && stored.end_sample == verified.end_sample
                && stored.sha256.eq_ignore_ascii_case(&verified.sha256)
                && stored.bytes == verified.bytes
                && same_canonical_file(Path::new(&stored.path), Path::new(&verified.path))
        })
}

fn same_canonical_file(left: &Path, right: &Path) -> bool {
    matches!((left.canonicalize(), right.canonicalize()), (Ok(left), Ok(right)) if left == right)
}

pub(super) fn segmented_pcm_manifest(
    source: &crate::parakeet_audio::PcmPartStore,
) -> Result<([u8; 32], u64, CapturedSourceManifest), String> {
    let total_samples = source
        .total_samples()
        .map_err(|error| format!("AudioSource: {error}"))?;
    if total_samples == 0 {
        return Err("InvalidInput: captured PCM source is empty".into());
    }
    let index_path = source.base_path().with_extension("parts.idx");
    let index_before = fs::read(&index_path)
        .map_err(|error| format!("AudioSource: part index unavailable: {error}"))?;
    let mut digest = Sha256::new();
    digest.update(b"whisper-parakeet-pcm-parts-v1\0");
    digest.update(total_samples.to_le_bytes());
    digest.update((index_before.len() as u64).to_le_bytes());
    digest.update(&index_before);
    let mut parts = Vec::new();
    let mut offset = 0_u64;
    let mut covered = 0_u64;
    loop {
        let page = source
            .read_page(offset, 512)
            .map_err(|error| format!("AudioSource: part index: {error}"))?;
        if page.is_empty() {
            break;
        }
        for part in &page {
            if part.start_sample != covered || part.end_sample < part.start_sample {
                return Err("AudioSource: captured part index is not contiguous".into());
            }
            let expected_bytes = part
                .end_sample
                .saturating_sub(part.start_sample)
                .checked_mul(2)
                .and_then(|bytes| bytes.checked_add(44))
                .ok_or_else(|| "AudioSource: part byte count overflow".to_owned())?;
            let metadata = fs::metadata(&part.path).map_err(|error| {
                format!("AudioSource: part {} unavailable: {error}", part.number)
            })?;
            if metadata.len() != expected_bytes {
                return Err(format!(
                    "AudioSource: captured part {} has an invalid length",
                    part.number
                ));
            }
            digest.update(part.number.to_le_bytes());
            digest.update(part.start_sample.to_le_bytes());
            digest.update(part.end_sample.to_le_bytes());
            digest.update(metadata.len().to_le_bytes());
            let part_sha = sha256_file(&part.path)?;
            digest.update(part_sha);
            parts.push(CapturedPartReference {
                number: part.number,
                start_sample: part.start_sample,
                end_sample: part.end_sample,
                path: part.path.to_string_lossy().into_owned(),
                sha256: hex(&part_sha),
                bytes: metadata.len(),
            });
            covered = part.end_sample;
        }
        offset = offset
            .checked_add(page.len() as u64)
            .ok_or_else(|| "AudioSource: part index page overflow".to_owned())?;
    }
    if covered != total_samples
        || fs::read(&index_path).ok().as_deref() != Some(index_before.as_slice())
    {
        return Err(
            "SourceChanged: captured PCM parts changed while their identity was computed".into(),
        );
    }
    let identity: [u8; 32] = digest.finalize().into();
    let manifest = CapturedSourceManifest {
        version: 1,
        source_sha256: hex(&identity),
        source_samples: total_samples,
        index_path: index_path.to_string_lossy().into_owned(),
        index_sha256: hex(&Sha256::digest(&index_before)),
        parts,
    };
    Ok((identity, total_samples, manifest))
}

pub fn sha256_file(path: &Path) -> Result<[u8; 32], String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    let digest: [u8; 32] = hash.finalize().into();
    Ok(digest)
}

pub(crate) fn source_output_samples(path: &Path) -> Result<u64, String> {
    source_output_samples_inner(path)
}

fn source_output_samples_inner(path: &Path) -> Result<u64, String> {
    let file = File::open(path).map_err(|e| format!("SourceMissing: {e}"))?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let hint = Hint::new();
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            source,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("UnsupportedFormat: audio probe failed: {e}"))?;
    let track = probed
        .format
        .default_track()
        .ok_or_else(|| "UnsupportedFormat: audio has no track".to_owned())?;
    if track.codec_params.codec == CODEC_TYPE_MP3
        && (track.codec_params.channels.is_none()
            || track.codec_params.sample_rate.is_none()
            || track.codec_params.n_frames.is_none())
    {
        return Err("UnsupportedFormat: MP3 profile or duration metadata is incomplete".into());
    }
    if track.codec_params.codec == CODEC_TYPE_MP3 {
        let sample_rate = track.codec_params.sample_rate.unwrap_or_default();
        let channels = track.codec_params.channels;
        let stereo = Channels::FRONT_LEFT | Channels::FRONT_RIGHT;
        let supported_layout = channels == Some(Channels::FRONT_LEFT) || channels == Some(stereo);
        if !matches!(
            sample_rate,
            8_000 | 11_025 | 12_000 | 16_000 | 22_050 | 24_000 | 32_000 | 44_100 | 48_000
        ) || !supported_layout
        {
            return Err(
                "UnsupportedFormat: MP3 sample rate or channel layout is outside Q-07".into(),
            );
        }
    }
    let frames = track
        .codec_params
        .n_frames
        .ok_or_else(|| "UnsupportedFormat: audio duration is unavailable".to_owned())?;
    let input_rate = u64::from(
        track
            .codec_params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| "UnsupportedFormat: audio sample rate is unavailable".to_owned())?,
    );
    if frames == 0 {
        return Err("UnsupportedFormat: audio contains no samples".into());
    }
    frames
        .saturating_sub(1)
        .checked_mul(16_000)
        .map(|scaled| scaled / input_rate + 1)
        .ok_or_else(|| "UnsupportedFormat: audio duration exceeds supported range".into())
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

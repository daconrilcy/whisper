use super::super::super::{
    ArchiveStore, CapturedPartReference, CapturedSourceManifest, PendingRecord,
};
use super::*;
use std::collections::HashSet;
use std::path::PathBuf;

pub(super) struct SegmentedSourceProof {
    pub(super) objects: Vec<CleanupObject>,
    pub(super) directory_owned: bool,
}

pub(super) fn capture_segmented_source_objects(
    root: &Path,
    generation_directory: &Path,
    candidate: &PublishedImport,
    complete: &CompleteRecord,
) -> Result<Option<SegmentedSourceProof>, String> {
    let source_directory = generation_directory.join("parakeet-unified");
    match fs::symlink_metadata(&source_directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!("CleanupUnverified: capture directory: {error}"));
        }
        Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
            return Err("CleanupUnverified: capture directory type is invalid".into());
        }
        Ok(_) => {}
    }
    if source_directory.canonicalize().ok().as_deref() != Some(source_directory.as_path()) {
        return Err("CleanupUnverified: capture directory was redirected".into());
    }
    let manifest_path = generation_directory.join("captured-source-parts.json");
    let stored = match fs::symlink_metadata(&manifest_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            load_and_verify_manifest(generation_directory, &source_directory, candidate, complete)?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            load_indexed_workspace(generation_directory, &source_directory, candidate, complete)?
        }
        Ok(_) => return Err("CleanupUnverified: capture manifest type is invalid".into()),
        Err(error) => return Err(format!("CleanupUnverified: capture manifest: {error}")),
    };
    let pending: PendingRecord = serde_json::from_slice(
        &fs::read(generation_directory.join("pending.json"))
            .map_err(|error| format!("CleanupUnverified: workspace pending record: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: workspace pending record: {error}"))?;
    super::incomplete::verify_checkpoint_segments(generation_directory, &pending)?;
    let mut expected_names = HashSet::new();
    let index_path = Path::new(&stored.index_path);
    require_child_path(&source_directory, index_path)?;
    expected_names.insert(
        index_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    );
    for part in &stored.parts {
        let path = Path::new(&part.path);
        require_child_path(&source_directory, path)?;
        expected_names.insert(path.file_name().unwrap().to_string_lossy().into_owned());
    }
    if !expected_names.contains("source.wav") {
        return Err("CleanupUnverified: captured source manifest omits the first WAV".into());
    }
    let (mut objects, actual_names) = capture_part_directory_objects(
        root,
        &source_directory,
        index_path,
        &stored,
        &expected_names,
    )?;
    let (document_objects, document_owned) =
        capture_workspace_document_objects(root, &source_directory)?;
    objects.extend(document_objects);
    let directory_owned = actual_names == expected_names && document_owned;
    objects.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(Some(SegmentedSourceProof {
        objects,
        directory_owned,
    }))
}

fn load_indexed_workspace(
    generation_directory: &Path,
    source_directory: &Path,
    candidate: &PublishedImport,
    complete: &CompleteRecord,
) -> Result<CapturedSourceManifest, String> {
    let archive_root = generation_directory
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .ok_or_else(|| "CleanupUnverified: generation has no archive root".to_owned())?;
    let files = ArchiveStore::published_unified_files(
        archive_root,
        candidate.job_id,
        candidate.generation,
    )?;
    let source_path = Path::new(&files.wav_path);
    let canonical_source = source_path
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: published workspace audio: {error}"))?;
    let canonical_expected = source_directory
        .join("source.wav")
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: workspace source audio: {error}"))?;
    if canonical_source != canonical_expected {
        return Err("CleanupUnverified: published workspace audio path differs".into());
    }
    let pending: PendingRecord = serde_json::from_slice(
        &fs::read(generation_directory.join("pending.json"))
            .map_err(|error| format!("CleanupUnverified: workspace pending record: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: workspace pending record: {error}"))?;
    if pending.job_id != candidate.job_id
        || pending.generation != candidate.generation
        || pending.strategy
            != whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
        || pending.source_sha256 != candidate.source_sha256
        || complete.job_id != candidate.job_id
        || complete.generation != candidate.generation
        || complete.source_sha256 != candidate.source_sha256
    {
        return Err("CleanupUnverified: indexed workspace differs from its publication".into());
    }
    verify_prior_capture_workspace_link(
        Path::new(&pending.source_path),
        source_path,
        &pending.source_sha256,
        pending.source_samples,
    )?;
    let (index_path, index_sha256, parts) = load_indexed_workspace_parts(
        archive_root,
        source_directory,
        source_path,
        candidate,
        pending.source_samples,
    )?;
    Ok(CapturedSourceManifest {
        version: 1,
        source_sha256: candidate.source_sha256.clone(),
        source_samples: pending.source_samples,
        index_path: index_path.to_string_lossy().into_owned(),
        index_sha256,
        parts,
    })
}

fn load_indexed_workspace_parts(
    archive_root: &Path,
    source_directory: &Path,
    source_path: &Path,
    candidate: &PublishedImport,
    source_samples: u64,
) -> Result<(PathBuf, String, Vec<CapturedPartReference>), String> {
    let index_path = source_path.with_extension("parts.idx");
    let index_sha256 = hex(&sha256_file(&index_path)?);
    let mut offset = 0;
    let mut revision = 0;
    let mut expected_number = 1;
    let mut covered_samples = 0;
    let mut parts = Vec::new();
    loop {
        let page = ArchiveStore::read_unified_audio_parts_page(
            archive_root,
            candidate.job_id,
            candidate.generation,
            revision,
            offset,
            128,
        )?;
        revision = page.revision;
        if page.entries.is_empty() {
            return Err("CleanupUnverified: indexed workspace has no audio parts".into());
        }
        for part in page.entries {
            let path = PathBuf::from(&part.path);
            require_child_path(source_directory, &path)?;
            if part.number != expected_number
                || part.start_sample != covered_samples
                || part.end_sample <= part.start_sample
                || part.end_sample > source_samples
            {
                return Err("CleanupUnverified: indexed workspace ranges are invalid".into());
            }
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("CleanupUnverified: indexed audio part: {error}"))?;
            parts.push(CapturedPartReference {
                number: part.number,
                start_sample: part.start_sample,
                end_sample: part.end_sample,
                path: path.to_string_lossy().into_owned(),
                sha256: hex(&sha256_file(&path)?),
                bytes: metadata.len(),
            });
            expected_number += 1;
            covered_samples = part.end_sample;
        }
        match page.next_offset {
            Some(next) => offset = next,
            None => break,
        }
    }
    if covered_samples != source_samples
        || parts[0].path != source_path.to_string_lossy()
        || hex(&sha256_file(&index_path)?) != index_sha256
    {
        return Err("CleanupUnverified: indexed workspace does not cover its audio source".into());
    }
    Ok((index_path, index_sha256, parts))
}

fn verify_prior_capture_workspace_link(
    pending_source: &Path,
    workspace_source: &Path,
    source_sha256: &str,
    source_samples: u64,
) -> Result<(), String> {
    if pending_source
        .file_name()
        .is_none_or(|name| name != "source.wav")
        || pending_source
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|name| name != "parakeet-unified")
    {
        return Ok(());
    }
    let source_generation = pending_source
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| {
            "CleanupUnverified: prior capture path is outside a generation".to_owned()
        })?;
    let manifest = source_generation.join("captured-source-parts.json");
    if !manifest.is_file() {
        return Err("CleanupUnverified: prior capture manifest is absent".into());
    }
    ArchiveStore::verify_segmented_capture_files(pending_source, source_sha256, source_samples)?;
    let original = crate::parakeet_audio::PcmPartStore::open(pending_source);
    let workspace = crate::parakeet_audio::PcmPartStore::open(workspace_source);
    if original
        .total_samples()
        .map_err(|error| format!("CleanupUnverified: prior capture audio: {error:?}"))?
        != source_samples
        || workspace
            .total_samples()
            .map_err(|error| format!("CleanupUnverified: workspace audio: {error:?}"))?
            != source_samples
    {
        return Err("CleanupUnverified: resumed workspace sample count differs".into());
    }
    let mut start = 0;
    while start < source_samples {
        let end = start.saturating_add(64_000).min(source_samples);
        let original_samples = original
            .read_range(start..end)
            .map_err(|error| format!("CleanupUnverified: prior capture samples: {error:?}"))?;
        let workspace_samples = workspace
            .read_range(start..end)
            .map_err(|error| format!("CleanupUnverified: workspace samples: {error:?}"))?;
        if original_samples != workspace_samples {
            return Err("CleanupUnverified: resumed workspace differs from captured PCM".into());
        }
        start = end;
    }
    Ok(())
}

fn load_and_verify_manifest(
    generation_directory: &Path,
    source_directory: &Path,
    candidate: &PublishedImport,
    complete: &CompleteRecord,
) -> Result<CapturedSourceManifest, String> {
    let source_path = source_directory.join("source.wav");
    let manifest_path = generation_directory.join("captured-source-parts.json");
    let pending: PendingRecord = serde_json::from_slice(
        &fs::read(generation_directory.join("pending.json"))
            .map_err(|error| format!("CleanupUnverified: capture pending record: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: capture pending record: {error}"))?;
    let stored: CapturedSourceManifest = serde_json::from_slice(
        &fs::read(&manifest_path)
            .map_err(|error| format!("CleanupUnverified: capture part manifest: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: capture part manifest: {error}"))?;
    if !stored
        .source_sha256
        .eq_ignore_ascii_case(&candidate.source_sha256)
        || stored.source_samples == 0
        || complete.job_id != candidate.job_id
        || complete.generation != candidate.generation
        || !complete
            .source_sha256
            .eq_ignore_ascii_case(&candidate.source_sha256)
        || pending.job_id != candidate.job_id
        || pending.generation != candidate.generation
        || !pending
            .source_sha256
            .eq_ignore_ascii_case(&candidate.source_sha256)
        || pending.source_samples != stored.source_samples
        || !same_canonical_file(Path::new(&pending.source_path), &source_path)
    {
        return Err("CleanupUnverified: captured stream identity differs from publication".into());
    }
    ArchiveStore::verify_segmented_capture_files(
        &source_path,
        &candidate.source_sha256,
        pending.source_samples,
    )?;
    Ok(stored)
}

fn same_canonical_file(left: &Path, right: &Path) -> bool {
    matches!((left.canonicalize(), right.canonicalize()), (Ok(left), Ok(right)) if left == right)
}

fn capture_part_directory_objects(
    root: &Path,
    source_directory: &Path,
    index_path: &Path,
    stored: &CapturedSourceManifest,
    expected_names: &HashSet<String>,
) -> Result<(Vec<CleanupObject>, HashSet<String>), String> {
    let mut objects = Vec::new();
    let mut actual_names = HashSet::new();
    for entry in fs::read_dir(source_directory)
        .map_err(|error| format!("CleanupUnverified: list captured parts: {error}"))?
    {
        let entry = entry.map_err(|error| format!("CleanupUnverified: captured part: {error}"))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("CleanupUnverified: captured part type: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_symlink() {
            return Err(format!(
                "CleanupUnverified: capture symlink is not followed: {name}"
            ));
        }
        if file_type.is_dir() && name == "document" {
            continue;
        }
        actual_names.insert(name.clone());
        let owned = file_type.is_file() && expected_names.contains(&name);
        if owned {
            let expected_sha = if index_path
                .file_name()
                .is_some_and(|file_name| file_name.to_string_lossy() == name)
            {
                stored.index_sha256.as_str()
            } else {
                stored
                    .parts
                    .iter()
                    .find(|part| {
                        Path::new(&part.path)
                            .file_name()
                            .is_some_and(|part_name| part_name.to_string_lossy() == name)
                    })
                    .map(|part| part.sha256.as_str())
                    .ok_or_else(|| "CleanupUnverified: part proof disappeared".to_owned())?
            };
            if !hex(&sha256_file(&path)?).eq_ignore_ascii_case(expected_sha) {
                return Err(format!("CleanupUnverified: captured part changed: {name}"));
            }
        }
        objects.push(CleanupObject {
            relative_path: relative_to_root(root, &path)?,
            identity: identity_snapshot(crate::windows_file_identity::inspect(
                &path,
                file_type.is_dir(),
            )?)?,
            sha256: file_type
                .is_file()
                .then(|| sha256_file(&path).map(|sha| hex(&sha)))
                .transpose()?,
            owned,
            removal_intent: false,
            removed: false,
            error: (!owned).then(|| "élément capturé conservé : propriété non vérifiée".into()),
        });
    }
    Ok((objects, actual_names))
}

fn capture_workspace_document_objects(
    root: &Path,
    source_directory: &Path,
) -> Result<(Vec<CleanupObject>, bool), String> {
    use crate::windows_file_identity::inspect;

    let directory = source_directory.join("document");
    match fs::symlink_metadata(&directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("CleanupUnverified: document workspace type is invalid".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), true)),
        Err(error) => return Err(format!("CleanupUnverified: document workspace: {error}")),
    }
    let mut objects = Vec::new();
    let mut owned = true;
    for entry in fs::read_dir(&directory)
        .map_err(|error| format!("CleanupUnverified: list document workspace: {error}"))?
    {
        let entry = entry.map_err(|error| format!("CleanupUnverified: document entry: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("CleanupUnverified: document entry type: {error}"))?;
        if file_type.is_symlink() {
            return Err("CleanupUnverified: document workspace symlink is not followed".into());
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_owned = file_type.is_file()
            && matches!(
                name.as_str(),
                "document.idx"
                    | "document.jsonl"
                    | "coverage.jsonl"
                    | "document.final.json"
                    | "document.preview.json"
            );
        owned &= file_owned;
        objects.push(CleanupObject {
            relative_path: relative_to_root(root, &entry.path())?,
            identity: identity_snapshot(inspect(&entry.path(), file_type.is_dir())?)?,
            sha256: file_type
                .is_file()
                .then(|| sha256_file(&entry.path()).map(|sha| hex(&sha)))
                .transpose()?,
            owned: file_owned,
            removal_intent: false,
            removed: false,
            error: (!file_owned).then(|| "élément du document non attribué".into()),
        });
    }
    objects.push(CleanupObject {
        relative_path: relative_to_root(root, &directory)?,
        identity: identity_snapshot(inspect(&directory, true)?)?,
        sha256: None,
        owned,
        removal_intent: false,
        removed: false,
        error: (!owned).then(|| "dossier document contenant des éléments non attribués".into()),
    });
    Ok((objects, owned))
}

fn require_child_path(directory: &Path, candidate: &Path) -> Result<(), String> {
    let canonical_directory = directory
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: capture directory: {error}"))?;
    let canonical_candidate = candidate
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: captured file: {error}"))?;
    if canonical_candidate.parent() != Some(canonical_directory.as_path())
        || fs::symlink_metadata(candidate)
            .map_err(|error| format!("CleanupUnverified: captured file: {error}"))?
            .file_type()
            .is_symlink()
    {
        return Err("CleanupUnverified: captured path escapes its part directory".into());
    }
    Ok(())
}

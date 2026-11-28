use super::*;
use crate::archive::{
    ArchiveStore, CapturedSourceManifest, PendingRecord, generation_path, validate_pending,
};
use std::collections::HashMap;
use std::path::PathBuf;

pub(in crate::archive::cleanup) fn capture_incomplete_cascade_target(
    root: &Path,
    entry: &crate::archive::ArchiveEntry,
) -> Result<CleanupTarget, String> {
    use crate::windows_file_identity::inspect;

    if entry.complete || entry.publication_recovery || !valid_sha256(&entry.source_sha256) {
        return Err(
            "CleanupUnverified: checkpoint identity is not complete and attributable".into(),
        );
    }
    let source_path = Path::new(
        entry
            .source_path
            .as_deref()
            .ok_or_else(|| "CleanupUnverified: checkpoint source path is absent".to_owned())?,
    );
    let directory = generation_path(root, entry.job_id, entry.generation);
    verify_canonical_child(root, &directory)?;
    if directory.join("CURRENT").exists() || directory.join("manifest.json").exists() {
        return Err("CleanupUnverified: checkpoint has an incomplete publication marker".into());
    }
    let pending: PendingRecord = serde_json::from_slice(
        &fs::read(directory.join("pending.json"))
            .map_err(|error| format!("CleanupUnverified: checkpoint pending record: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: checkpoint pending record: {error}"))?;
    validate_pending(&pending, entry.job_id, entry.generation.get())?;
    if pending.source_path != entry.source_path.as_deref().unwrap_or_default()
        || !pending
            .source_sha256
            .eq_ignore_ascii_case(&entry.source_sha256)
    {
        return Err(
            "CleanupUnverified: checkpoint source identity differs from its archive row".into(),
        );
    }
    let segmented_capture = checkpoint_is_segmented_capture(&directory, source_path);
    verify_checkpoint_source(
        source_path,
        &pending,
        &entry.source_sha256,
        segmented_capture,
    )?;
    verify_checkpoint_segments(&directory, &pending)?;

    let mut owned_files = HashMap::from([
        (PathBuf::from("pending.json"), None),
        (PathBuf::from("segments.jsonl"), None),
    ]);
    if segmented_capture {
        add_segmented_capture_files(&directory, &entry.source_sha256, &mut owned_files)?;
    }
    if pending.strategy == whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1 {
        add_verified_document_files(&directory, &mut owned_files)?;
    }

    let mut ancestors = Vec::new();
    for path in [
        root.join("transcriptions"),
        directory.parent().unwrap().to_path_buf(),
    ] {
        capture_cleanup_ancestor(root, &path, &mut ancestors)?;
    }
    let mut objects = Vec::new();
    let directory_owned = capture_checkpoint_tree(
        root,
        &directory,
        &PathBuf::new(),
        &owned_files,
        &mut objects,
    )?;
    if !directory_owned {
        return Err("CleanupUnverified: checkpoint root contains unattributed files".into());
    }
    objects.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    objects.push(CleanupObject {
        relative_path: relative_to_root(root, &directory)?,
        identity: identity_snapshot(inspect(&directory, true)?)?,
        sha256: None,
        owned: true,
        removal_intent: false,
        removed: false,
        error: None,
    });
    Ok(CleanupTarget {
        treatment: TreatmentIdentity {
            destination: root.to_string_lossy().into_owned(),
            job_id: entry.job_id,
            generation: entry.generation,
        },
        source_sha256: entry.source_sha256.clone(),
        ancestors,
        objects,
        container: None,
    })
}

fn verify_checkpoint_source(
    source_path: &Path,
    pending: &PendingRecord,
    source_sha256: &str,
    segmented_capture: bool,
) -> Result<(), String> {
    match pending.strategy {
        whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1
            if segmented_capture =>
        {
            ArchiveStore::verify_segmented_capture_files(
                source_path,
                source_sha256,
                pending.source_samples,
            )?;
        }
        _ => {
            if !hex(&sha256_file(source_path)?).eq_ignore_ascii_case(source_sha256)
                || crate::archive::source_output_samples(source_path)? != pending.source_samples
            {
                return Err("CleanupUnverified: checkpoint source bytes differ".into());
            }
        }
    }
    Ok(())
}

fn checkpoint_is_segmented_capture(directory: &Path, source_path: &Path) -> bool {
    if source_path
        .file_name()
        .is_none_or(|name| name != "source.wav")
        || source_path
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|name| name != "parakeet-unified")
    {
        return false;
    }
    let Some(source_directory) = source_path.parent() else {
        return false;
    };
    matches!(
        (source_directory.parent().and_then(|path| path.canonicalize().ok()), directory.canonicalize()),
        (Some(source_generation), Ok(generation)) if source_generation == generation
    )
}

fn add_segmented_capture_files(
    directory: &Path,
    expected_sha256: &str,
    owned_files: &mut HashMap<PathBuf, Option<String>>,
) -> Result<(), String> {
    let manifest_path = directory.join("captured-source-parts.json");
    let stored: CapturedSourceManifest = serde_json::from_slice(
        &fs::read(&manifest_path)
            .map_err(|error| format!("CleanupUnverified: capture manifest: {error}"))?,
    )
    .map_err(|error| format!("CleanupUnverified: capture manifest: {error}"))?;
    if !stored.source_sha256.eq_ignore_ascii_case(expected_sha256) {
        return Err("CleanupUnverified: checkpoint capture manifest identity differs".into());
    }
    owned_files.insert(PathBuf::from("captured-source-parts.json"), None);
    let source_directory = directory.join("parakeet-unified");
    let canonical_source_directory = source_directory
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: capture directory: {error}"))?;
    let canonical_generation_directory = directory
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: checkpoint directory: {error}"))?;
    for value in
        std::iter::once(&stored.index_path).chain(stored.parts.iter().map(|part| &part.path))
    {
        add_verified_capture_file(
            value,
            &stored,
            &canonical_source_directory,
            &canonical_generation_directory,
            owned_files,
        )?;
    }
    Ok(())
}

fn add_verified_capture_file(
    value: &str,
    stored: &CapturedSourceManifest,
    canonical_source_directory: &Path,
    canonical_generation_directory: &Path,
    owned_files: &mut HashMap<PathBuf, Option<String>>,
) -> Result<(), String> {
    let path = Path::new(value);
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: capture part path: {error}"))?;
    if canonical.parent() != Some(canonical_source_directory) {
        return Err("CleanupUnverified: checkpoint part escapes its generation".into());
    }
    let relative = canonical
        .strip_prefix(canonical_generation_directory)
        .map_err(|_| "CleanupUnverified: checkpoint part escapes its generation")?;
    let expected_sha = if same_canonical_file(path, Path::new(&stored.index_path)) {
        stored.index_sha256.as_str()
    } else {
        stored
            .parts
            .iter()
            .find(|part| same_canonical_file(Path::new(&part.path), path))
            .map(|part| part.sha256.as_str())
            .ok_or_else(|| "CleanupUnverified: checkpoint part proof is absent".to_owned())?
    };
    if !hex(&sha256_file(path)?).eq_ignore_ascii_case(expected_sha) {
        return Err("CleanupUnverified: checkpoint part digest differs".into());
    }
    owned_files.insert(relative.to_path_buf(), Some(expected_sha.to_owned()));
    Ok(())
}

pub(super) fn verify_checkpoint_segments(
    directory: &Path,
    pending: &PendingRecord,
) -> Result<(), String> {
    let segments = crate::archive::read_segments(&directory.join("segments.jsonl"))?;
    if segments.iter().enumerate().any(|(index, segment)| {
        segment.sequence != index as u64 + 1
            || segment.range.sample_rate_hz != 16_000
            || segment.range.start_sample >= segment.range.end_sample
            || segment.range.end_sample > pending.source_samples
            || segment.text.trim().is_empty()
    }) {
        return Err("CleanupUnverified: checkpoint segment journal is invalid".into());
    }
    if pending.strategy == whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1 {
        let document = directory.join("parakeet-unified/document");
        let checkpoint = crate::parakeet_document::ParakeetDocumentStore::latest_resume_checkpoint(
            &document,
            pending.job_id,
            pending.generation,
            pending.source_samples,
            segments.len() as u64,
        )?
        .unwrap_or(crate::parakeet_document::ResumeCoverageCheckpoint {
            window_sequence: 0,
            covered_samples: 0,
            confirmed_segments: 0,
        });
        crate::archive::validate_unified_resume_prefix(
            &directory.join("segments.jsonl"),
            &document,
            pending.job_id,
            pending.generation,
            pending.source_samples,
            checkpoint,
        )?;
    }
    Ok(())
}

fn add_verified_document_files(
    generation_directory: &Path,
    owned_files: &mut HashMap<PathBuf, Option<String>>,
) -> Result<(), String> {
    let relative_document = PathBuf::from("parakeet-unified/document");
    let document = generation_directory.join(&relative_document);
    if !document.exists() {
        return Ok(());
    }
    for name in [
        "document.idx",
        "document.jsonl",
        "coverage.jsonl",
        "document.final.json",
        "document.preview.json",
    ] {
        let path = relative_document.join(name);
        if generation_directory.join(&path).is_file() {
            owned_files.insert(path, None);
        }
    }
    Ok(())
}

fn capture_checkpoint_tree(
    root: &Path,
    directory: &Path,
    relative: &Path,
    owned_files: &HashMap<PathBuf, Option<String>>,
    objects: &mut Vec<CleanupObject>,
) -> Result<bool, String> {
    use crate::windows_file_identity::inspect;
    let mut children_owned = true;
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("CleanupUnverified: lister checkpoint: {error}"))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("CleanupUnverified: checkpoint entry: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("CleanupUnverified: checkpoint entry type: {error}"))?;
        if file_type.is_symlink() {
            return Err("CleanupUnverified: checkpoint symlink is not followed".into());
        }
        let name = entry.file_name();
        let child_relative = relative.join(&name);
        let owned = if file_type.is_dir() {
            let child_owned = capture_checkpoint_tree(
                root,
                &entry.path(),
                &child_relative,
                owned_files,
                objects,
            )?;
            child_owned
                && matches!(
                    child_relative.to_string_lossy().as_ref(),
                    "parakeet-unified" | "parakeet-unified\\document"
                )
        } else if file_type.is_file() {
            owned_files.contains_key(&child_relative)
                && owned_files[&child_relative]
                    .as_ref()
                    .is_none_or(|expected| {
                        sha256_file(&entry.path())
                            .is_ok_and(|sha| hex(&sha).eq_ignore_ascii_case(expected))
                    })
        } else {
            false
        };
        if !owned {
            children_owned = false;
        }
        let sha256 = file_type
            .is_file()
            .then(|| sha256_file(&entry.path()).map(|sha| hex(&sha)))
            .transpose()?;
        objects.push(CleanupObject {
            relative_path: relative_to_root(root, &entry.path())?,
            identity: identity_snapshot(inspect(&entry.path(), file_type.is_dir())?)?,
            sha256,
            owned,
            removal_intent: false,
            removed: false,
            error: (!owned).then(|| "checkpoint element is not attested".into()),
        });
    }
    Ok(children_owned)
}

fn verify_canonical_child(root: &Path, candidate: &Path) -> Result<(), String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: destination: {error}"))?;
    let canonical_candidate = candidate
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: checkpoint directory: {error}"))?;
    let relative = relative_to_root(root, candidate)?;
    let expected = canonical_root.join(relative);
    if canonical_candidate != expected {
        return Err("CleanupUnverified: checkpoint directory was redirected".into());
    }
    Ok(())
}

fn same_canonical_file(left: &Path, right: &Path) -> bool {
    matches!((left.canonicalize(), right.canonicalize()), (Ok(left), Ok(right)) if left == right)
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

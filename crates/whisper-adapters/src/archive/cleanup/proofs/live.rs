use super::super::super::{ArchiveStore, PublishedImport, TreatmentIdentity};
use super::super::*;
use crate::windows_file_identity::inspect;
use std::collections::HashSet;
use std::path::PathBuf;

pub(super) fn capture_live_cleanup_target(
    root: &Path,
    candidate: &PublishedImport,
) -> Result<CleanupTarget, String> {
    let (directory, record) = verified_live_source(root, candidate)?;
    ensure_single_live_generation(&directory, candidate.generation.get())?;
    let job_directory = directory
        .parent()
        .ok_or_else(|| "CleanupUnverified: live archive sans dossier de traitement".to_owned())?;
    let aliases = verified_live_aliases(&directory, &record)?;
    let owned_names = live_owned_names(candidate, &record, &aliases);
    let mut objects = capture_live_objects(root, &directory, &owned_names)?;
    let live_directory_identity = super::identity_snapshot(inspect(&directory, true)?)?;
    let live_directory_owned = objects.iter().all(|object| object.owned);
    objects.push(CleanupObject {
        relative_path: super::relative_to_root(root, &directory)?,
        identity: live_directory_identity,
        sha256: None,
        owned: live_directory_owned,
        removal_intent: false,
        removed: false,
        error: (!live_directory_owned)
            .then(|| "éléments non ciblés conservés dans le dossier live".into()),
    });
    let mut ancestors = Vec::new();
    super::capture_cleanup_ancestor(root, &root.join("transcriptions"), &mut ancestors)?;
    super::capture_cleanup_ancestor(root, job_directory, &mut ancestors)?;
    let job_identity = super::identity_snapshot(inspect(job_directory, true)?)?;
    let job_is_exclusive = directory_has_only_live_archive(job_directory, &directory)?;
    Ok(CleanupTarget {
        treatment: TreatmentIdentity {
            destination: root.to_string_lossy().into_owned(),
            job_id: candidate.job_id,
            generation: candidate.generation,
        },
        source_sha256: candidate.source_sha256.clone(),
        ancestors,
        objects,
        container: Some(CleanupObject {
            relative_path: super::relative_to_root(root, job_directory)?,
            identity: job_identity,
            sha256: None,
            owned: job_is_exclusive,
            removal_intent: false,
            removed: false,
            error: (!job_is_exclusive)
                .then(|| "autres éléments conservés dans le dossier du traitement".into()),
        }),
    })
}

fn verified_live_source(
    root: &Path,
    candidate: &PublishedImport,
) -> Result<(PathBuf, super::super::super::LiveCompleteRecord), String> {
    let directory = root
        .join("transcriptions")
        .join(format!("{:032x}", candidate.job_id.0))
        .join("live");
    let canonical = directory
        .canonicalize()
        .map_err(|error| format!("CleanupUnverified: live treatment unavailable: {error}"))?;
    if canonical != directory {
        return Err("CleanupUnverified: live archive path redirected".into());
    }
    let rows = ArchiveStore::scan_read_only(root)?;
    let row = rows
        .iter()
        .find(|row| {
            row.job_id == candidate.job_id
                && row.generation == candidate.generation
                && row.complete
                && row
                    .source_sha256
                    .eq_ignore_ascii_case(&candidate.source_sha256)
        })
        .ok_or_else(|| {
            "CleanupUnverified: live row no longer matches the archive scan".to_owned()
        })?;
    let record = super::super::super::read_verified_live_manifest(
        &directory,
        candidate.job_id,
        candidate.generation,
    )?;
    let expected_mp3 = format!("passage-{}.mp3", candidate.generation.get());
    if record.mp3.path != expected_mp3
        || !record
            .mp3
            .sha256
            .eq_ignore_ascii_case(&candidate.source_sha256)
        || row.source_path.as_deref()
            != Some(directory.join(&record.mp3.path).to_string_lossy().as_ref())
    {
        return Err("CleanupUnverified: live MP3 does not match the selected history row".into());
    }
    let current = fs::read_to_string(directory.join("CURRENT"))
        .map_err(|error| format!("CleanupUnverified: live CURRENT unavailable: {error}"))?;
    if current != format!("manifest-{}.json\n", candidate.generation.get()) {
        return Err(
            "CleanupUnverified: selected live passage is not the committed group tail".into(),
        );
    }
    Ok((directory, record))
}

fn ensure_single_live_generation(directory: &Path, selected: u64) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("CleanupUnverified: list live archive: {error}"))?
    {
        let entry = entry.map_err(|error| format!("CleanupUnverified: live entry: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let generation = name
            .strip_prefix("manifest-")
            .and_then(|name| name.strip_suffix(".json"))
            .or_else(|| {
                name.strip_prefix("passage-")
                    .and_then(|name| name.strip_suffix(".pending.json"))
            })
            .and_then(|value| value.parse::<u64>().ok());
        if generation.is_some_and(|generation| generation != selected) {
            return Err(
                "CleanupUnverified: live group contains another passage; refusing partial removal"
                    .into(),
            );
        }
        if name == format!("passage-{selected}.pending.json")
            || name == format!("passage-{selected}.mp3.pending")
        {
            return Err("CleanupUnverified: live passage has pending publication sidecars".into());
        }
    }
    Ok(())
}

fn verified_live_aliases(
    directory: &Path,
    record: &super::super::super::LiveCompleteRecord,
) -> Result<HashSet<String>, String> {
    let mut aliases = HashSet::new();
    verify_alias(directory, "transcript.txt", &record.text, &mut aliases)?;
    verify_alias(directory, "transcript.srt", &record.srt, &mut aliases)?;
    Ok(aliases)
}

fn verify_alias(
    directory: &Path,
    name: &str,
    artifact: &super::super::super::ArtifactRecord,
    aliases: &mut HashSet<String>,
) -> Result<(), String> {
    let alias = directory.join(name);
    let source = directory.join(&artifact.path);
    match fs::read(&alias) {
        Ok(bytes) if bytes == fs::read(source).map_err(|error| error.to_string())? => {
            aliases.insert(name.to_owned());
            Ok(())
        }
        Ok(_) => Err(format!("CleanupUnverified: live alias differs: {name}")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "CleanupUnverified: read live alias {name}: {error}"
        )),
    }
}

fn live_owned_names(
    candidate: &PublishedImport,
    record: &super::super::super::LiveCompleteRecord,
    aliases: &HashSet<String>,
) -> HashSet<String> {
    let generation = candidate.generation.get();
    let mut names = [
        format!("manifest-{generation}.json"),
        format!("passage-{generation}.pcm"),
        format!("passage-{generation}.mp3"),
        format!("transcript-{generation}.txt"),
        format!("transcript-{generation}.srt"),
        format!("passage-{generation}.segments.jsonl"),
        format!("passage-{generation}.attempts.jsonl"),
        format!("passage-{generation}.coverage.jsonl"),
        format!("group-{:032x}.writer.lock", candidate.job_id.0),
        "CURRENT".to_owned(),
    ]
    .into_iter()
    .collect::<HashSet<_>>();
    names.insert(record.mp3.path.clone());
    names.insert(record.text.path.clone());
    names.insert(record.srt.path.clone());
    names.insert(record.staging.path.clone());
    names.extend(aliases.iter().cloned());
    names
}

fn capture_live_objects(
    root: &Path,
    directory: &Path,
    owned_names: &HashSet<String>,
) -> Result<Vec<CleanupObject>, String> {
    let mut objects = Vec::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("CleanupUnverified: list live sidecars: {error}"))?
    {
        let entry = entry.map_err(|error| format!("CleanupUnverified: live sidecar: {error}"))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("CleanupUnverified: live sidecar type: {error}"))?;
        if file_type.is_symlink() {
            return Err(format!(
                "CleanupUnverified: live symlink is not followed: {}",
                path.display()
            ));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let regular_file = file_type.is_file();
        let owned = regular_file && owned_names.contains(&name);
        let identity = super::identity_snapshot(inspect(&path, file_type.is_dir())?)?;
        objects.push(CleanupObject {
            relative_path: super::relative_to_root(root, &path)?,
            identity,
            sha256: regular_file
                .then(|| sha256_file(&path).map(|sha| hex(&sha)))
                .transpose()?,
            owned,
            removal_intent: false,
            removed: false,
            error: (!owned).then(|| "élément live conservé : propriété non vérifiée".into()),
        });
    }
    objects.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(objects)
}

fn directory_has_only_live_archive(
    job_directory: &Path,
    live_directory: &Path,
) -> Result<bool, String> {
    for entry in fs::read_dir(job_directory)
        .map_err(|error| format!("CleanupUnverified: list live job directory: {error}"))?
    {
        let entry = entry.map_err(|error| format!("CleanupUnverified: live job entry: {error}"))?;
        if entry.path() != live_directory {
            return Ok(false);
        }
    }
    Ok(true)
}

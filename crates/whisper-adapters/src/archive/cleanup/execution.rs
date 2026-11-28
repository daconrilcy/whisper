#[cfg(windows)]
use super::super::{
    CleanupObject, CleanupObjectIdentity, CompleteRecord, PendingRecord, PublicationIndex,
    SegmentRecord, fs, generation_path, hex, io, load_publication_intent, publication_index_path,
    sha256_file,
};
use super::super::{CleanupPlan, Path, PathBuf};
#[cfg(windows)]
use super::{
    cleanup_targets_match_intent,
    proofs::{identity_snapshot, relative_to_root},
    write_cleanup_plan,
};

#[cfg(windows)]
mod targets;
#[cfg(windows)]
use targets::*;

#[cfg(windows)]
pub(super) fn runtime_identity(
    value: &CleanupObjectIdentity,
) -> crate::windows_file_identity::FileIdentity {
    crate::windows_file_identity::FileIdentity {
        volume_serial: value.volume_serial,
        file_id: value.file_id,
        is_directory: value.is_directory,
    }
}

#[cfg(windows)]
pub(in crate::archive) fn run_cleanup_plan_locked(
    root: &Path,
    plan: &mut CleanupPlan,
) -> Result<(), String> {
    use crate::windows_file_identity::{VerifiedFile, open_and_hash_source};
    if !plan.published
        || root.canonicalize().ok().as_deref()
            != Some(
                Path::new(&plan.destination)
                    .canonicalize()
                    .map_err(|error| format!("CleanupUnsafePath: destination: {error}"))?
                    .as_path(),
            )
    {
        return Err("CleanupUnsafePath: destination de reprise divergente".into());
    }
    let source = open_and_hash_source(Path::new(&plan.source_path))?;
    if hex(&source.sha256) != plan.source_sha256 {
        return Err("SourceChanged: l'audio original ne correspond plus au snapshot traité".into());
    }
    let _source_handle = source;

    // Build from the canonical destination captured in the durable intent so
    // Windows' `\\?\` canonical path prefix does not cause a false mismatch.
    let successor_root = Path::new(&plan.destination);
    let successor_path = generation_path(
        successor_root,
        plan.successor.job_id,
        plan.successor.generation,
    );
    if successor_path.canonicalize().ok().as_deref() != Some(successor_path.as_path()) {
        return Err("CleanupIdentityChanged: le nouveau traitement a été déplacé".into());
    }
    let successor_handle = VerifiedFile::open(&successor_path, true)?;
    successor_handle.verify(&runtime_identity(&plan.successor_directory))?;
    if plan.successor_files.len() != 6 || plan.successor_index.is_none() {
        return Err("CleanupIdentityChanged: preuve durable du successeur incomplète".into());
    }
    let SuccessorFileValidation {
        held_files: held_successor_files,
        manifest: successor_manifest,
        pending: successor_pending,
        segments: successor_segments,
    } = validate_cleanup_successor_files(root, successor_root, &successor_path, plan)?;
    let manifest = successor_manifest.expect("six successor proofs include manifest");
    let pending = successor_pending.expect("six successor proofs include pending");
    let segment_bytes = successor_segments.expect("six successor proofs include segments");
    validate_cleanup_successor_records(plan, &manifest, &pending, &segment_bytes)?;
    let intent = load_publication_intent(&successor_path)?;
    if intent.cleanup_id.as_deref() != Some(plan.cleanup_id.as_str())
        || intent.source_sha256 != plan.source_sha256
        || !cleanup_targets_match_intent(&intent.cleanup_targets, &plan.targets)
    {
        return Err("CleanupIdentityChanged: intention de publication divergente".into());
    }
    let index_proof = plan.successor_index.as_ref().unwrap();
    let index_handle = open_verified_cleanup_index(root, plan, index_proof)?;
    let successor_identity_set: std::collections::HashSet<_> = std::iter::once((
        plan.successor_directory.volume_serial,
        plan.successor_directory.file_id,
        plan.successor_directory.is_directory,
    ))
    .chain(plan.successor_files.iter().map(|object| {
        (
            object.identity.volume_serial,
            object.identity.file_id,
            object.identity.is_directory,
        )
    }))
    .chain(std::iter::once((
        index_proof.identity.volume_serial,
        index_proof.identity.file_id,
        index_proof.identity.is_directory,
    )))
    .collect();
    for target in &plan.targets {
        for object in target.objects.iter().chain(target.container.iter()) {
            if successor_identity_set.contains(&(
                object.identity.volume_serial,
                object.identity.file_id,
                object.identity.is_directory,
            )) {
                return Err(
                    "CleanupUnsafePath: un objet successeur est aliasé par une cible".into(),
                );
            }
        }
    }
    let _successor_handles = (successor_handle, held_successor_files, index_handle);

    // Preflight every target before the first disposition. The original source,
    // successor and all ancestor handles remain open with no write/delete sharing.
    let mut held_ancestors_by_path: std::collections::HashMap<
        String,
        (CleanupObjectIdentity, VerifiedFile),
    > = std::collections::HashMap::new();
    let removed_container_paths = adopt_missing_cleanup_containers(root, plan)?;
    hold_cleanup_target_ancestors(
        root,
        plan,
        &removed_container_paths,
        &mut held_ancestors_by_path,
    )?;
    verify_cleanup_target_objects(root, plan, &held_ancestors_by_path)?;
    let mut held_target_directories = std::collections::HashMap::new();
    capture_unselected_cleanup_entries(root, plan, &mut held_target_directories)?;
    write_cleanup_plan(root, plan)?;

    remove_cleanup_target_objects(root, plan, &mut held_target_directories)?;
    remove_cleanup_containers(root, plan, &mut held_ancestors_by_path)?;
    let _keep_ancestors = (held_ancestors_by_path, held_target_directories);
    plan.last_error = None;
    write_cleanup_plan(root, plan)
}

#[cfg(not(windows))]
pub(in crate::archive) fn run_cleanup_plan_locked(
    _root: &Path,
    _plan: &mut CleanupPlan,
) -> Result<(), String> {
    Err("Unsupported: le nettoyage RTC-02 nécessite les handles Windows".into())
}

#[cfg(windows)]
fn open_verified_cleanup_index(
    root: &Path,
    plan: &CleanupPlan,
    proof: &CleanupObject,
) -> Result<crate::windows_file_identity::VerifiedFile, String> {
    use crate::windows_file_identity::VerifiedFile;

    if proof.relative_path != relative_to_root(root, &publication_index_path(root))? {
        return Err("CleanupIdentityChanged: chemin de l'index successeur inattendu".into());
    }
    let index_path = safe_cleanup_path(root, &proof.relative_path)?;
    let mut index_handle = VerifiedFile::open(&index_path, false)?;
    index_handle.verify(&runtime_identity(&proof.identity))?;
    if Some(index_handle.sha256()?).as_deref() != proof.sha256.as_deref() {
        return Err("CleanupIdentityChanged: index de publication modifié".into());
    }
    let index: PublicationIndex = serde_json::from_slice(&index_handle.read_all()?)
        .map_err(|error| format!("CleanupIdentityChanged: index de publication: {error}"))?;
    if index.version != 1
        || !index.records.iter().any(|record| {
            record.job_id == plan.successor.job_id
                && record.generation == plan.successor.generation
                && record.source_sha256 == plan.source_sha256
                && record.active
        })
    {
        return Err("CleanupIdentityChanged: successeur absent de l'index actif".into());
    }
    Ok(index_handle)
}

pub(super) fn safe_cleanup_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if path.as_os_str().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err("CleanupUnsafePath: chemin relatif invalide dans le plan".into());
    }
    Ok(root.join(path))
}

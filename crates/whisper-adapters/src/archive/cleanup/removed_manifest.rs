#[cfg(windows)]
use super::super::hex;
use super::super::{
    CleanupPlan, CleanupTarget, Path, PathBuf, PublicationIndex, PublicationRecord, fs, io,
};
use super::proofs;
#[cfg(windows)]
use sha2::Digest;
#[cfg(windows)]
pub(in crate::archive) fn proves_removed_inactive_manifest(
    root: &Path,
    index: &PublicationIndex,
    record: &PublicationRecord,
) -> bool {
    if record.active || !manifest_is_absent(root, record) {
        return false;
    }
    let Ok(canonical_root) = root.canonicalize() else {
        return false;
    };
    let publication_root = root.join(".whisper-publications");
    let Ok(publication_metadata) = fs::symlink_metadata(&publication_root) else {
        return false;
    };
    if publication_metadata.file_type().is_symlink()
        || !publication_metadata.is_dir()
        || publication_root.canonicalize().ok().as_deref()
            != Some(canonical_root.join(".whisper-publications").as_path())
    {
        return false;
    }
    let directory = super::cleanup_plans_path(root);
    let Ok(directory_metadata) = fs::symlink_metadata(&directory) else {
        return false;
    };
    let expected_directory = canonical_root
        .join(".whisper-publications")
        .join("replacement-cleanups");
    if directory_metadata.file_type().is_symlink()
        || !directory_metadata.is_dir()
        || directory.canonicalize().ok().as_deref() != Some(expected_directory.as_path())
    {
        return false;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    let plans = entries
        .filter_map(Result::ok)
        .filter_map(|entry| read_cleanup_plan_file(entry.path()))
        .collect::<Vec<_>>();
    plans.iter().any(|plan| {
        cleanup_plan_proves_removed_manifest(&canonical_root, index, record, plan, &plans)
    })
}

#[cfg(windows)]
fn read_cleanup_plan_file(path: PathBuf) -> Option<CleanupPlan> {
    if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
        return None;
    }
    let metadata = fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return None;
    }
    let plan: CleanupPlan = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    (path.file_stem().and_then(|value| value.to_str()) == Some(plan.cleanup_id.as_str()))
        .then_some(plan)
}

#[cfg(not(windows))]
pub(in crate::archive) fn proves_removed_inactive_manifest(
    _root: &Path,
    _index: &PublicationIndex,
    _record: &PublicationRecord,
) -> bool {
    false
}

#[cfg(windows)]
fn manifest_is_absent(root: &Path, record: &PublicationRecord) -> bool {
    let path =
        super::super::generation_path(root, record.job_id, record.generation).join("manifest.json");
    matches!(
        fs::symlink_metadata(path),
        Err(ref error) if error.kind() == io::ErrorKind::NotFound
    )
}

#[cfg(windows)]
fn cleanup_plan_proves_removed_manifest(
    canonical_root: &Path,
    index: &PublicationIndex,
    record: &PublicationRecord,
    plan: &CleanupPlan,
    plans: &[CleanupPlan],
) -> bool {
    cleanup_plan_matches_removed_target(canonical_root, index, record, plan)
        && cleanup_successor_history_is_proven(canonical_root, index, plans, plan)
}

#[cfg(windows)]
fn cleanup_plan_matches_removed_target(
    canonical_root: &Path,
    index: &PublicationIndex,
    record: &PublicationRecord,
    plan: &CleanupPlan,
) -> bool {
    let destination = canonical_root.to_string_lossy();
    if plan.version != 1
        || !plan.published
        || plan.destination != destination.as_ref()
        || plan.successor.destination != destination.as_ref()
        || (plan.successor.job_id == record.job_id
            && plan.successor.generation == record.generation)
        || plan.source_sha256 != record.source_sha256
        || !index.records.iter().any(|successor| {
            successor.job_id == plan.successor.job_id
                && successor.generation == plan.successor.generation
                && successor.source_sha256 == plan.source_sha256
        })
    {
        return false;
    }
    let targets = plan
        .targets
        .iter()
        .filter(|target| {
            target.treatment.destination == destination
                && target.treatment.job_id == record.job_id
                && target.treatment.generation == record.generation
                && target.source_sha256 == record.source_sha256
        })
        .collect::<Vec<_>>();
    targets.len() == 1
        && cleanup_target_proves_removed_manifest(canonical_root, record, targets[0], plan)
}

#[cfg(windows)]
fn cleanup_successor_history_is_proven(
    root: &Path,
    index: &PublicationIndex,
    plans: &[CleanupPlan],
    first_plan: &CleanupPlan,
) -> bool {
    let mut current = first_plan;
    let mut visited = Vec::new();
    loop {
        let identity = (current.successor.job_id, current.successor.generation);
        if visited.contains(&identity) {
            return false;
        }
        visited.push(identity);
        let Some(record) = index.records.iter().find(|record| {
            record.job_id == identity.0
                && record.generation == identity.1
                && record.source_sha256 == current.source_sha256
        }) else {
            return false;
        };
        match successor_manifest_state(root, current, record) {
            SuccessorManifestState::Verified => return true,
            SuccessorManifestState::Invalid | SuccessorManifestState::Removed if record.active => {
                return false;
            }
            SuccessorManifestState::Invalid => return false,
            SuccessorManifestState::Removed => {}
        }
        let Some(next) = plans.iter().find(|candidate| {
            cleanup_plan_matches_removed_target(root, index, record, candidate)
                && intermediate_removal_matches_previous_proof(root, current, candidate, record)
        }) else {
            return false;
        };
        current = next;
    }
}

#[cfg(windows)]
enum SuccessorManifestState {
    Verified,
    Removed,
    Invalid,
}

#[cfg(windows)]
fn successor_manifest_state(
    root: &Path,
    plan: &CleanupPlan,
    record: &PublicationRecord,
) -> SuccessorManifestState {
    let directory = super::super::generation_path(root, record.job_id, record.generation);
    let manifest_path = directory.join("manifest.json");
    let Ok(manifest_relative) = proofs::relative_to_root(root, &manifest_path) else {
        return SuccessorManifestState::Invalid;
    };
    let metadata = match fs::symlink_metadata(&manifest_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return if successor_directory_is_valid(root, plan, record, &directory) {
                SuccessorManifestState::Removed
            } else {
                SuccessorManifestState::Invalid
            };
        }
        _ => return SuccessorManifestState::Invalid,
    };
    let Some(proof) = plan.successor_files.iter().find(|proof| {
        proof.relative_path == manifest_relative
            && proof.owned
            && !proof.removed
            && !proof.identity.is_directory
            && proof.sha256.as_deref().is_some_and(super::super::is_sha256)
    }) else {
        return SuccessorManifestState::Invalid;
    };
    let (Ok(directory_identity), Ok(manifest_identity), Ok(bytes)) = (
        crate::windows_file_identity::inspect(&directory, true),
        crate::windows_file_identity::inspect(&manifest_path, false),
        fs::read(&manifest_path),
    ) else {
        return SuccessorManifestState::Invalid;
    };
    if proof.identity.is_directory
        || !plan.successor_directory.is_directory
        || directory_identity.volume_serial != plan.successor_directory.volume_serial
        || directory_identity.file_id != plan.successor_directory.file_id
        || manifest_identity.volume_serial != proof.identity.volume_serial
        || manifest_identity.file_id != proof.identity.file_id
        || proof.sha256.as_deref() != Some(hex(&super::super::Sha256::digest(&bytes)).as_str())
        || metadata.len() != bytes.len() as u64
    {
        return SuccessorManifestState::Invalid;
    }
    if serde_json::from_slice::<super::super::CompleteRecord>(&bytes).is_ok_and(|manifest| {
        manifest.job_id == record.job_id
            && manifest.generation == record.generation
            && manifest.source_sha256 == record.source_sha256
    }) {
        SuccessorManifestState::Verified
    } else {
        SuccessorManifestState::Invalid
    }
}

#[cfg(windows)]
fn successor_directory_is_valid(
    root: &Path,
    plan: &CleanupPlan,
    record: &PublicationRecord,
    directory: &Path,
) -> bool {
    if directory != super::super::generation_path(root, record.job_id, record.generation)
        || !plan.successor_directory.is_directory
    {
        return false;
    }
    match fs::symlink_metadata(directory) {
        Ok(metadata) => {
            !metadata.file_type().is_symlink()
                && metadata.is_dir()
                && path_matches_directory_identity(directory, &plan.successor_directory)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

#[cfg(windows)]
fn intermediate_removal_matches_previous_proof(
    root: &Path,
    previous: &CleanupPlan,
    cleanup: &CleanupPlan,
    record: &PublicationRecord,
) -> bool {
    if !previous.successor_directory.is_directory {
        return false;
    }
    let directory = super::super::generation_path(root, record.job_id, record.generation);
    let manifest_path = directory.join("manifest.json");
    if !matches!(
        fs::symlink_metadata(&manifest_path),
        Err(ref error) if error.kind() == io::ErrorKind::NotFound
    ) {
        return false;
    }
    let (Ok(generation_relative), Ok(manifest_relative)) = (
        proofs::relative_to_root(root, &directory),
        proofs::relative_to_root(root, &manifest_path),
    ) else {
        return false;
    };
    let Some(previous_manifest) = previous.successor_files.iter().find(|object| {
        object.relative_path == manifest_relative
            && object.owned
            && !object.removed
            && !object.identity.is_directory
            && object
                .sha256
                .as_deref()
                .is_some_and(super::super::is_sha256)
    }) else {
        return false;
    };
    let Some(target) = cleanup.targets.iter().find(|target| {
        target.treatment.destination == previous.destination
            && target.treatment.job_id == record.job_id
            && target.treatment.generation == record.generation
            && target.source_sha256 == record.source_sha256
    }) else {
        return false;
    };
    let generation_proof = target.objects.iter().find(|object| {
        object.relative_path == generation_relative
            && object.identity.is_directory
            && object.owned
            && object.identity.volume_serial == previous.successor_directory.volume_serial
            && object.identity.file_id == previous.successor_directory.file_id
    });
    let manifest_removed = target.objects.iter().any(|object| {
        object.relative_path == manifest_relative
            && object.owned
            && object.removed
            && object.error.is_none()
            && !object.identity.is_directory
            && object.identity.volume_serial == previous_manifest.identity.volume_serial
            && object.identity.file_id == previous_manifest.identity.file_id
            && object.sha256 == previous_manifest.sha256
    });
    let Some(generation_proof) = generation_proof else {
        return false;
    };
    manifest_removed
        && match fs::symlink_metadata(&directory) {
            Ok(metadata) => {
                !metadata.file_type().is_symlink()
                    && metadata.is_dir()
                    && !generation_proof.removed
                    && path_matches_directory_identity(&directory, &generation_proof.identity)
            }
            Err(error) => error.kind() == io::ErrorKind::NotFound && generation_proof.removed,
        }
}

#[cfg(windows)]
fn cleanup_target_proves_removed_manifest(
    root: &Path,
    record: &PublicationRecord,
    target: &CleanupTarget,
    plan: &CleanupPlan,
) -> bool {
    let generation = super::super::generation_path(root, record.job_id, record.generation);
    let job_directory = generation.parent();
    let Ok(expected_generation) = proofs::relative_to_root(root, &generation) else {
        return false;
    };
    let Ok(expected_manifest) = proofs::relative_to_root(root, &generation.join("manifest.json"))
    else {
        return false;
    };
    let Some(generation_proof) = target.objects.iter().find(|object| {
        object.relative_path == expected_generation && object.identity.is_directory && object.owned
    }) else {
        return false;
    };
    let manifest_proofs = target.objects.iter().filter(|object| {
        object.relative_path == expected_manifest
            && object.owned
            && object.removed
            && object.error.is_none()
            && !object.identity.is_directory
            && object
                .sha256
                .as_deref()
                .is_some_and(super::super::is_sha256)
    });
    if manifest_proofs.count() != 1 {
        return false;
    }
    let Some(job_directory) = job_directory else {
        return false;
    };
    let Ok(expected_job_directory) = proofs::relative_to_root(root, job_directory) else {
        return false;
    };
    let Some(parent_ancestor) = target.ancestors.iter().find(|ancestor| {
        ancestor.relative_path == expected_job_directory && ancestor.identity.is_directory
    }) else {
        return false;
    };
    let parent_matches = match target.container.as_ref() {
        Some(container)
            if container.relative_path == expected_job_directory
                && container.identity == parent_ancestor.identity =>
        {
            if container.removed {
                container.owned
                    && container.error.is_none()
                    && path_or_removed_directory_matches(job_directory, &container.identity, true)
            } else {
                path_or_removed_directory_matches(job_directory, &container.identity, false)
            }
        }
        Some(_) => false,
        None => match fs::symlink_metadata(job_directory) {
            Ok(metadata) => {
                !metadata.file_type().is_symlink()
                    && metadata.is_dir()
                    && path_matches_directory_identity(job_directory, &parent_ancestor.identity)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                shared_container_was_removed_in_plan(
                    plan,
                    target,
                    record,
                    &expected_job_directory,
                    &parent_ancestor.identity,
                )
            }
            Err(_) => false,
        },
    };
    let transcriptions = root.join("transcriptions");
    let Ok(expected_transcriptions) = proofs::relative_to_root(root, &transcriptions) else {
        return false;
    };
    let transcriptions_matches = target.ancestors.iter().any(|ancestor| {
        ancestor.relative_path == expected_transcriptions
            && ancestor.identity.is_directory
            && path_matches_directory_identity(&transcriptions, &ancestor.identity)
    });
    transcriptions_matches
        && parent_matches
        && match fs::symlink_metadata(&generation) {
            Ok(metadata) => {
                !metadata.file_type().is_symlink()
                    && metadata.is_dir()
                    && !generation_proof.removed
                    && path_matches_directory_identity(&generation, &generation_proof.identity)
            }
            Err(error) => {
                error.kind() == io::ErrorKind::NotFound
                    && generation_proof.owned
                    && generation_proof.removed
            }
        }
}

#[cfg(windows)]
fn shared_container_was_removed_in_plan(
    plan: &CleanupPlan,
    target: &CleanupTarget,
    record: &PublicationRecord,
    relative_path: &str,
    identity: &super::super::CleanupObjectIdentity,
) -> bool {
    plan.targets.iter().any(|sibling| {
        sibling.treatment.destination == target.treatment.destination
            && sibling.treatment.job_id == record.job_id
            && sibling.treatment.generation != record.generation
            && sibling.source_sha256 == record.source_sha256
            && sibling.container.as_ref().is_some_and(|container| {
                container.relative_path == relative_path
                    && container.identity == *identity
                    && container.identity.is_directory
                    && container.owned
                    && container.removed
                    && container.error.is_none()
            })
    })
}

#[cfg(windows)]
fn path_or_removed_directory_matches(
    path: &Path,
    proof: &super::super::CleanupObjectIdentity,
    removed: bool,
) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            !removed
                && !metadata.file_type().is_symlink()
                && metadata.is_dir()
                && path_matches_directory_identity(path, proof)
        }
        Err(error) => error.kind() == io::ErrorKind::NotFound && removed,
    }
}

#[cfg(windows)]
fn path_matches_directory_identity(
    path: &Path,
    proof: &super::super::CleanupObjectIdentity,
) -> bool {
    crate::windows_file_identity::inspect(path, true).is_ok_and(|identity| {
        identity.volume_serial == proof.volume_serial
            && identity.file_id == proof.file_id
            && identity.is_directory == proof.is_directory
    })
}

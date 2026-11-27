use super::{
    ArchiveStore, CleanupObject, CleanupPlan, CleanupTarget, Path, PathBuf, ReplacementCleanupInfo,
    fs, io, write_replace_synced,
};
use super::{hex, sha256_file};

#[cfg(windows)]
pub(crate) struct CascadeTargetHandles {
    ancestors: Vec<(
        crate::windows_file_identity::FileIdentity,
        crate::windows_file_identity::VerifiedFile,
    )>,
    objects: Vec<Option<crate::windows_file_identity::VerifiedFile>>,
    container: Option<crate::windows_file_identity::VerifiedFile>,
}
#[cfg(not(windows))]
pub(crate) struct CascadeTargetHandles;
#[cfg(windows)]
mod cascade_verification;
mod execution;
mod proofs;
#[cfg(windows)]
mod sidecars;
pub(super) use execution::run_cleanup_plan_locked;
use execution::safe_cleanup_path;
use proofs::recover_published_cleanup_successor;
#[cfg(all(test, windows))]
pub(in crate::archive) use proofs::relative_to_root;
pub(super) use proofs::{attach_empty_container_proofs, capture_cleanup_target};
#[cfg(windows)]
pub(super) use proofs::{capture_cleanup_file, capture_successor_files, identity_snapshot};

mod removed_manifest;
pub(in crate::archive) use removed_manifest::proves_removed_inactive_manifest;

#[cfg(windows)]
fn preflight_cascade_container(
    root: &Path,
    target: &mut super::CleanupTarget,
) -> Result<Option<crate::windows_file_identity::VerifiedFile>, String> {
    use crate::windows_file_identity::{FileIdentity, VerifiedFile};
    let Some(container) = target.container.as_mut() else {
        return Ok(None);
    };
    if !container.owned || container.removed {
        return Ok(None);
    }
    let path = safe_cleanup_path(root, &container.relative_path)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            container.removed = true;
            container.removal_intent = false;
            container.error = Some("absence observée au préflight".into());
            return Ok(None);
        }
        Err(error) => {
            return Err(format!(
                "StorageUnavailable: préflight du conteneur {}: {error}",
                path.display()
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "CleanupIdentityChanged: conteneur remplacé: {}",
            path.display()
        ));
    }
    let expected = FileIdentity {
        volume_serial: container.identity.volume_serial,
        file_id: container.identity.file_id,
        is_directory: true,
    };
    let handle = VerifiedFile::open_cascade(&path, true)?;
    handle.verify(&expected)?;
    Ok(Some(handle))
}

impl ArchiveStore {
    pub(crate) fn attach_cascade_container_proofs(
        root: &Path,
        catalog: &[whisper_core::ports::PublishedImport],
        selected: &[whisper_core::ports::TreatmentIdentity],
        targets: &mut [super::CleanupTarget],
    ) -> Result<(), String> {
        attach_empty_container_proofs(root, catalog, selected, targets)
    }

    pub(crate) fn release_cascade_ancestor_handles(handles: &mut [CascadeTargetHandles]) {
        #[cfg(windows)]
        for target in handles {
            target.ancestors.clear();
        }
        #[cfg(not(windows))]
        let _ = handles;
    }

    pub(crate) fn capture_cascade_target(
        root: &Path,
        candidate: &whisper_core::ports::PublishedImport,
    ) -> Result<super::CleanupTarget, String> {
        capture_cleanup_target(root, candidate)
    }

    #[cfg(windows)]
    pub(crate) fn capture_incomplete_cascade_target(
        root: &Path,
        candidate: &super::ArchiveEntry,
    ) -> Result<super::CleanupTarget, String> {
        proofs::capture_incomplete_cascade_target(root, candidate)
    }

    #[cfg(windows)]
    pub(crate) fn preflight_cascade_target(
        root: &Path,
        target: &mut super::CleanupTarget,
    ) -> Result<CascadeTargetHandles, String> {
        use crate::windows_file_identity::{FileIdentity, VerifiedFile};
        let mut ancestors = Vec::with_capacity(target.ancestors.len());
        for ancestor in &target.ancestors {
            if target.container.as_ref().is_some_and(|container| {
                container.relative_path == ancestor.relative_path && container.removed
            }) {
                continue;
            }
            let path = safe_cleanup_path(root, &ancestor.relative_path)?;
            let expected = FileIdentity {
                volume_serial: ancestor.identity.volume_serial,
                file_id: ancestor.identity.file_id,
                is_directory: true,
            };
            let handle = VerifiedFile::open_cascade(&path, true)?;
            handle.verify(&expected)?;
            ancestors.push((expected, handle));
        }
        let mut objects = Vec::with_capacity(target.objects.len());
        for object in &mut target.objects {
            if !object.owned || object.removed {
                objects.push(None);
                continue;
            }
            let path = safe_cleanup_path(root, &object.relative_path)?;
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    object.removed = true;
                    object.removal_intent = false;
                    object.error = Some("absence observée au préflight".into());
                    objects.push(None);
                    continue;
                }
                Err(error) => {
                    return Err(format!(
                        "StorageUnavailable: préflight {}: {error}",
                        path.display()
                    ));
                }
            };
            if metadata.file_type().is_symlink()
                || metadata.is_dir() != object.identity.is_directory
            {
                return Err(format!(
                    "CleanupIdentityChanged: cible remplacée: {}",
                    path.display()
                ));
            }
            let expected = FileIdentity {
                volume_serial: object.identity.volume_serial,
                file_id: object.identity.file_id,
                is_directory: object.identity.is_directory,
            };
            let mut handle = VerifiedFile::open_cascade(&path, expected.is_directory)?;
            handle.verify(&expected)?;
            if let Some(sha) = object.sha256.as_deref()
                && !handle.sha256()?.eq_ignore_ascii_case(sha)
            {
                return Err(format!(
                    "CleanupIdentityChanged: contenu remplacé: {}",
                    path.display()
                ));
            }
            objects.push(Some(handle));
        }
        let container = preflight_cascade_container(root, target)?;
        Ok(CascadeTargetHandles {
            ancestors,
            objects,
            container,
        })
    }

    #[cfg(windows)]
    pub(crate) fn delete_cascade_object(
        root: &Path,
        target: &mut super::CleanupTarget,
        index: usize,
        handles: &mut CascadeTargetHandles,
    ) -> Result<(), String> {
        use crate::windows_file_identity::FileIdentity;
        for (identity, handle) in &handles.ancestors {
            handle.verify(identity)?;
        }
        let object = target
            .objects
            .get_mut(index)
            .ok_or_else(|| "CleanupCorrupt: index objet hors limites".to_owned())?;
        if !object.owned || object.removed {
            return Ok(());
        }
        let directory = object.identity.is_directory;
        let path = safe_cleanup_path(root, &object.relative_path)?;
        let handle = handles
            .objects
            .get_mut(index)
            .and_then(Option::take)
            .ok_or_else(|| {
                format!(
                    "CleanupIdentityChanged: handle prévalidé absent: {}",
                    path.display()
                )
            })?;
        if directory
            && fs::read_dir(&path)
                .map_err(|error| {
                    format!("StorageUnavailable: inspecter le dossier conservé: {error}")
                })?
                .next()
                .is_some()
        {
            object.owned = false;
            object.removed = true;
            object.removal_intent = false;
            object.error = Some("éléments non ciblés conservés dans ce dossier".into());
            return Ok(());
        }
        let identity = FileIdentity {
            volume_serial: object.identity.volume_serial,
            file_id: object.identity.file_id,
            is_directory: directory,
        };
        handle.mark_delete(&identity, object.sha256.as_deref())?;
        object.removed = true;
        object.removal_intent = false;
        object.error = None;
        Ok(())
    }

    #[cfg(windows)]
    pub(crate) fn delete_cascade_container(
        root: &Path,
        target: &mut super::CleanupTarget,
        handles: &mut CascadeTargetHandles,
    ) -> Result<(), String> {
        use crate::windows_file_identity::FileIdentity;
        let Some(container) = target.container.as_mut() else {
            return Ok(());
        };
        if !container.owned || container.removed {
            return Ok(());
        }
        let path = safe_cleanup_path(root, &container.relative_path)?;
        match fs::read_dir(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                container.removed = true;
                container.removal_intent = false;
                container.error = None;
                return Ok(());
            }
            Err(error) => {
                return Err(format!(
                    "StorageUnavailable: inspecter le conteneur ciblé {}: {error}",
                    path.display()
                ));
            }
            Ok(mut entries) => {
                if entries
                    .next()
                    .transpose()
                    .map_err(|error| {
                        format!("StorageUnavailable: lire le conteneur ciblé: {error}")
                    })?
                    .is_some()
                {
                    container.owned = false;
                    container.removal_intent = false;
                    container.error = Some("éléments non ciblés conservés dans ce dossier".into());
                    return Ok(());
                }
            }
        }
        let identity = FileIdentity {
            volume_serial: container.identity.volume_serial,
            file_id: container.identity.file_id,
            is_directory: true,
        };
        let handle = handles.container.take().ok_or_else(|| {
            format!(
                "CleanupIdentityChanged: handle prévalidé du conteneur absent: {}",
                path.display()
            )
        })?;
        handle.mark_delete(&identity, None)?;
        container.removed = true;
        container.removal_intent = false;
        container.error = None;
        Ok(())
    }

    #[cfg(not(windows))]
    pub(crate) fn preflight_cascade_target(
        _root: &Path,
        _target: &mut super::CleanupTarget,
    ) -> Result<CascadeTargetHandles, String> {
        Err("Unsupported: le préflight cascade nécessite les handles Windows".into())
    }

    #[cfg(not(windows))]
    pub(crate) fn verify_cascade_target(
        _root: &Path,
        _target: &mut super::CleanupTarget,
    ) -> Result<(), String> {
        Err("Unsupported: la revalidation nécessite les handles Windows".into())
    }

    #[cfg(not(windows))]
    pub(crate) fn delete_cascade_object(
        _root: &Path,
        _target: &mut super::CleanupTarget,
        _index: usize,
        _handles: &mut CascadeTargetHandles,
    ) -> Result<(), String> {
        Err("Unsupported: la cascade nécessite les handles d’identité Windows".into())
    }

    #[cfg(not(windows))]
    pub(crate) fn delete_cascade_container(
        _root: &Path,
        _target: &mut super::CleanupTarget,
        _handles: &mut CascadeTargetHandles,
    ) -> Result<(), String> {
        Err("Unsupported: la cascade nécessite les handles d’identité Windows".into())
    }

    pub fn replacement_cleanups(root: &Path) -> Result<Vec<ReplacementCleanupInfo>, String> {
        let directory = cleanup_plans_path(root);
        if !directory.exists() {
            return Ok(Vec::new());
        }
        // Discovery may recover a publication that reached CURRENT but did
        // not finish writing its index/cleanup proof. Serialize that replay
        // with all other publication-index writers to prevent lost updates.
        let _lock = Self::lock_publications(root)?;
        let mut pending = Vec::new();
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("StorageUnavailable: lister les reprises: {error}"))?
        {
            let entry =
                entry.map_err(|error| format!("StorageUnavailable: entrée reprise: {error}"))?;
            if entry.path().extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let mut plan: CleanupPlan = serde_json::from_slice(
                &fs::read(entry.path())
                    .map_err(|error| format!("StorageCorrupt: lire la reprise: {error}"))?,
            )
            .map_err(|error| format!("StorageCorrupt: reprise JSON: {error}"))?;
            if !plan.published && recover_published_cleanup_successor(root, &mut plan)? {
                plan.published = true;
                write_cleanup_plan(root, &plan)?;
            }
            if !plan.published {
                continue;
            }
            let remaining = cleanup_remaining(&plan);
            let preserved = cleanup_preserved(root, &plan);
            if remaining.is_empty() && preserved.is_empty() {
                continue;
            }
            pending.push(ReplacementCleanupInfo {
                cleanup_id: plan.cleanup_id,
                successor: plan.successor,
                remaining,
                preserved,
                last_error: plan.last_error,
            });
        }
        pending.sort_by(|a, b| a.cleanup_id.cmp(&b.cleanup_id));
        Ok(pending)
    }

    pub fn resume_replacement_cleanup(root: &Path, cleanup_id: &str) -> Result<(), String> {
        let _lock = Self::lock_publications(root)?;
        let mut plan = read_cleanup_plan(root, cleanup_id)?;
        if !plan.published && recover_published_cleanup_successor(root, &mut plan)? {
            plan.published = true;
            write_cleanup_plan(root, &plan)?;
        }
        if !plan.published {
            return Err("CleanupNotPublished: le nouveau traitement n'est pas publié".into());
        }
        match run_cleanup_plan_locked(root, &mut plan) {
            Ok(()) => Ok(()),
            Err(error) => {
                plan.last_error = Some(error.clone());
                write_cleanup_plan(root, &plan)?;
                Err(error)
            }
        }
    }
}

pub(super) fn cleanup_plans_path(root: &Path) -> PathBuf {
    root.join(".whisper-publications")
        .join("replacement-cleanups")
}

pub(super) fn cleanup_plan_path(root: &Path, cleanup_id: &str) -> PathBuf {
    cleanup_plans_path(root).join(format!("{cleanup_id}.json"))
}

pub(super) fn read_cleanup_plan(root: &Path, cleanup_id: &str) -> Result<CleanupPlan, String> {
    if cleanup_id.is_empty()
        || !cleanup_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("InvalidInput: identifiant de nettoyage invalide".into());
    }
    serde_json::from_slice(
        &fs::read(cleanup_plan_path(root, cleanup_id))
            .map_err(|error| format!("StorageUnavailable: lire la reprise: {error}"))?,
    )
    .map_err(|error| format!("StorageCorrupt: reprise de nettoyage: {error}"))
}

pub(super) fn write_cleanup_plan(root: &Path, plan: &CleanupPlan) -> Result<(), String> {
    if root
        .canonicalize()
        .map_err(|error| format!("CleanupUnsafePath: destination: {error}"))?
        .to_string_lossy()
        != plan.destination
    {
        return Err("CleanupUnsafePath: destination de reprise divergente".into());
    }
    let directory = cleanup_plans_path(root);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("StorageUnavailable: dossier de reprise: {error}"))?;
    write_replace_synced(
        &cleanup_plan_path(root, &plan.cleanup_id),
        &serde_json::to_vec(plan).map_err(|error| error.to_string())?,
    )
}

fn cleanup_remaining(plan: &CleanupPlan) -> Vec<String> {
    plan.targets
        .iter()
        .flat_map(|target| target.objects.iter().chain(target.container.iter()))
        .filter(|object| object.owned && !object.removed)
        .map(|object| {
            object.error.as_ref().map_or_else(
                || object.relative_path.clone(),
                |error| format!("{} ({error})", object.relative_path),
            )
        })
        .collect()
}

pub(super) fn cleanup_targets_match_intent(
    intent: &[CleanupTarget],
    plan: &[CleanupTarget],
) -> bool {
    intent.len() == plan.len()
        && intent.iter().zip(plan).all(|(expected, actual)| {
            if expected.treatment != actual.treatment
                || expected.source_sha256 != actual.source_sha256
                || expected.ancestors != actual.ancestors
                || !cleanup_container_matches(
                    expected.container.as_ref(),
                    actual.container.as_ref(),
                )
            {
                return false;
            }

            let mut expected_objects = expected.objects.iter();
            let mut matched_expected = 0;
            let mut actual_paths = std::collections::HashSet::new();
            for actual_object in &actual.objects {
                if !actual_paths.insert(&actual_object.relative_path) {
                    return false;
                }
                if let Some(expected_object) = expected_objects.clone().next()
                    && expected_object.relative_path == actual_object.relative_path
                    && expected_object.identity == actual_object.identity
                    && expected_object.sha256 == actual_object.sha256
                    && expected_object.owned == actual_object.owned
                {
                    expected_objects.next();
                    matched_expected += 1;
                } else if actual_object.owned {
                    // A plan may gain late, unowned entries for reporting, but
                    // it must never gain or replace a deletion target.
                    return false;
                }
            }
            matched_expected == expected.objects.len()
        })
}

fn cleanup_container_matches(
    expected: Option<&CleanupObject>,
    actual: Option<&CleanupObject>,
) -> bool {
    match (expected, actual) {
        (None, None) => true,
        (Some(expected), Some(actual)) => {
            expected.relative_path == actual.relative_path
                && expected.identity == actual.identity
                && expected.sha256 == actual.sha256
                && (expected.owned == actual.owned
                    || (expected.owned && !actual.owned && !actual.removed))
        }
        _ => false,
    }
}

fn cleanup_preserved(root: &Path, plan: &CleanupPlan) -> Vec<String> {
    plan.targets
        .iter()
        .flat_map(|target| target.objects.iter().chain(target.container.iter()))
        .filter(|object| !object.owned && !object.removed)
        .filter(|object| {
            let Ok(path) = safe_cleanup_path(root, &object.relative_path) else {
                return true;
            };
            !matches!(
                fs::symlink_metadata(path),
                Err(ref error) if error.kind() == io::ErrorKind::NotFound
            )
        })
        .map(|object| {
            format!(
                "{} ({})",
                object.relative_path,
                object.error.as_deref().unwrap_or("propriété non vérifiée")
            )
        })
        .collect()
}

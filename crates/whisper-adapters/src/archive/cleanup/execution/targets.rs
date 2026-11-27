use super::*;

#[cfg(windows)]
pub(super) fn remove_cleanup_containers(
    root: &Path,
    plan: &mut CleanupPlan,
    held_ancestors_by_path: &mut std::collections::HashMap<
        String,
        (
            CleanupObjectIdentity,
            crate::windows_file_identity::VerifiedFile,
        ),
    >,
) -> Result<(), String> {
    for target_index in 0..plan.targets.len() {
        let Some(container_snapshot) = plan.targets[target_index].container.clone() else {
            continue;
        };
        if container_snapshot.removed || !container_snapshot.owned {
            continue;
        }
        let path = safe_cleanup_path(root, &container_snapshot.relative_path)?;
        if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            let container = plan.targets[target_index].container.as_mut().unwrap();
            container.removed = true;
            container.error = None;
            write_cleanup_plan(root, plan)?;
            continue;
        }
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("CleanupIdentityChanged: conteneur inaccessible: {error}"))?;
        let expected = Path::new(&plan.destination)
            .canonicalize()
            .map_err(|error| format!("CleanupIdentityChanged: destination: {error}"))?
            .join(&container_snapshot.relative_path);
        if canonical != expected {
            return Err(format!(
                "CleanupUnsafePath: conteneur redirigé {}",
                container_snapshot.relative_path
            ));
        }
        let mut entries = fs::read_dir(&path)
            .map_err(|error| format!("CleanupIdentityChanged: lire conteneur: {error}"))?;
        if entries
            .next()
            .transpose()
            .map_err(|error| {
                format!("CleanupIdentityChanged: lire le contenu du conteneur: {error}")
            })?
            .is_some()
        {
            let container = plan.targets[target_index].container.as_mut().unwrap();
            container.owned = false;
            container.error = Some("contenu non sélectionné présent : conteneur conservé".into());
            write_cleanup_plan(root, plan)?;
            continue;
        }
        let identity = container_snapshot.identity.clone();
        let relative_path = container_snapshot.relative_path.clone();
        let handle = held_ancestors_by_path
            .remove(&relative_path)
            .ok_or_else(|| {
                format!("CleanupIdentityChanged: handle du conteneur absent {relative_path}")
            })?;
        if let Err(error) = handle.1.mark_delete(&runtime_identity(&identity), None) {
            let error = format!("{error}: conteneur {}", relative_path);
            let container = plan.targets[target_index].container.as_mut().unwrap();
            container.error = Some(error.clone());
            plan.last_error = Some(error.clone());
            write_cleanup_plan(root, plan)?;
            return Err(error);
        }
        let container = plan.targets[target_index].container.as_mut().unwrap();
        container.removed = true;
        container.error = None;
        write_cleanup_plan(root, plan)?;
    }
    Ok(())
}

#[cfg(windows)]
pub(super) struct SuccessorFileValidation {
    pub(super) held_files: Vec<crate::windows_file_identity::VerifiedFile>,
    pub(super) manifest: Option<CompleteRecord>,
    pub(super) pending: Option<PendingRecord>,
    pub(super) segments: Option<Vec<u8>>,
}

#[cfg(windows)]
pub(super) fn validate_cleanup_successor_files(
    root: &Path,
    successor_root: &Path,
    successor_path: &Path,
    plan: &CleanupPlan,
) -> Result<SuccessorFileValidation, String> {
    use crate::windows_file_identity::VerifiedFile;

    let expected_successor_names = [
        "manifest.json",
        "transcript.txt",
        "transcript.srt",
        "pending.json",
        "segments.jsonl",
        "CURRENT",
    ];
    let mut held_files = Vec::new();
    let mut manifest = None;
    let mut pending = None;
    let mut segments = None;
    for (index, expected_name) in expected_successor_names.iter().enumerate() {
        let proof = &plan.successor_files[index];
        if proof.relative_path
            != relative_to_root(successor_root, &successor_path.join(expected_name))?
        {
            return Err("CleanupIdentityChanged: chemin de preuve successeur inattendu".into());
        }
        let path = safe_cleanup_path(root, &proof.relative_path)?;
        let mut handle = VerifiedFile::open(&path, false)?;
        handle.verify(&runtime_identity(&proof.identity))?;
        if Some(handle.sha256()?).as_deref() != proof.sha256.as_deref() {
            return Err(format!(
                "CleanupIdentityChanged: preuve successeur divergente {expected_name}"
            ));
        }
        if *expected_name == "CURRENT" && handle.read_all()? != b"manifest.json\n" {
            return Err(
                "CleanupIdentityChanged: CURRENT ne référence pas le manifeste attendu".into(),
            );
        }
        if *expected_name == "manifest.json" {
            let parsed: CompleteRecord =
                serde_json::from_slice(&handle.read_all()?).map_err(|error| {
                    format!("CleanupIdentityChanged: manifeste successeur: {error}")
                })?;
            if parsed.job_id != plan.successor.job_id
                || parsed.generation != plan.successor.generation
                || parsed.source_sha256 != plan.source_sha256
                || parsed.text.path != "transcript.txt"
                || parsed.srt.path != "transcript.srt"
            {
                return Err(
                    "CleanupIdentityChanged: manifeste successeur ne correspond pas".into(),
                );
            }
            manifest = Some(parsed);
        }
        if *expected_name == "pending.json" {
            pending = Some(
                serde_json::from_slice::<PendingRecord>(&handle.read_all()?).map_err(|error| {
                    format!("CleanupIdentityChanged: pending successeur: {error}")
                })?,
            );
        }
        if *expected_name == "segments.jsonl" {
            segments = Some(handle.read_all()?);
        }
        held_files.push(handle);
    }
    Ok(SuccessorFileValidation {
        held_files,
        manifest,
        pending,
        segments,
    })
}

#[cfg(windows)]
pub(super) fn validate_cleanup_successor_records(
    plan: &CleanupPlan,
    manifest: &CompleteRecord,
    pending: &PendingRecord,
    segment_bytes: &[u8],
) -> Result<(), String> {
    if manifest.source_sha256 != plan.source_sha256
        || pending.job_id != plan.successor.job_id
        || pending.generation != plan.successor.generation
        || pending.source_sha256 != plan.source_sha256
    {
        return Err("CleanupIdentityChanged: identité du successeur divergente".into());
    }
    if !segment_bytes.is_empty() && !segment_bytes.ends_with(b"\n") {
        return Err("CleanupIdentityChanged: journal segments tronqué".into());
    }
    let segments = segment_bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            serde_json::from_slice::<SegmentRecord>(line)
                .map_err(|error| format!("CleanupIdentityChanged: journal segments: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if segments.len() as u64 != manifest.segments
        || segments
            .iter()
            .enumerate()
            .any(|(index, segment)| segment.sequence != index as u64 + 1)
    {
        return Err("CleanupIdentityChanged: journal segments incohérent".into());
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn adopt_missing_cleanup_containers(
    root: &Path,
    plan: &mut CleanupPlan,
) -> Result<std::collections::HashSet<String>, String> {
    let mut removed_container_paths = std::collections::HashSet::new();
    for target in &mut plan.targets {
        if let Some(container) = &mut target.container {
            if container.removed {
                removed_container_paths.insert(container.relative_path.clone());
            } else if fs::symlink_metadata(safe_cleanup_path(root, &container.relative_path)?)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                container.removed = true;
                container.error = None;
                removed_container_paths.insert(container.relative_path.clone());
            }
        }
    }
    if !removed_container_paths.is_empty() {
        write_cleanup_plan(root, plan)?;
    }
    Ok(removed_container_paths)
}

#[cfg(windows)]
pub(super) fn hold_cleanup_target_ancestors(
    root: &Path,
    plan: &CleanupPlan,
    removed_container_paths: &std::collections::HashSet<String>,
    held_ancestors_by_path: &mut std::collections::HashMap<
        String,
        (
            CleanupObjectIdentity,
            crate::windows_file_identity::VerifiedFile,
        ),
    >,
) -> Result<(), String> {
    use crate::windows_file_identity::VerifiedFile;

    for target in &plan.targets {
        if target.treatment.destination != plan.destination
            || target.source_sha256 != plan.source_sha256
            || (target.treatment.job_id == plan.successor.job_id
                && target.treatment.generation == plan.successor.generation)
        {
            return Err(
                "CleanupUnsafePath: cible chevauche le successeur ou autre destination".into(),
            );
        }
        if let Some(container) = &target.container
            && !container.removed
        {
            let expected_path = root
                .join("transcriptions")
                .join(format!("{:032x}", target.treatment.job_id.0));
            if !container.identity.is_directory
                || container.sha256.is_some()
                || container.relative_path != relative_to_root(root, &expected_path)?
                || !target.ancestors.iter().any(|ancestor| {
                    ancestor.relative_path == container.relative_path
                        && ancestor.identity == container.identity
                })
            {
                return Err("CleanupIdentityChanged: preuve du conteneur invalide".into());
            }
            let path = safe_cleanup_path(root, &container.relative_path)?;
            let canonical = path.canonicalize().map_err(|error| {
                format!(
                    "CleanupIdentityChanged: conteneur inaccessible {}: {error}",
                    container.relative_path
                )
            })?;
            let canonical_root = Path::new(&plan.destination)
                .canonicalize()
                .map_err(|error| format!("CleanupIdentityChanged: destination: {error}"))?;
            if canonical != canonical_root.join(&container.relative_path) {
                return Err(format!(
                    "CleanupUnsafePath: conteneur redirigé {}",
                    container.relative_path
                ));
            }
        }
        for ancestor in &target.ancestors {
            if removed_container_paths.contains(&ancestor.relative_path) {
                continue;
            }
            if let Some(previous) = held_ancestors_by_path.get(&ancestor.relative_path) {
                if previous.0 != ancestor.identity {
                    return Err(format!(
                        "CleanupIdentityChanged: identités d'ancêtre divergentes {}",
                        ancestor.relative_path
                    ));
                }
                continue;
            }
            let path = safe_cleanup_path(root, &ancestor.relative_path)?;
            let handle = VerifiedFile::open(&path, true)?;
            handle
                .verify(&runtime_identity(&ancestor.identity))
                .map_err(|error| format!("{error}: ancêtre {}", ancestor.relative_path))?;
            held_ancestors_by_path.insert(
                ancestor.relative_path.clone(),
                (ancestor.identity.clone(), handle),
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn verify_cleanup_target_objects(
    root: &Path,
    plan: &mut CleanupPlan,
    held_ancestors_by_path: &std::collections::HashMap<
        String,
        (
            CleanupObjectIdentity,
            crate::windows_file_identity::VerifiedFile,
        ),
    >,
) -> Result<(), String> {
    for target in &mut plan.targets {
        for object in &mut target.objects {
            if object.removed {
                continue;
            }
            let path = safe_cleanup_path(root, &object.relative_path)?;
            if fs::symlink_metadata(&path)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                object.removed = true;
                object.error = None;
                continue;
            }
            let path = safe_cleanup_path(root, &object.relative_path)?;
            let actual =
                crate::windows_file_identity::inspect(&path, object.identity.is_directory)?;
            if identity_snapshot(actual)? != object.identity {
                return Err(format!("CleanupIdentityChanged: {}", object.relative_path));
            }
            if let Some(expected_sha) = &object.sha256
                && hex(&sha256_file(&path)?) != *expected_sha
            {
                return Err(format!(
                    "CleanupIdentityChanged: empreinte modifiée {}",
                    object.relative_path
                ));
            }
        }
        if let Some(container) = &target.container
            && !container.removed
        {
            let Some((identity, _)) = held_ancestors_by_path.get(&container.relative_path) else {
                return Err(format!(
                    "CleanupIdentityChanged: ancêtre du conteneur absent {}",
                    container.relative_path
                ));
            };
            if identity != &container.identity {
                return Err(format!(
                    "CleanupIdentityChanged: identité du conteneur divergente {}",
                    container.relative_path
                ));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn capture_unselected_cleanup_entries(
    root: &Path,
    plan: &mut CleanupPlan,
    held_target_directories: &mut std::collections::HashMap<
        String,
        crate::windows_file_identity::VerifiedFile,
    >,
) -> Result<(), String> {
    use crate::windows_file_identity::VerifiedFile;

    for target in &mut plan.targets {
        let directory = generation_path(root, target.treatment.job_id, target.treatment.generation);
        let directory_relative = relative_to_root(root, &directory)?;
        let directory_proof = target
            .objects
            .iter()
            .find(|object| {
                object.relative_path == directory_relative && object.identity.is_directory
            })
            .ok_or_else(|| "CleanupIdentityChanged: preuve du dossier cible absente".to_owned())?;
        if directory_proof.removed {
            continue;
        }
        let directory_handle = VerifiedFile::open(&directory, true)?;
        directory_handle
            .verify(&runtime_identity(&directory_proof.identity))
            .map_err(|error| format!("{error}: génération {directory_relative}"))?;
        for entry in fs::read_dir(&directory).map_err(|error| {
            format!("CleanupIdentityChanged: inventorier le dossier cible: {error}")
        })? {
            let entry =
                entry.map_err(|error| format!("CleanupIdentityChanged: entrée cible: {error}"))?;
            let relative = relative_to_root(root, &entry.path())?;
            if target
                .objects
                .iter()
                .any(|object| object.relative_path == relative)
            {
                continue;
            }
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            if file_type.is_symlink() {
                return Err(format!(
                    "CleanupUnsafePath: nouvel élément reparse conservé: {relative}"
                ));
            }
            let identity = identity_snapshot(crate::windows_file_identity::inspect(
                &entry.path(),
                file_type.is_dir(),
            )?)?;
            let sha = file_type
                .is_file()
                .then(|| sha256_file(&entry.path()).map(|value| hex(&value)))
                .transpose()?;
            target.objects.push(CleanupObject {
                relative_path: relative.clone(),
                identity,
                sha256: sha,
                owned: false,
                removal_intent: false,
                removed: false,
                error: Some(format!(
                    "élément ajouté après confirmation, conservé: {relative}"
                )),
            });
        }
        held_target_directories.insert(directory_relative, directory_handle);
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn remove_cleanup_target_object(
    root: &Path,
    plan: &mut CleanupPlan,
    target_index: usize,
    object_index: usize,
    held_target_directories: &mut std::collections::HashMap<
        String,
        crate::windows_file_identity::VerifiedFile,
    >,
) -> Result<(), String> {
    use crate::windows_file_identity::delete_if_identity_matches;

    let object = &mut plan.targets[target_index].objects[object_index];
    let path = safe_cleanup_path(root, &object.relative_path)?;
    let result = (|| {
        if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
            return Ok(());
        }
        if object.identity.is_directory {
            // Only the generation directory is included; parent folders are
            // deliberately retained, so no broad recursive removal occurs.
            let handle = held_target_directories
                .remove(&object.relative_path)
                .ok_or_else(|| {
                    "CleanupIdentityChanged: handle du dossier cible absent".to_owned()
                })?;
            handle.mark_delete(&runtime_identity(&object.identity), None)
        } else {
            delete_if_identity_matches(
                &path,
                &runtime_identity(&object.identity),
                object.sha256.as_deref(),
            )
        }
    })();
    match result {
        Ok(()) => {
            object.removed = true;
            object.error = None;
        }
        Err(error) => {
            object.error = Some(error.clone());
            plan.last_error = Some(error.clone());
            write_cleanup_plan(root, plan)?;
            return Err(error);
        }
    }
    write_cleanup_plan(root, plan)
}

#[cfg(windows)]
pub(super) fn remove_cleanup_target_objects(
    root: &Path,
    plan: &mut CleanupPlan,
    held_target_directories: &mut std::collections::HashMap<
        String,
        crate::windows_file_identity::VerifiedFile,
    >,
) -> Result<(), String> {
    for target_index in 0..plan.targets.len() {
        let mut indices: Vec<usize> = (0..plan.targets[target_index].objects.len()).collect();
        indices.sort_by_key(|index| {
            let object = &plan.targets[target_index].objects[*index];
            (
                object.identity.is_directory,
                std::cmp::Reverse(
                    object
                        .relative_path
                        .chars()
                        .filter(|character| matches!(character, '\\' | '/'))
                        .count(),
                ),
            )
        });
        for object_index in indices {
            let object = &plan.targets[target_index].objects[object_index];
            if object.removed || !object.owned {
                continue;
            }
            remove_cleanup_target_object(
                root,
                plan,
                target_index,
                object_index,
                held_target_directories,
            )?;
        }
    }
    Ok(())
}

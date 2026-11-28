use super::*;
use crate::windows_file_identity::inspect;

impl ArchiveStore {
    pub(crate) fn verify_cascade_target(
        root: &Path,
        target: &mut super::super::CleanupTarget,
    ) -> Result<(), String> {
        let _lock = Self::lock_publications(root)?;
        verify_ancestors(root, target)?;
        verify_objects(root, target)?;
        verify_container(root, target)
    }
}

fn verify_ancestors(root: &Path, target: &mut super::super::CleanupTarget) -> Result<(), String> {
    let (ancestors, container) = (&target.ancestors, &mut target.container);
    for ancestor in ancestors {
        if is_removed_container_ancestor(container.as_ref(), &ancestor.relative_path) {
            continue;
        }
        verify_ancestor(root, container, ancestor)?;
    }
    Ok(())
}

fn is_removed_container_ancestor(
    container: Option<&super::super::CleanupObject>,
    relative_path: &str,
) -> bool {
    container.is_some_and(|container| container.relative_path == relative_path && container.removed)
}

fn verify_ancestor(
    root: &Path,
    container: &mut Option<super::super::CleanupObject>,
    ancestor: &super::super::CleanupAncestor,
) -> Result<(), String> {
    let path = safe_cleanup_path(root, &ancestor.relative_path)?;
    let actual = match inspect(&path, true) {
        Ok(actual) => actual,
        Err(_error)
            if target_has_missing_container(container.as_ref(), &ancestor.relative_path, &path) =>
        {
            if let Some(container) = container.as_mut() {
                container.removed = true;
                container.removal_intent = false;
                container.error = Some("absence observée à la reprise".into());
            }
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    if actual.volume_serial != ancestor.identity.volume_serial
        || actual.file_id != ancestor.identity.file_id
        || !actual.is_directory
    {
        return Err(format!(
            "CleanupIdentityChanged: dossier parent remplacé: {}",
            path.display()
        ));
    }
    Ok(())
}

fn target_has_missing_container(
    container: Option<&super::super::CleanupObject>,
    relative_path: &str,
    path: &Path,
) -> bool {
    container.is_some_and(|container| {
        container.relative_path == relative_path
            && fs::symlink_metadata(path)
                .is_err_and(|metadata| metadata.kind() == io::ErrorKind::NotFound)
    })
}

fn verify_objects(root: &Path, target: &mut super::super::CleanupTarget) -> Result<(), String> {
    for object in target
        .objects
        .iter_mut()
        .filter(|object| object.owned && !object.removed)
    {
        verify_object(root, object)?;
    }
    Ok(())
}

fn verify_object(root: &Path, object: &mut super::super::CleanupObject) -> Result<(), String> {
    let path = safe_cleanup_path(root, &object.relative_path)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            object.removed = true;
            object.removal_intent = false;
            object.error = Some("absence observée à la reprise".into());
            return Ok(());
        }
        Err(error) => {
            return Err(format!(
                "CleanupUnverified: vérifier {}: {error}",
                path.display()
            ));
        }
    };
    if metadata.file_type().is_symlink() || metadata.is_dir() != object.identity.is_directory {
        return Err(format!(
            "CleanupIdentityChanged: type divergent: {}",
            path.display()
        ));
    }
    let actual = inspect(&path, object.identity.is_directory)?;
    if actual.volume_serial != object.identity.volume_serial
        || actual.file_id != object.identity.file_id
    {
        return Err(format!(
            "CleanupIdentityChanged: objet remplacé: {}",
            path.display()
        ));
    }
    verify_object_hash(&path, object)
}

fn verify_object_hash(path: &Path, object: &super::super::CleanupObject) -> Result<(), String> {
    if let Some(expected) = object.sha256.as_deref()
        && !hex(&sha256_file(path)?).eq_ignore_ascii_case(expected)
    {
        return Err(format!(
            "CleanupIdentityChanged: contenu modifié: {}",
            path.display()
        ));
    }
    Ok(())
}

fn verify_container(root: &Path, target: &mut super::super::CleanupTarget) -> Result<(), String> {
    let Some(container) = target.container.as_mut() else {
        return Ok(());
    };
    if !container.owned || container.removed {
        return Ok(());
    }
    let path = safe_cleanup_path(root, &container.relative_path)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            container.removed = true;
            container.removal_intent = false;
            container.error = Some("absence observée à la reprise".into());
            return Ok(());
        }
        Err(error) => {
            return Err(format!(
                "CleanupUnverified: vérifier le conteneur {}: {error}",
                path.display()
            ));
        }
    };
    let actual = inspect(&path, true)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_dir()
        || actual.volume_serial != container.identity.volume_serial
        || actual.file_id != container.identity.file_id
    {
        return Err(format!(
            "CleanupIdentityChanged: conteneur remplacé: {}",
            path.display()
        ));
    }
    Ok(())
}

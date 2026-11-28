use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn verified_destination(destination: &Path) -> Result<PathBuf, String> {
    let root = destination
        .canonicalize()
        .map_err(|error| format!("InvalidInput: destination inaccessible: {error}"))?;
    let transcriptions = ensure_transcriptions_directory(&root)?;
    if transcriptions.parent() != Some(root.as_path()) {
        return Err("StorageUnsafePath: le dossier des traitements est redirigé".into());
    }
    Ok(root)
}

pub(super) fn ensure_transcriptions_directory(root: &Path) -> Result<PathBuf, String> {
    let path = root.join("transcriptions");
    fs::create_dir_all(&path)
        .map_err(|error| format!("StorageUnavailable: transcriptions: {error}"))?;
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("StorageUnavailable: transcriptions: {error}"))?;
    if canonical.parent() != Some(root)
        || canonical.file_name().and_then(|name| name.to_str()) != Some("transcriptions")
    {
        return Err("StorageUnsafePath: le dossier des traitements est redirigé".into());
    }
    Ok(canonical)
}

pub(super) fn ensure_managed_directory(root: &Path) -> Result<PathBuf, String> {
    let path = root.join("whisper-audio");
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("StorageUnsafePath: le dossier audio géré est un lien".into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&path)
                .map_err(|error| format!("StorageUnavailable: dossier audio géré: {error}"))?;
        }
        Err(error) => return Err(format!("StorageUnavailable: dossier audio géré: {error}")),
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("StorageUnavailable: dossier audio géré: {error}"))?;
    if canonical.parent() != Some(root)
        || canonical.file_name().and_then(|name| name.to_str()) != Some("whisper-audio")
    {
        return Err("StorageUnsafePath: le dossier audio géré est redirigé".into());
    }
    Ok(canonical)
}

pub(super) fn managed_audio_path(
    root: &Path,
    job_id: JobId,
    generation: Generation,
    extension: &str,
) -> Result<PathBuf, String> {
    if !matches!(extension.to_ascii_lowercase().as_str(), "wav" | "mp3") {
        return Err("StorageCorrupt: extension audio géré invalide".into());
    }
    Ok(ensure_managed_directory(root)?.join(format!(
        "audio-{:032x}-{}.{}",
        job_id.0,
        generation.get(),
        extension.to_ascii_lowercase()
    )))
}

pub(super) fn managed_audio_staging_path(
    root: &Path,
    job_id: JobId,
    generation: Generation,
    extension: &str,
) -> Result<PathBuf, String> {
    Ok(managed_audio_path(root, job_id, generation, extension)?
        .with_extension(format!("{extension}.staging")))
}

pub(super) fn operation_directory(root: &Path) -> Result<PathBuf, String> {
    validate_publication_metadata_directory(root)?;
    let parent = root.join(".whisper-publications");
    if !path_exists(&parent)? {
        return Ok(parent.join("managed-audio-operations"));
    }
    if fs::symlink_metadata(&parent).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("StorageUnsafePath: dossier Whisper publications redirigé".into());
    }
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| format!("StorageCorrupt: dossier Whisper publications: {error}"))?;
    if canonical_parent.parent() != Some(root) {
        return Err("StorageUnsafePath: dossier Whisper publications redirigé".into());
    }
    let path = canonical_parent.join("managed-audio-operations");
    if !path_exists(&path)? {
        return Ok(path);
    }
    if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("StorageUnsafePath: journal des copies redirigé".into());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("StorageCorrupt: journal des copies: {error}"))?;
    if canonical.parent() != Some(canonical_parent.as_path()) {
        return Err("StorageUnsafePath: journal des copies redirigé".into());
    }
    Ok(canonical)
}

pub(super) fn validate_publication_metadata_directory(root: &Path) -> Result<(), String> {
    let directory = root.join(".whisper-publications");
    if path_exists(&directory)? {
        let metadata = fs::symlink_metadata(&directory)
            .map_err(|error| format!("StorageUnsafePath: dossier publications: {error}"))?;
        let canonical = directory
            .canonicalize()
            .map_err(|error| format!("StorageUnsafePath: dossier publications: {error}"))?;
        if metadata.file_type().is_symlink() || canonical.parent() != Some(root) {
            return Err("StorageUnsafePath: dossier publications redirigé".into());
        }
    }
    let lock = root.join(".whisper-publications.lock");
    if path_exists(&lock)? {
        let metadata = fs::symlink_metadata(&lock)
            .map_err(|error| format!("StorageUnsafePath: verrou publications: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("StorageUnsafePath: verrou publications lié vers un autre fichier".into());
        }
    }
    Ok(())
}

pub(super) fn operation_path(
    root: &Path,
    job_id: JobId,
    generation: Generation,
) -> Result<PathBuf, String> {
    let parent = operation_directory(root)?;
    if !path_exists(&parent)? {
        fs::create_dir(&parent)
            .map_err(|error| format!("StorageUnavailable: journal des copies: {error}"))?;
    }
    let parent = operation_directory(root)?;
    Ok(parent.join(format!("{:032x}-{}.json", job_id.0, generation.get())))
}

pub(super) fn verified_managed_file(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let parent = ensure_managed_directory(root)?;
    if path.parent() != Some(parent.as_path()) {
        return Err("StorageUnsafePath: le fichier copié n’est pas dans le dossier géré".into());
    }
    if path_exists(path)? {
        let metadata = fs::symlink_metadata(path)
            .map_err(|error| format!("StorageUnsafePath: inspecter copie audio: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("StorageUnsafePath: la copie audio n’est pas un fichier régulier".into());
        }
    }
    Ok(path.to_path_buf())
}

pub(super) fn write_record(path: &Path, record: &ManagedCopyRecord) -> Result<(), String> {
    verify_regular_file(path, "journal de copie")?;
    let temporary = unique_temporary_path(path);
    let bytes = serde_json::to_vec(record)
        .map_err(|error| format!("StorageUnavailable: encoder préparation de copie: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("StorageUnavailable: écrire préparation de copie: {error}"))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| {
            format!("StorageUnavailable: synchroniser préparation de copie: {error}")
        })?;
    drop(file);
    fs::rename(&temporary, path)
        .map_err(|error| format!("StorageUnavailable: installer préparation de copie: {error}"))
}

pub(super) fn create_record_without_replace(
    path: &Path,
    record: &ManagedCopyRecord,
) -> Result<(), String> {
    let temporary = unique_temporary_path(path);
    let bytes = serde_json::to_vec(record)
        .map_err(|error| format!("StorageUnavailable: encoder préparation de copie: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("StorageUnavailable: écrire préparation de copie: {error}"))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| {
            format!("StorageUnavailable: synchroniser préparation de copie: {error}")
        })?;
    drop(file);
    if let Err(error) = fs::hard_link(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "StorageUnavailable: installer préparation de copie: {error}"
        ));
    }
    fs::remove_file(&temporary).map_err(|error| {
        format!("StorageUnavailable: retirer le lien temporaire du journal: {error}")
    })
}

fn unique_temporary_path(path: &Path) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    path.with_file_name(format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("record"),
        std::process::id(),
        nonce
    ))
}

pub(super) fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("StorageUnavailable: inspecter le chemin: {error}")),
    }
}

pub(super) fn verify_regular_file(path: &Path, description: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("StorageUnsafePath: {description}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "StorageUnsafePath: {description} n’est pas un fichier régulier"
        ));
    }
    Ok(())
}

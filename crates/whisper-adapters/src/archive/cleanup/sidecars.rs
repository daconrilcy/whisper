use super::super::{
    CleanupObject, CompleteRecord, InstalledExportOwnership, Path, fs, hex,
    persisted_file_identity, sha256_file,
};
use super::proofs::{identity_snapshot, relative_to_root};

pub(super) fn verify_owned_export_sidecars(
    root: &Path,
    directory: &Path,
    candidate: &whisper_core::ports::PublishedImport,
    manifest: &CompleteRecord,
    ownership: Option<&InstalledExportOwnership>,
    objects: &mut [CleanupObject],
) -> Result<(), String> {
    let Some(basename) = candidate.export_basename.as_deref() else {
        return Ok(());
    };
    for (extension, expected_sha, expected_identity) in [
        (
            "txt",
            manifest.text.sha256.as_str(),
            ownership.and_then(|record| record.text_temporary_identity.as_deref()),
        ),
        (
            "srt",
            manifest.srt.sha256.as_str(),
            ownership.and_then(|record| record.srt_temporary_identity.as_deref()),
        ),
    ] {
        let paths = [
            directory.join(format!("export.{extension}.install.pending")),
            directory.join(format!("export.{extension}.pending")),
        ];
        for path in paths {
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!(
                        "CleanupUnverified: inspecter sidecar {}: {error}",
                        path.display()
                    ));
                }
            };
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!(
                    "CleanupUnverified: sidecar non régulier: {}",
                    path.display()
                ));
            }
            let record = ownership.filter(|record| {
                record.version == 3
                    && record.job_id == candidate.job_id
                    && record.generation == candidate.generation
                    && record.source_sha256 == candidate.source_sha256
                    && record.export_basename == basename
                    && record.text_sha256 == manifest.text.sha256
                    && record.srt_sha256 == manifest.srt.sha256
            });
            let Some(expected_identity) = expected_identity.filter(|_| record.is_some()) else {
                return Err(format!(
                    "CleanupUnverified: sidecar présent sans preuve d’ownership v3: {}",
                    path.display()
                ));
            };
            let actual_identity = persisted_file_identity(&path)?;
            let actual_sha = hex(&sha256_file(&path)?);
            if actual_identity != expected_identity || actual_sha != expected_sha {
                return Err(format!(
                    "CleanupUnverified: identité ou contenu divergent pour le sidecar {}",
                    path.display()
                ));
            }
            let relative = relative_to_root(root, &path)?;
            let object = objects
                .iter_mut()
                .find(|object| object.relative_path == relative)
                .ok_or_else(|| "CleanupUnverified: sidecar absent du plan d’objets".to_owned())?;
            object.identity =
                identity_snapshot(crate::windows_file_identity::inspect(&path, false)?)?;
            object.sha256 = Some(actual_sha);
            object.owned = true;
            object.error = None;
        }
    }
    Ok(())
}

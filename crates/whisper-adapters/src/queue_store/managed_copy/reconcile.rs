use super::*;
use std::io::copy;

pub(super) fn reconcile_managed_copy_entry(
    root: &Path,
    entry_path: &Path,
    store: &mut QueueStore,
    registry_root: Option<&Path>,
) -> Result<(), String> {
    verify_regular_file(entry_path, "journal de copie")?;
    let mut record: ManagedCopyRecord = serde_json::from_slice(
        &fs::read(entry_path)
            .map_err(|error| format!("StorageCorrupt: lire préparation de copie: {error}"))?,
    )
    .map_err(|error| format!("StorageCorrupt: préparation de copie: {error}"))?;
    validate_managed_copy_record(root, entry_path, &record)?;
    let queue_contains_identity = store.entries().iter().any(|queued| {
        queued.request.job_id == record.request.job_id
            && queued.request.generation == record.request.generation
    });
    if !queue_contains_identity
        && store.identity_is_terminal(record.request.job_id, record.request.generation)
        && record.stage != ManagedCopyStage::Failed
    {
        record.stage = ManagedCopyStage::Queued;
        record.failure =
            Some("La copie a déjà été retirée ou consommée; elle ne sera pas recréée.".into());
        return write_record(entry_path, &record);
    }
    match record.stage {
        ManagedCopyStage::Queued => validate_record_installed_copy(root, &record),
        ManagedCopyStage::Failed => Ok(()),
        _ => {
            if let Err(error) =
                reconcile_record(root, entry_path, &mut record, store, registry_root)
            {
                record.stage = ManagedCopyStage::Failed;
                record.failure = Some(error);
                write_record(entry_path, &record)?;
            }
            Ok(())
        }
    }
}

fn validate_managed_copy_record(
    root: &Path,
    entry_path: &Path,
    record: &ManagedCopyRecord,
) -> Result<(), String> {
    let extension = Path::new(&record.source_path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    let expected_path = operation_path(root, record.request.job_id, record.request.generation)?;
    let expected_managed_path = managed_audio_path(
        root,
        record.request.job_id,
        record.request.generation,
        extension,
    )?;
    let expected_staged_path = managed_audio_staging_path(
        root,
        record.request.job_id,
        record.request.generation,
        extension,
    )?;
    if record.version != MANAGED_COPY_VERSION
        || expected_path != entry_path
        || verified_destination(Path::new(&record.request.destination))? != root
        || expected_managed_path.to_string_lossy() != record.managed_path
        || expected_staged_path.to_string_lossy() != record.staged_path
        || record.request.source_path != record.managed_path
        || record
            .request
            .source_sha256
            .as_ref()
            .map(hex_sha256)
            .as_deref()
            != Some(record.source_sha256.to_ascii_lowercase().as_str())
        || record
            .request
            .source_samples
            .is_none_or(|samples| samples == 0)
        || !valid_persisted_identity(&record.source_file_identity)
        || match record.stage {
            ManagedCopyStage::Prepared => record.staged_file_identity.is_some(),
            ManagedCopyStage::Staged | ManagedCopyStage::Copied | ManagedCopyStage::Queued => {
                record
                    .staged_file_identity
                    .as_deref()
                    .is_none_or(|identity| !valid_persisted_identity(identity))
            }
            ManagedCopyStage::Failed => false,
        }
    {
        return Err("StorageCorrupt: identité ou chemin de préparation de copie invalide".into());
    }
    Ok(())
}

pub(super) fn reconcile_record(
    root: &Path,
    record_path: &Path,
    record: &mut ManagedCopyRecord,
    store: &mut QueueStore,
    registry_root: Option<&Path>,
) -> Result<(), String> {
    if record.version != MANAGED_COPY_VERSION {
        return Err("StorageCorrupt: version de préparation de copie non prise en charge".into());
    }
    if mark_retired_copy(record_path, record, store)? {
        return Ok(());
    }
    if matches!(
        record.stage,
        ManagedCopyStage::Queued | ManagedCopyStage::Failed
    ) {
        return Ok(());
    }
    let target = verified_managed_file(root, Path::new(&record.managed_path))?;
    let staged = verified_managed_file(root, Path::new(&record.staged_path))?;
    let expected = record.source_sha256.to_ascii_lowercase();
    if record.stage == ManagedCopyStage::Prepared {
        prepare_copy_stage(record_path, record, &target, &staged, &expected)?;
    }
    if record.stage == ManagedCopyStage::Staged {
        install_copy_stage(record_path, record, &target, &staged, &expected)?;
    } else {
        verify_installed_copy(record, &target, &staged, &expected)?;
    }
    enqueue_managed_copy(root, record_path, record, store, registry_root)
}

fn mark_retired_copy(
    record_path: &Path,
    record: &mut ManagedCopyRecord,
    store: &QueueStore,
) -> Result<bool, String> {
    let has_entry = store.entries().iter().any(|entry| {
        entry.request.job_id == record.request.job_id
            && entry.request.generation == record.request.generation
    });
    if has_entry || !store.identity_is_terminal(record.request.job_id, record.request.generation) {
        return Ok(false);
    }
    record.stage = ManagedCopyStage::Queued;
    record.failure =
        Some("La copie a déjà été retirée ou consommée; elle ne sera pas recréée.".into());
    write_record(record_path, record)?;
    Ok(true)
}

fn prepare_copy_stage(
    record_path: &Path,
    record: &mut ManagedCopyRecord,
    target: &Path,
    staged: &Path,
    expected: &str,
) -> Result<(), String> {
    if path_exists(target)? || path_exists(staged)? {
        return Err("StorageUnsafePath: une copie existe avant sa préparation durable".into());
    }
    let source = Path::new(&record.source_path)
        .canonicalize()
        .map_err(|error| {
            format!("SourceMissing: la copie préparée ne peut pas être reprise: {error}")
        })?;
    verify_regular_file(&source, "audio source")?;
    if crate::archive::persisted_file_identity(&source)? != record.source_file_identity {
        return Err("SourceChanged: identité de l’audio source modifiée avant la copie".into());
    }
    verify_digest(&source, expected)?;
    copy_to_managed_file(&source, staged, expected)?;
    let staged_identity = crate::archive::persisted_file_identity(staged)?;
    if staged_identity == record.source_file_identity {
        return Err("StorageUnsafePath: la préparation pointe vers l’audio original".into());
    }
    record.staged_file_identity = Some(staged_identity);
    #[cfg(windows)]
    {
        let identity = crate::windows_file_identity::inspect(staged, false)?;
        record.staged_windows_file_identity = Some(format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ));
    }
    #[cfg(not(windows))]
    {
        record.staged_windows_file_identity = None;
    }
    record.stage = ManagedCopyStage::Staged;
    write_record(record_path, record)
}

fn install_copy_stage(
    record_path: &Path,
    record: &mut ManagedCopyRecord,
    target: &Path,
    staged: &Path,
    expected: &str,
) -> Result<(), String> {
    verify_staged_file(record, staged, expected)?;
    if path_exists(target)? {
        if !staged_proves_installed_target(target, staged, record, expected)? {
            return Err(
                "StorageUnsafePath: fichier de copie présent sans preuve d’installation".into(),
            );
        }
    } else {
        fs::hard_link(staged, target).map_err(|error| {
            format!("StorageUnavailable: installer la copie audio sans écrasement: {error}")
        })?;
        if !staged_proves_installed_target(target, staged, record, expected)? {
            return Err("StorageUnsafePath: identité de la copie installée non vérifiée".into());
        }
    }
    record.stage = ManagedCopyStage::Copied;
    record.failure = None;
    write_record(record_path, record)
}

fn verify_installed_copy(
    record: &ManagedCopyRecord,
    target: &Path,
    staged: &Path,
    expected: &str,
) -> Result<(), String> {
    if staged_proves_installed_target(target, staged, record, expected)? {
        Ok(())
    } else {
        Err("StorageUnsafePath: la copie installée ne correspond plus à sa preuve".into())
    }
}

fn enqueue_managed_copy(
    root: &Path,
    record_path: &Path,
    record: &mut ManagedCopyRecord,
    store: &mut QueueStore,
    registry_root: Option<&Path>,
) -> Result<(), String> {
    if let Some(entry) = store.entries.values().find(|entry| {
        entry.request.job_id == record.request.job_id
            && entry.request.generation == record.request.generation
    }) {
        if entry.request != record.request {
            return Err(
                "StorageCorrupt: l’identifiant de copie existe avec une autre demande".into(),
            );
        }
    } else {
        if let Some(registry_root) = registry_root {
            register_managed_copy_admission(root, registry_root, record)?;
        }
        store.enqueue(record.request.clone())?;
    }
    record.stage = ManagedCopyStage::Queued;
    if write_record(record_path, record).is_err() {
        record.stage = ManagedCopyStage::Copied;
    }
    Ok(())
}

fn register_managed_copy_admission(
    root: &Path,
    registry_root: &Path,
    record: &ManagedCopyRecord,
) -> Result<(), String> {
    let path = verified_managed_file(root, Path::new(&record.managed_path))?;
    if crate::archive::persisted_file_identity(&path)?
        != record.staged_file_identity.as_deref().unwrap_or_default()
    {
        return Err(
            "SourceSnapshotMismatch: l’identité de la copie gérée diverge du journal".into(),
        );
    }
    let sha256 = record
        .request
        .source_sha256
        .ok_or_else(|| "SourceSnapshotUnavailable: SHA de la copie gérée absent".to_owned())?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    #[cfg(windows)]
    let identity = {
        let identity = crate::windows_file_identity::inspect(&path, false)?;
        format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        )
    };
    #[cfg(not(windows))]
    let identity = return Err("Unsupported: provenance de copie gérée nécessite Windows".into());
    let created_unix_ms = fs::metadata(&path)
        .ok()
        .and_then(|metadata| metadata.created().ok())
        .and_then(|created| created.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis());
    let source_path = path
        .canonicalize()
        .map_err(|error| format!("SourceUnavailable: canoniser la copie gérée: {error}"))?
        .to_string_lossy()
        .into_owned();
    let destination = record.request.destination.clone();
    crate::source_provenance::register_admission(
        registry_root,
        crate::source_provenance::SourceAdmission {
            file_identity: Some(identity),
            source_file_sha256: Some(sha256.clone()),
            created_unix_ms,
            creation_after_activation_candidate: false,
            source_path,
            source_sha256: sha256,
            destination,
            job_id: record.request.job_id,
            generation: record.request.generation,
        },
    )
}

fn verify_staged_file(
    record: &ManagedCopyRecord,
    staged: &Path,
    expected: &str,
) -> Result<(), String> {
    verify_regular_file(staged, "copie audio préparée")?;
    verify_digest(staged, expected)?;
    let expected_identity = record
        .staged_file_identity
        .as_deref()
        .ok_or_else(|| "StorageCorrupt: identité durable de préparation absente".to_owned())?;
    let actual_identity = crate::archive::persisted_file_identity(staged)?;
    if actual_identity != expected_identity || actual_identity == record.source_file_identity {
        return Err(
            "StorageUnsafePath: identité du fichier préparé modifiée ou alias de la source".into(),
        );
    }
    Ok(())
}

fn valid_persisted_identity(identity: &str) -> bool {
    identity.len() == 64 && identity.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn staged_proves_installed_target(
    target: &Path,
    staged: &Path,
    record: &ManagedCopyRecord,
    expected: &str,
) -> Result<bool, String> {
    if !path_exists(staged)? {
        return Ok(false);
    }
    verify_regular_file(target, "copie audio gérée")?;
    verify_digest(target, expected)?;
    verify_staged_file(record, staged, expected)?;
    if crate::archive::persisted_file_identity(target)?
        != record.staged_file_identity.as_deref().unwrap_or_default()
    {
        return Ok(false);
    }
    let same_as_staged = same_file::is_same_file(target, staged)
        .map_err(|error| format!("StorageUnavailable: comparer la copie préparée: {error}"))?;
    Ok(same_as_staged)
}

pub(super) fn validate_record_installed_copy(
    root: &Path,
    record: &ManagedCopyRecord,
) -> Result<(), String> {
    let target = verified_managed_file(root, Path::new(&record.managed_path))?;
    let staged = verified_managed_file(root, Path::new(&record.staged_path))?;
    if staged_proves_installed_target(
        &target,
        &staged,
        record,
        &record.source_sha256.to_ascii_lowercase(),
    )? {
        Ok(())
    } else {
        Err("StorageUnsafePath: la copie installée ne correspond plus à sa preuve".into())
    }
}

fn copy_to_managed_file(source: &Path, target: &Path, expected: &str) -> Result<(), String> {
    let mut input = File::open(source).map_err(|error| format!("SourceMissing: {error}"))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| format!("StorageUnavailable: préparer copie audio: {error}"))?;
    copy(&mut input, &mut output)
        .and_then(|_| output.sync_all())
        .map_err(|error| format!("StorageUnavailable: copier audio: {error}"))?;
    verify_digest(target, expected)
}

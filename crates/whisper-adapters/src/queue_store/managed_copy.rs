use super::*;
use whisper_core::ports::ImportRequest;
#[path = "managed_copy/paths.rs"]
mod paths;
use paths::*;
#[path = "managed_copy/reconcile.rs"]
mod reconcile;
use reconcile::{reconcile_managed_copy_entry, reconcile_record, validate_record_installed_copy};

#[cfg(test)]
#[path = "managed_copy/tests.rs"]
mod tests;

pub(super) fn verified_destination_for_cascade(destination: &Path) -> Result<PathBuf, String> {
    verified_destination(destination)
}

pub(super) fn open_and_reconcile(
    destination: &Path,
    registry_root: Option<&Path>,
) -> Result<QueueStore, String> {
    let root = verified_destination(destination)?;
    validate_publication_metadata_directory(&root)?;
    let _lock = crate::archive::ArchiveStore::lock_publications(&root)?;
    validate_publication_metadata_directory(&root)?;
    let mut store = QueueStore::open_without_reconcile(&root)?;
    store.reconcile_managed_copies_locked(&root, registry_root)?;
    Ok(store)
}

const MANAGED_COPY_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum ManagedCopyStage {
    Prepared,
    Staged,
    Copied,
    Queued,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct ManagedCopyRecord {
    version: u32,
    source_job_id: JobId,
    source_generation: Generation,
    source_path: String,
    source_sha256: String,
    source_file_identity: String,
    staged_path: String,
    staged_file_identity: Option<String>,
    #[serde(default)]
    staged_windows_file_identity: Option<String>,
    managed_path: String,
    request: ImportRequest,
    stage: ManagedCopyStage,
    failure: Option<String>,
}

#[cfg(windows)]
pub(crate) struct CascadeManagedCopyHandles {
    record: Option<ManagedCopyRecord>,
    files: [Option<crate::windows_file_identity::VerifiedFile>; 2],
    journal: Option<crate::windows_file_identity::VerifiedFile>,
    temporary_journals: Vec<crate::windows_file_identity::VerifiedFile>,
}

#[cfg(not(windows))]
pub(crate) struct CascadeManagedCopyHandles;

#[cfg(test)]
pub(super) fn purge_for_cascade(
    destination: &Path,
    job_id: JobId,
    generation: Generation,
) -> Result<(), String> {
    let mut handles = preflight_for_cascade(destination, job_id, generation)?;
    purge_for_cascade_with_handles(destination, job_id, generation, &mut handles)
}

pub(super) fn purge_for_cascade_with_handles(
    destination: &Path,
    job_id: JobId,
    generation: Generation,
    handles: &mut CascadeManagedCopyHandles,
) -> Result<(), String> {
    let root = verified_destination(destination)?;
    #[cfg(not(windows))]
    {
        let _ = (root, job_id, generation, handles);
        return Err("Unsupported: le retrait de copie gérée exige les handles Windows".into());
    }
    #[cfg(windows)]
    {
        let Some(record) = handles.record.as_ref() else {
            return Ok(());
        };
        if record.request.job_id != job_id
            || record.request.generation != generation
            || Path::new(&record.request.destination)
                .canonicalize()
                .ok()
                .as_deref()
                != Some(root.as_path())
        {
            return Err("StorageCorrupt: journal de copie d’une autre identité".into());
        }
        let expected_sha = record.source_sha256.as_str();
        let _expected_file_id = record.staged_file_identity.as_deref().ok_or_else(|| {
            "StorageUnavailable: identité durable de copie manquante; aucun fichier effacé"
                .to_owned()
        })?;
        let expected_windows_id =
            record
                .staged_windows_file_identity
                .as_deref()
                .ok_or_else(|| {
                    "StorageUnavailable: FileId durable de copie manquant; aucun fichier effacé"
                        .to_owned()
                })?;
        for index in 0..handles.files.len() {
            let Some(mut handle) = handles.files[index].take() else {
                continue;
            };
            let path = if index == 0 {
                &record.managed_path
            } else {
                &record.staged_path
            };
            handle.verify(&parse_windows_identity(expected_windows_id)?)?;
            if !handle.sha256()?.eq_ignore_ascii_case(expected_sha) {
                return Err(
                    "StorageUnsafePath: copie gérée remplacée ou modifiée; aucun fichier effacé"
                        .into(),
                );
            }
            handle.mark_delete(
                &parse_windows_identity(expected_windows_id)?,
                Some(expected_sha),
            )?;
        }
        let mut journal = handles
            .journal
            .take()
            .ok_or_else(|| "StorageUnsafePath: handle du journal de copie absent".to_owned())?;
        let actual: ManagedCopyRecord = serde_json::from_slice(&journal.read_all()?)
            .map_err(|error| format!("StorageCorrupt: journal de copie: {error}"))?;
        if &actual != record {
            return Err("StorageUnsafePath: journal de copie changé; aucun fichier effacé".into());
        }
        let identity = journal.identity.clone();
        for mut temporary in std::mem::take(&mut handles.temporary_journals) {
            temporary.verify(&identity)?;
            let temporary_sha = temporary.sha256()?;
            temporary.mark_delete(&identity, Some(&temporary_sha))?;
        }
        journal.mark_delete(&identity, None)?;
        remove_empty_cascade_directories(&root)
    }
}

fn remove_empty_cascade_directories(root: &Path) -> Result<(), String> {
    for directory in [
        root.join("whisper-audio"),
        root.join(".whisper-publications/managed-audio-operations"),
        root.join(".whisper-publications"),
    ] {
        remove_empty_directory(&directory)?;
    }
    Ok(())
}

fn remove_empty_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "StorageUnavailable: vérifier le dossier géré après retrait: {error}"
        )),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err("StorageUnsafePath: le dossier géré a été remplacé pendant le retrait".into())
        }
        Ok(_) => {
            let parent = path
                .parent()
                .ok_or_else(|| "StorageUnsafePath: parent du dossier géré absent".to_owned())?
                .canonicalize()
                .map_err(|error| format!("StorageUnavailable: vérifier le parent géré: {error}"))?;
            let canonical = path.canonicalize().map_err(|error| {
                format!("StorageUnavailable: vérifier le dossier géré: {error}")
            })?;
            if canonical.parent() != Some(parent.as_path())
                || canonical.file_name() != path.file_name()
            {
                return Err("StorageUnsafePath: dossier géré redirigé".into());
            }
            match fs::remove_dir(canonical) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(format!(
                    "StorageUnavailable: retirer le dossier géré vide: {error}"
                )),
            }
        }
    }
}

pub(super) fn preflight_for_cascade(
    destination: &Path,
    job_id: JobId,
    generation: Generation,
) -> Result<CascadeManagedCopyHandles, String> {
    #[cfg(not(windows))]
    {
        let _ = (destination, job_id, generation);
        return Err("Unsupported: le préflight de copie exige les handles Windows".into());
    }
    #[cfg(windows)]
    preflight_cascade_copy_inner(destination, job_id, generation)
}

pub(super) fn verify_absent_after_cascade(
    root: &Path,
    job_id: JobId,
    generation: Generation,
) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = (root, job_id, generation);
        Err("Unsupported: la vérification de copie exige Windows".into())
    }
    #[cfg(windows)]
    {
        let journal =
            operation_directory(root)?.join(format!("{:032x}-{}.json", job_id.0, generation.get()));
        if path_exists(&journal)? {
            return Err("CascadeRescanFailed: journal de copie gérée toujours présent".into());
        }
        let operation_directory = operation_directory(root)?;
        if path_exists(&operation_directory)? {
            let prefix = format!(".{}.", journal.file_name().unwrap().to_string_lossy());
            for entry in fs::read_dir(&operation_directory)
                .map_err(|error| format!("StorageUnavailable: rescanner journaux gérés: {error}"))?
            {
                let entry = entry.map_err(|error| {
                    format!("StorageUnavailable: rescanner journal temporaire: {error}")
                })?;
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| is_managed_copy_temporary_name(name, &prefix))
                {
                    return Err(
                        "CascadeRescanFailed: lien temporaire du journal de copie toujours présent"
                            .into(),
                    );
                }
            }
        }
        let directory = root.join("whisper-audio");
        for extension in ["wav", "mp3"] {
            let audio = directory.join(format!(
                "audio-{:032x}-{}.{}",
                job_id.0,
                generation.get(),
                extension
            ));
            let stage = audio.with_extension(format!("{extension}.staging"));
            if path_exists(&audio)? || path_exists(&stage)? {
                return Err("CascadeRescanFailed: copie audio gérée toujours présente".into());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn preflight_cascade_copy_inner(
    destination: &Path,
    job_id: JobId,
    generation: Generation,
) -> Result<CascadeManagedCopyHandles, String> {
    use crate::windows_file_identity::VerifiedFile;
    let root = verified_destination(destination)?;
    let directory = operation_directory(&root)?;
    let record_path = directory.join(format!("{:032x}-{}.json", job_id.0, generation.get()));
    if !path_exists(&record_path)? {
        return Ok(CascadeManagedCopyHandles {
            record: None,
            files: [None, None],
            journal: None,
            temporary_journals: Vec::new(),
        });
    }
    verify_regular_file(&record_path, "journal de copie")?;
    let record: ManagedCopyRecord = serde_json::from_slice(
        &fs::read(&record_path)
            .map_err(|error| format!("StorageCorrupt: journal de copie: {error}"))?,
    )
    .map_err(|error| format!("StorageCorrupt: journal de copie: {error}"))?;
    if record.request.job_id != job_id
        || record.request.generation != generation
        || Path::new(&record.request.destination)
            .canonicalize()
            .ok()
            .as_deref()
            != Some(root.as_path())
    {
        return Err("StorageCorrupt: journal de copie d’une autre identité".into());
    }
    let expected_sha = record.source_sha256.as_str();
    let expected_windows_id = record
        .staged_windows_file_identity
        .as_deref()
        .ok_or_else(|| {
            "StorageUnavailable: FileId durable de copie manquant; aucun fichier effacé".to_owned()
        })?;
    let mut files = [None, None];
    for (index, path) in [&record.managed_path, &record.staged_path]
        .iter()
        .enumerate()
    {
        let path = Path::new(path);
        if path_exists(path)? {
            let verified_path = verified_managed_file(&root, path)?;
            if crate::archive::persisted_file_identity(&verified_path)?
                != record.staged_file_identity.as_deref().unwrap_or_default()
            {
                return Err(
                    "StorageUnsafePath: copie gérée remplacée; aucun fichier effacé".into(),
                );
            }
            let expected = parse_windows_identity(expected_windows_id)?;
            let mut handle = VerifiedFile::open_cascade(&verified_path, false)?;
            handle.verify(&expected)?;
            if !handle.sha256()?.eq_ignore_ascii_case(expected_sha) {
                return Err("StorageUnsafePath: contenu de la copie gérée divergent".into());
            }
            files[index] = Some(handle);
        }
    }
    let mut journal = VerifiedFile::open_cascade(&record_path, false)?;
    let journal_bytes = journal.read_all()?;
    if serde_json::from_slice::<ManagedCopyRecord>(&journal_bytes)
        .map_err(|error| format!("StorageCorrupt: journal de copie: {error}"))?
        != record
    {
        return Err("StorageUnsafePath: journal de copie changé; aucun fichier effacé".into());
    }
    let temporary_journals = preflight_owned_temporary_journals(
        &directory,
        &record_path,
        &journal.identity,
        &journal_bytes,
    )?;
    Ok(CascadeManagedCopyHandles {
        record: Some(record),
        files,
        journal: Some(journal),
        temporary_journals,
    })
}

#[cfg(windows)]
fn preflight_owned_temporary_journals(
    directory: &Path,
    journal_path: &Path,
    identity: &crate::windows_file_identity::FileIdentity,
    expected_bytes: &[u8],
) -> Result<Vec<crate::windows_file_identity::VerifiedFile>, String> {
    use crate::windows_file_identity::VerifiedFile;
    let prefix = format!(
        ".{}.",
        journal_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "StorageCorrupt: nom du journal de copie invalide".to_owned())?
    );
    let mut handles = Vec::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("StorageUnavailable: lister journaux temporaires: {error}"))?
    {
        let entry = entry
            .map_err(|error| format!("StorageUnavailable: lire un journal temporaire: {error}"))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_managed_copy_temporary_name(&name, &prefix) {
            continue;
        }
        let metadata = entry
            .file_type()
            .map_err(|error| format!("StorageUnavailable: type de journal temporaire: {error}"))?;
        if metadata.is_symlink() || !metadata.is_file() {
            return Err("StorageUnsafePath: journal temporaire remplacé".into());
        }
        let mut handle = VerifiedFile::open_cascade(&entry.path(), false)?;
        handle.verify(identity)?;
        if handle.read_all()? != expected_bytes {
            return Err("StorageUnsafePath: lien temporaire de journal divergent".into());
        }
        handles.push(handle);
    }
    Ok(handles)
}

#[cfg(windows)]
fn is_managed_copy_temporary_name(name: &str, prefix: &str) -> bool {
    let Some(suffix) = name
        .strip_prefix(prefix)
        .and_then(|name| name.strip_suffix(".tmp"))
    else {
        return false;
    };
    let Some((process, nonce)) = suffix.split_once('.') else {
        return false;
    };
    !process.is_empty()
        && !nonce.is_empty()
        && process.bytes().all(|byte| byte.is_ascii_digit())
        && nonce.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(windows)]
fn parse_windows_identity(
    value: &str,
) -> Result<crate::windows_file_identity::FileIdentity, String> {
    use crate::windows_file_identity::FileIdentity;
    let (volume, file) = value
        .split_once(':')
        .ok_or_else(|| "StorageCorrupt: FileId copie mal formé".to_owned())?;
    if file.len() != 32 {
        return Err("StorageCorrupt: FileId copie mal formé".into());
    }
    let mut file_id = [0_u8; 16];
    for (index, byte) in file_id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&file[index * 2..index * 2 + 2], 16)
            .map_err(|_| "StorageCorrupt: FileId copie mal formé".to_owned())?;
    }
    let volume_serial = u64::from_str_radix(volume, 16)
        .map_err(|_| "StorageCorrupt: volume copie mal formé".to_owned())?;
    Ok(FileIdentity {
        volume_serial,
        file_id,
        is_directory: false,
    })
}

struct VerifiedAudioSource {
    path: PathBuf,
    sha256: [u8; 32],
    sha256_hex: String,
    file_identity: String,
    extension: String,
}

impl QueueStore {
    pub(super) fn open_and_reconcile(destination: &Path) -> Result<Self, String> {
        super::managed_copy::open_and_reconcile(destination, None)
    }

    pub(crate) fn duplicate_history_audio(
        destination: &Path,
        source_job_id: JobId,
        source_generation: Generation,
        source_path: &str,
        expected_source_sha256: &str,
        request: ImportRequest,
    ) -> Result<Vec<QueueEntry>, String> {
        Self::duplicate_history_audio_for_profile(
            destination,
            source_job_id,
            source_generation,
            source_path,
            expected_source_sha256,
            request,
            None,
        )
    }

    pub(crate) fn duplicate_history_audio_for_profile(
        destination: &Path,
        source_job_id: JobId,
        source_generation: Generation,
        source_path: &str,
        expected_source_sha256: &str,
        mut request: ImportRequest,
        registry_root: Option<&Path>,
    ) -> Result<Vec<QueueEntry>, String> {
        let root = verified_destination(destination)?;
        validate_publication_metadata_directory(&root)?;
        let _lock = crate::archive::ArchiveStore::lock_publications(&root)?;
        validate_copy_destination(&root, destination, &request)?;
        let source = verify_duplicate_source(
            &root,
            source_job_id,
            source_generation,
            source_path,
            expected_source_sha256,
        )?;
        let (record_path, mut record, record_exists) = prepare_managed_copy_record(
            &root,
            source_job_id,
            source_generation,
            &source,
            &mut request,
        )?;
        if record_exists {
            write_record(&record_path, &record)?;
        } else {
            create_record_without_replace(&record_path, &record)?;
        }
        let mut store = QueueStore::open_without_reconcile(&root)?;
        if record.stage != ManagedCopyStage::Queued && record.stage != ManagedCopyStage::Failed {
            reconcile_record(&root, &record_path, &mut record, &mut store, registry_root)?;
        }
        Ok(store.entries())
    }

    fn open_without_reconcile(destination: &Path) -> Result<Self, String> {
        let directory = ensure_transcriptions_directory(destination)?;
        let mut store = Self {
            path: directory.join("queue.jsonl"),
            entries: BTreeMap::new(),
            next_sequence: 1,
            next_intent_order: 1,
            retired: HashSet::new(),
        };
        store.replay()?;
        Ok(store)
    }

    fn reconcile_managed_copies_locked(
        &mut self,
        root: &Path,
        registry_root: Option<&Path>,
    ) -> Result<(), String> {
        validate_publication_metadata_directory(root)?;
        let directory = operation_directory(root)?;
        if !directory.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(&directory).map_err(|error| {
            format!("StorageUnavailable: lister les préparations de copie: {error}")
        })? {
            let entry = entry
                .map_err(|error| format!("StorageUnavailable: préparation de copie: {error}"))?;
            if entry
                .file_type()
                .map_err(|error| format!("StorageUnavailable: type de préparation: {error}"))?
                .is_symlink()
            {
                return Err("StorageUnsafePath: journal de copie lié vers un autre fichier".into());
            }
            if entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                != Some("json")
            {
                continue;
            }
            reconcile_managed_copy_entry(root, &entry.path(), self, registry_root)?;
        }
        Ok(())
    }
}

fn validate_copy_destination(
    root: &Path,
    destination: &Path,
    request: &ImportRequest,
) -> Result<(), String> {
    if request.destination != destination.to_string_lossy()
        && Path::new(&request.destination)
            .canonicalize()
            .ok()
            .as_deref()
            != Some(root)
    {
        return Err("InvalidInput: la copie n’appartient pas à la destination demandée".into());
    }
    Ok(())
}

fn verify_duplicate_source(
    root: &Path,
    source_job_id: JobId,
    source_generation: Generation,
    source_path: &str,
    expected_source_sha256: &str,
) -> Result<VerifiedAudioSource, String> {
    let source_entry = Path::new(source_path);
    let source_metadata = fs::symlink_metadata(source_entry)
        .map_err(|error| format!("SourceMissing: audio original inaccessible: {error}"))?;
    if source_metadata.file_type().is_symlink() || !source_metadata.is_file() {
        return Err("StorageUnsafePath: l’audio source n’est pas un fichier régulier".into());
    }
    let original = source_entry
        .canonicalize()
        .map_err(|error| format!("SourceMissing: audio original inaccessible: {error}"))?;
    let actual_sha = crate::archive::sha256_file(&original)?;
    let expected = expected_source_sha256.to_ascii_lowercase();
    if hex_sha256(&actual_sha) != expected {
        return Err("SourceChanged: l’audio original ne correspond plus au traitement".into());
    }
    let entry = crate::archive::ArchiveStore::scan(root)?
        .into_iter()
        .find(|entry| {
            entry.complete
                && entry.job_id == source_job_id
                && entry.generation == source_generation
                && entry
                    .source_sha256
                    .eq_ignore_ascii_case(expected_source_sha256)
        })
        .ok_or_else(|| "SourceChanged: le traitement source n’est plus publié".to_owned())?;
    let archived_path = entry
        .source_path
        .as_deref()
        .and_then(|path| Path::new(path).canonicalize().ok());
    if archived_path.as_deref() != Some(original.as_path()) {
        return Err("SourceChanged: l’audio ne correspond plus au traitement source".into());
    }
    let extension = original
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            extension.eq_ignore_ascii_case("wav") || extension.eq_ignore_ascii_case("mp3")
        })
        .ok_or_else(|| {
            "InvalidInput: seuls les fichiers WAV et MP3 peuvent être dupliqués".to_owned()
        })?
        .to_ascii_lowercase();
    let file_identity = crate::archive::persisted_file_identity(&original)?;
    Ok(VerifiedAudioSource {
        path: original,
        sha256: actual_sha,
        sha256_hex: expected,
        file_identity,
        extension,
    })
}

fn prepare_managed_copy_record(
    root: &Path,
    source_job_id: JobId,
    source_generation: Generation,
    source: &VerifiedAudioSource,
    request: &mut ImportRequest,
) -> Result<(PathBuf, ManagedCopyRecord, bool), String> {
    if request.job_id == source_job_id && request.generation == source_generation {
        return Err(
            "InvalidInput: une copie doit recevoir un nouvel identifiant de traitement".into(),
        );
    }
    request.source_sha256 = Some(source.sha256);
    if request.source_samples.is_none_or(|samples| samples == 0) {
        crate::archive::ArchiveStore::identify_source(request)?;
    }
    let managed_path =
        managed_audio_path(root, request.job_id, request.generation, &source.extension)?;
    request.source_path = managed_path.to_string_lossy().into_owned();
    let record_path = operation_path(root, request.job_id, request.generation)?;
    let record_exists = path_exists(&record_path)?;
    let record = if record_exists {
        verify_regular_file(&record_path, "journal de copie")?;
        let record: ManagedCopyRecord = serde_json::from_slice(
            &fs::read(&record_path)
                .map_err(|error| format!("StorageCorrupt: managed copy journal: {error}"))?,
        )
        .map_err(|error| format!("StorageCorrupt: managed copy journal: {error}"))?;
        if !same_operation(
            &record,
            source_job_id,
            source_generation,
            &source.path,
            &source.sha256_hex,
            &source.file_identity,
            request,
        ) {
            return Err("InvalidInput: cet identifiant de copie désigne une autre demande".into());
        }
        if record.stage == ManagedCopyStage::Failed {
            return Err(record
                .failure
                .clone()
                .unwrap_or_else(|| "StorageUnavailable: copie précédente échouée".into()));
        }
        if record.stage == ManagedCopyStage::Queued {
            validate_record_installed_copy(root, &record)?;
        }
        record
    } else {
        if path_exists(&managed_path)? {
            return Err(
                "StorageUnsafePath: une entrée existe déjà pour cet identifiant de copie".into(),
            );
        }
        ManagedCopyRecord {
            version: MANAGED_COPY_VERSION,
            source_job_id,
            source_generation,
            source_path: source.path.to_string_lossy().into_owned(),
            source_sha256: source.sha256_hex.clone(),
            source_file_identity: source.file_identity.clone(),
            staged_path: managed_audio_staging_path(
                root,
                request.job_id,
                request.generation,
                &source.extension,
            )?
            .to_string_lossy()
            .into_owned(),
            staged_file_identity: None,
            staged_windows_file_identity: None,
            managed_path: managed_path.to_string_lossy().into_owned(),
            request: request.clone(),
            stage: ManagedCopyStage::Prepared,
            failure: None,
        }
    };
    Ok((record_path, record, record_exists))
}

fn same_operation(
    record: &ManagedCopyRecord,
    source_job_id: JobId,
    source_generation: Generation,
    source: &Path,
    expected: &str,
    source_file_identity: &str,
    request: &ImportRequest,
) -> bool {
    let same_original = Path::new(&record.source_path)
        .canonicalize()
        .ok()
        .as_deref()
        == Some(source);
    record.version == MANAGED_COPY_VERSION
        && record.source_job_id == source_job_id
        && record.source_generation == source_generation
        && record.source_sha256.eq_ignore_ascii_case(expected)
        && record.source_file_identity == source_file_identity
        && same_original
        && record.request.job_id == request.job_id
        && record.request.generation == request.generation
        && record.request.destination == request.destination
        && record.request.model_path == request.model_path
        && record.request.model_sha256 == request.model_sha256
        && record.request.config == request.config
        && record.request.strategy == request.strategy
        && record.request.source_sha256 == request.source_sha256
        && record.request.source_samples == request.source_samples
}

fn digest_matches(path: &Path, expected: &str) -> bool {
    crate::archive::sha256_file(path).is_ok_and(|sha| hex_sha256(&sha) == expected)
}

fn verify_digest(path: &Path, expected: &str) -> Result<(), String> {
    if digest_matches(path, expected) {
        Ok(())
    } else {
        Err("SourceChanged: l’audio ne correspond pas au SHA-256 attendu".into())
    }
}

fn hex_sha256(sha: &[u8; 32]) -> String {
    sha.iter().map(|byte| format!("{byte:02x}")).collect()
}

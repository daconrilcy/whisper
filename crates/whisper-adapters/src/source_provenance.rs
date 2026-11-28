//! Durable source references used to prove the scope of a cascade removal.

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use whisper_core::{Generation, JobId};

mod paths;
mod reservations;
use paths::{canonical_existing_directory, canonical_existing_file};
pub(crate) use reservations::{
    release_reservation, reservations, reserve_cascade_scope, reserve_identity,
    transfer_reservation,
};

const INDEX_VERSION: u32 = 1;
const INDEX_FILE: &str = "cascade-source-index.json";
const LOCK_FILE: &str = "cascade-source-index.lock";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct SourceAdmission {
    pub(crate) file_identity: Option<String>,
    /// Digest of the bytes at `source_path`, distinct from a logical stream
    /// digest such as the indexed PCM parts used by unified microphone capture.
    #[serde(default)]
    pub(crate) source_file_sha256: Option<String>,
    pub(crate) created_unix_ms: Option<u128>,
    pub(crate) creation_after_activation_candidate: bool,
    pub(crate) source_path: String,
    pub(crate) source_sha256: String,
    pub(crate) destination: String,
    pub(crate) job_id: JobId,
    pub(crate) generation: Generation,
}

pub(crate) struct SourceAdmissionGuard {
    _file: File,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct SourceIndex {
    version: u32,
    activated_unix_ms: u128,
    #[serde(default)]
    profile_coverage_complete: bool,
    known_destinations: Vec<String>,
    admissions: Vec<SourceAdmission>,
    #[serde(default)]
    reservations: Vec<SourceReservation>,
    #[serde(default)]
    destination_reservations: Vec<DestinationReservation>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct SourceReservation {
    file_identity: String,
    operation: whisper_core::ports::OperationIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct DestinationReservation {
    destination: String,
    operation: whisper_core::ports::OperationIdentity,
}

pub(crate) fn initialize(registry_root: &Path) -> Result<(), String> {
    initialize_with_destinations(registry_root, &[])
}

pub(crate) fn initialize_current_profile(registry_root: &Path) -> Result<(), String> {
    let destinations = default_destination_paths();
    initialize_current_profile_with_destinations(registry_root, &destinations)
}

pub(crate) fn initialize_current_profile_with_destinations(
    registry_root: &Path,
    destinations: &[std::path::PathBuf],
) -> Result<(), String> {
    initialize_with_destinations(registry_root, destinations)
}

fn initialize_with_destinations(
    registry_root: &Path,
    known_destinations: &[std::path::PathBuf],
) -> Result<(), String> {
    let fresh_profile = profile_has_no_prior_business_state(registry_root, known_destinations)?;
    update(registry_root, |index| {
        if index.is_none() {
            let now = now_unix_ms()?;
            *index = Some(SourceIndex {
                version: INDEX_VERSION,
                activated_unix_ms: now,
                profile_coverage_complete: fresh_profile,
                known_destinations: Vec::new(),
                admissions: Vec::new(),
                reservations: Vec::new(),
                destination_reservations: Vec::new(),
            });
        }
        Ok(())
    })
}

pub(crate) fn profile_coverage_complete(registry_root: &Path) -> Result<bool, String> {
    with_index(registry_root, |index| Ok(index.profile_coverage_complete))
}

fn profile_has_no_prior_business_state(
    registry_root: &Path,
    known_destinations: &[std::path::PathBuf],
) -> Result<bool, String> {
    let settings_directory = registry_root.parent();
    let whisper_root = settings_directory.and_then(Path::parent);
    let has_legacy_settings = [
        settings_directory.map(|path| path.join("settings.json")),
        whisper_root.map(|path| path.join("settings.json")),
    ]
    .into_iter()
    .flatten()
    .any(|path| path_exists_or_uncertain(&path));
    let has_prior_registry = directory_has_entries_or_uncertain(registry_root);
    let has_prior_default_destination = known_destinations
        .iter()
        .any(|path| !destination_is_fresh_or_absent(path));
    Ok(!has_legacy_settings && !has_prior_registry && !has_prior_default_destination)
}

fn default_destination_paths() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = std::env::var("WHISPER_L04_NORMAL_RUN_ARCHIVE")
        .ok()
        .filter(|path| !path.trim().is_empty())
    {
        paths.push(std::path::PathBuf::from(path));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        paths.push(std::path::PathBuf::from(format!(
            r"{profile}\Documents\WhisperTranscriptions"
        )));
    }
    paths
}

fn path_exists_or_uncertain(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

fn destination_is_fresh_or_absent(path: &Path) -> bool {
    if !path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::CurDir | std::path::Component::ParentDir
            )
        })
    {
        return false;
    }

    let mut current = std::path::PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if matches!(component, std::path::Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || is_reparse_point(&metadata) => {
                return false;
            }
            Ok(metadata) if !metadata.is_dir() => return false,
            Ok(_) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && !matches!(component, std::path::Component::RootDir) =>
            {
                return true;
            }
            Err(_) => return false,
        }
    }
    match fs::read_dir(path) {
        Ok(mut entries) => matches!(entries.next(), None),
        Err(_) => false,
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn directory_has_entries_or_uncertain(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

pub(crate) fn activated_unix_ms(registry_root: &Path) -> Result<u128, String> {
    with_index(registry_root, |index| Ok(index.activated_unix_ms))
}

pub(crate) fn register_admission(
    registry_root: &Path,
    admission: SourceAdmission,
) -> Result<(), String> {
    register_admission_with_outcome(registry_root, admission).map(|_| ())
}

pub(crate) fn register_admission_with_outcome(
    registry_root: &Path,
    mut admission: SourceAdmission,
) -> Result<bool, String> {
    admission.destination = canonical_existing_directory(&admission.destination)?;
    admission.source_path = canonical_existing_file(&admission.source_path)?;
    if let Some(expected) = admission.source_file_sha256.as_deref() {
        if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("SourceProvenanceUnavailable: invalid source file digest".into());
        }
        let actual = crate::archive::sha256_file(Path::new(&admission.source_path))?;
        let actual = actual
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if !actual.eq_ignore_ascii_case(expected) {
            return Err("SourceProvenanceConflict: source file digest changed".into());
        }
    }
    let activated = activated_unix_ms(registry_root)?;
    admission.creation_after_activation_candidate = admission.file_identity.is_some()
        && admission
            .created_unix_ms
            .is_some_and(|created| created > activated);
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        if index
            .destination_reservations
            .iter()
            .any(|reservation| reservation.destination == admission.destination)
        {
            return Err("Busy: la destination est réservée par une suppression en cascade".into());
        }
        if admission.file_identity.as_deref().is_some_and(|identity| {
            index
                .reservations
                .iter()
                .any(|reservation| reservation.file_identity == identity)
        }) {
            return Err("Busy: l’audio est réservé par une suppression en cascade".into());
        }
        if !index
            .known_destinations
            .iter()
            .any(|destination| destination == &admission.destination)
        {
            index.known_destinations.push(admission.destination.clone());
            index.known_destinations.sort();
        }
        if let Some(existing) = index.admissions.iter().find(|existing| {
            existing.destination == admission.destination
                && existing.job_id == admission.job_id
                && existing.generation == admission.generation
        }) {
            return if existing == &admission {
                Ok(false)
            } else {
                Err("SourceProvenanceConflict: treatment identity already has different source proof".into())
            };
        }
        index.admissions.push(admission);
        index.admissions.sort_by(|left, right| {
            left.destination
                .cmp(&right.destination)
                .then(left.job_id.0.cmp(&right.job_id.0))
                .then(left.generation.cmp(&right.generation))
        });
        Ok(true)
    })
}

pub(crate) fn remove_treatment_admission(
    registry_root: &Path,
    destination: &str,
    job_id: JobId,
    generation: Generation,
    source_sha256: &str,
) -> Result<(), String> {
    let destination = canonical_existing_directory(destination)?;
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        index.admissions.retain(|admission| {
            !(admission.destination == destination
                && admission.job_id == job_id
                && admission.generation == generation
                && admission.source_sha256.eq_ignore_ascii_case(source_sha256))
        });
        Ok(())
    })
}

pub(crate) fn ensure_admission_unreserved(
    registry_root: &Path,
    source_path: &str,
    destination: &str,
) -> Result<(), String> {
    let guard = lock_admissions(registry_root)?;
    ensure_admission_unreserved_with_guard(&guard, registry_root, source_path, destination)
}

pub(crate) fn lock_admissions(registry_root: &Path) -> Result<SourceAdmissionGuard, String> {
    Ok(SourceAdmissionGuard {
        _file: lock(registry_root)?,
    })
}

pub(crate) fn ensure_admission_unreserved_with_guard(
    _guard: &SourceAdmissionGuard,
    registry_root: &Path,
    source_path: &str,
    destination: &str,
) -> Result<(), String> {
    let source_path = canonical_existing_file(source_path)?;
    let destination = canonical_existing_directory(destination)?;
    #[cfg(windows)]
    let file_identity = {
        let identity = crate::windows_file_identity::inspect(Path::new(&source_path), false)?;
        Some(format!(
            "{:016x}:{}",
            identity.volume_serial,
            identity
                .file_id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ))
    };
    #[cfg(not(windows))]
    let file_identity: Option<String> = None;
    let index = read_index(registry_root)?;
    if index
        .destination_reservations
        .iter()
        .any(|reservation| reservation.destination == destination)
    {
        return Err("Busy: la destination est réservée par une suppression en cascade".into());
    }
    if file_identity.as_deref().is_some_and(|identity| {
        index
            .reservations
            .iter()
            .any(|reservation| reservation.file_identity == identity)
    }) {
        return Err("Busy: l’audio est réservé par une suppression en cascade".into());
    }
    Ok(())
}

pub(crate) fn admissions_for_identity(
    registry_root: &Path,
    file_identity: &str,
) -> Result<Vec<SourceAdmission>, String> {
    with_index(registry_root, |index| {
        Ok(index
            .admissions
            .iter()
            .filter(|admission| admission.file_identity.as_deref() == Some(file_identity))
            .cloned()
            .collect())
    })
}

pub(crate) fn admission_for_treatment(
    registry_root: &Path,
    destination: &str,
    job_id: JobId,
    generation: Generation,
    source_sha256: &str,
) -> Result<Option<SourceAdmission>, String> {
    let destination = canonical_existing_directory(destination)?;
    with_index(registry_root, |index| {
        Ok(index
            .admissions
            .iter()
            .find(|admission| {
                admission.destination == destination
                    && admission.job_id == job_id
                    && admission.generation == generation
                    && admission.source_sha256.eq_ignore_ascii_case(source_sha256)
            })
            .cloned())
    })
}

pub(crate) fn all_admissions(
    registry_root: &Path,
) -> Result<(Vec<String>, Vec<SourceAdmission>), String> {
    with_index(registry_root, |index| {
        Ok((index.known_destinations.clone(), index.admissions.clone()))
    })
}

pub(crate) fn remove_identity_admissions(
    registry_root: &Path,
    file_identity: &str,
) -> Result<(), String> {
    update(registry_root, |index| {
        let index = index.as_mut().ok_or_else(|| {
            "SourceProvenanceUnavailable: source index was not initialized at startup".to_owned()
        })?;
        index
            .admissions
            .retain(|admission| admission.file_identity.as_deref() != Some(file_identity));
        Ok(())
    })
}

/// Reports only whether stored creation observations are candidate evidence.
/// It does not attest the file identity, trust the timestamp against tampering,
/// or prove that a destination outside this index has no prior reference.
pub(crate) fn identity_has_post_activation_candidates(
    registry_root: &Path,
    file_identity: &str,
) -> Result<bool, String> {
    with_index(registry_root, |index| {
        let matching = index
            .admissions
            .iter()
            .filter(|admission| admission.file_identity.as_deref() == Some(file_identity))
            .collect::<Vec<_>>();
        Ok(!matching.is_empty()
            && matching
                .iter()
                .all(|admission| admission.creation_after_activation_candidate))
    })
}

fn with_index<T>(
    registry_root: &Path,
    read: impl FnOnce(&SourceIndex) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = lock(registry_root)?;
    read(&read_index(registry_root)?)
}

fn update<T>(
    registry_root: &Path,
    mutate: impl FnOnce(&mut Option<SourceIndex>) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = lock(registry_root)?;
    let mut index = read_optional_index(registry_root)?;
    let result = mutate(&mut index)?;
    if let Some(index) = index {
        write_index(registry_root, &index)?;
    }
    Ok(result)
}

fn read_index(registry_root: &Path) -> Result<SourceIndex, String> {
    read_optional_index(registry_root)?.ok_or_else(|| {
        "SourceProvenanceUnavailable: cascade source index has not been initialized".into()
    })
}

fn read_optional_index(registry_root: &Path) -> Result<Option<SourceIndex>, String> {
    let path = registry_root.join(INDEX_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "SourceProvenanceUnavailable: read source index: {error}"
            ));
        }
    };
    let index: SourceIndex = serde_json::from_slice(&bytes)
        .map_err(|error| format!("SourceProvenanceCorrupt: source index: {error}"))?;
    if index.version != INDEX_VERSION
        || index
            .known_destinations
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
    {
        return Err("SourceProvenanceCorrupt: unsupported or unordered source index".into());
    }
    Ok(Some(index))
}

fn write_index(registry_root: &Path, index: &SourceIndex) -> Result<(), String> {
    let bytes = serde_json::to_vec(index)
        .map_err(|error| format!("SourceProvenanceUnavailable: encode index: {error}"))?;
    let path = registry_root.join(INDEX_FILE);
    let temporary = registry_root.join(format!("{INDEX_FILE}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)
        .map_err(|error| format!("SourceProvenanceUnavailable: create index temp: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("SourceProvenanceUnavailable: persist index: {error}"))?;
    drop(file);
    fs::rename(&temporary, &path)
        .map_err(|error| format!("SourceProvenanceUnavailable: install index: {error}"))
}

fn lock(registry_root: &Path) -> Result<File, String> {
    fs::create_dir_all(registry_root)
        .map_err(|error| format!("SourceProvenanceUnavailable: create registry: {error}"))?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(registry_root.join(LOCK_FILE))
        .map_err(|error| format!("SourceProvenanceUnavailable: open lock: {error}"))?;
    file.lock()
        .map_err(|error| format!("SourceProvenanceUnavailable: lock index: {error}"))?;
    Ok(file)
}

fn now_unix_ms() -> Result<u128, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .map_err(|error| format!("SourceProvenanceUnavailable: system time: {error}"))
}

#[cfg(test)]
#[path = "source_provenance/tests.rs"]
mod tests;

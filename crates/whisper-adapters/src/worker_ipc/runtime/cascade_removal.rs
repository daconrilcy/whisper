use super::*;
use serde::{Deserialize, Serialize};
use std::io::Write;

const CASCADE_PLAN_VERSION: u32 = 1;
const CASCADE_PROCESS_LOCK: &str = "cascade-removal-process.lock";

pub(super) fn acquire_cascade_process_guard(registry_root: &Path) -> Result<std::fs::File, String> {
    let path = registry_root.join(CASCADE_PROCESS_LOCK);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| format!("StorageUnavailable: ouvrir le verrou cascade: {error}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("Busy: un autre processus traite déjà une suppression en cascade".into())
        }
        Err(std::fs::TryLockError::Error(error)) => {
            Err(format!("StorageUnavailable: verrou cascade: {error}"))
        }
    }
}

impl ImportRuntime {
    pub(super) fn ensure_cascade_process_guard(&mut self) -> Result<(), String> {
        if self.cascade_process_guard.is_some() {
            return Ok(());
        }
        let root = self.snapshot_registry_root.as_deref().ok_or_else(|| {
            "SourceProvenanceUnavailable: registre settings non configuré".to_owned()
        })?;
        self.cascade_process_guard = Some(acquire_cascade_process_guard(root)?);
        Ok(())
    }
}

#[cfg(windows)]
type HeldOriginal = Option<crate::windows_file_identity::VerifiedFile>;
#[cfg(not(windows))]
type HeldOriginal = Option<()>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct CascadePlan {
    version: u32,
    #[serde(default)]
    journal_operation: Option<whisper_core::ports::OperationIdentity>,
    request: whisper_core::ports::CascadeRemovalRequest,
    view: whisper_core::ports::CascadeRemovalView,
    source_file_identity: Option<String>,
    original_sha256: Option<String>,
    treatments: Vec<crate::archive::CleanupTarget>,
    queued: Vec<whisper_core::ports::TreatmentIdentity>,
    #[serde(default)]
    source_bindings: Vec<whisper_core::ports::TreatmentIdentity>,
    #[serde(default)]
    next_source_binding: usize,
    #[serde(default)]
    source_binding_intent: bool,
    #[serde(default)]
    source_bindings_captured: bool,
    next_target: usize,
    next_queue_target: usize,
    #[serde(default)]
    queue_remove_intent: bool,
    confirmed: bool,
    original_delete_intent: bool,
    original_deleted: bool,
    #[serde(default)]
    resume_confirmation: bool,
}

impl CascadePlan {
    pub(super) fn journal_operation(&self) -> whisper_core::ports::OperationIdentity {
        self.journal_operation.unwrap_or(self.view.operation)
    }
}

mod admission;
mod execution;
mod recovery;
#[cfg(test)]
mod tests;

fn persist_cascade_plan_at(registry_root: &Path, plan: &CascadePlan) -> Result<(), String> {
    let directory = registry_root.join("cascade-removals");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("StorageUnavailable: créer l’état cascade: {error}"))?;
    let target = cascade_plan_path(&directory, plan.journal_operation());
    let temporary = target.with_extension("json.pending");
    let bytes = serde_json::to_vec(plan)
        .map_err(|error| format!("StorageUnavailable: encoder le plan cascade: {error}"))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)
        .map_err(|error| format!("StorageUnavailable: écrire le plan cascade: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("StorageUnavailable: synchroniser le plan cascade: {error}"))?;
    drop(file);
    std::fs::rename(&temporary, &target)
        .map_err(|error| format!("StorageUnavailable: installer le plan cascade: {error}"))
}

fn remove_cascade_plan_at(
    registry_root: &Path,
    operation: whisper_core::ports::OperationIdentity,
) -> Result<(), String> {
    let path = cascade_plan_path(&registry_root.join("cascade-removals"), operation);
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "StorageUnavailable: retirer le plan annulé: {error}"
        )),
    }
}

fn blocked_plan(
    request: whisper_core::ports::CascadeRemovalRequest,
    operation: whisper_core::ports::OperationIdentity,
    reason: String,
) -> CascadePlan {
    CascadePlan {
        version: CASCADE_PLAN_VERSION,
        journal_operation: Some(operation),
        view: whisper_core::ports::CascadeRemovalView {
            operation,
            stage: whisper_core::ports::CascadeRemovalStage::Blocked,
            original_path: request.source_path.clone(),
            original_will_be_removed: false,
            original_present: false,
            treatment_count: 0,
            destinations: vec![request.target.destination.clone()],
            completed_targets: 0,
            remaining_targets: 0,
            can_resume: false,
            reason: Some(reason),
        },
        request,
        source_file_identity: None,
        original_sha256: None,
        treatments: Vec::new(),
        queued: Vec::new(),
        source_bindings: Vec::new(),
        next_source_binding: 0,
        source_binding_intent: false,
        source_bindings_captured: false,
        next_target: 0,
        next_queue_target: 0,
        queue_remove_intent: false,
        confirmed: false,
        original_delete_intent: false,
        original_deleted: false,
        resume_confirmation: false,
    }
}

fn canonical_path(path: &str) -> Result<String, String> {
    Path::new(path)
        .canonicalize()
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|error| format!("SourceUnavailable: canonicaliser le chemin: {error}"))
}

fn hex_identity(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn reserve_operation_identity(
    registry_root: &Path,
) -> Result<whisper_core::ports::OperationIdentity, String> {
    let directory = registry_root.join("cascade-removals");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("StorageUnavailable: créer le registre cascade: {error}"))?;
    let base = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("StorageUnavailable: horloge cascade: {error}"))?
        .as_nanos()
        ^ u128::from(std::process::id());
    for offset in 0..1024_u128 {
        let operation = whisper_core::ports::OperationIdentity {
            job_id: JobId(base.wrapping_add(offset)),
            generation: Generation::first(),
        };
        let marker = directory.join(format!(
            "{:032x}-{}.reserve",
            operation.job_id.0,
            operation.generation.get()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker)
        {
            Ok(file) => {
                file.sync_all().map_err(|error| {
                    format!("StorageUnavailable: réserver l’identité cascade: {error}")
                })?;
                return Ok(operation);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "StorageUnavailable: réserver l’identité cascade: {error}"
                ));
            }
        }
    }
    Err("StorageUnavailable: identité unique de cascade non disponible".into())
}

fn update_cascade_progress(plan: &mut CascadePlan) {
    plan.view.completed_targets = plan.next_target + plan.next_queue_target;
    plan.view.remaining_targets = plan.treatments.len().saturating_sub(plan.next_target)
        + plan.queued.len().saturating_sub(plan.next_queue_target)
        + usize::from(!plan.original_deleted);
}

fn delete_original_source(plan: &CascadePlan, held: HeldOriginal) -> Result<(), String> {
    let Some(path) = plan.view.original_path.as_deref() else {
        return Err("SourceMissing: chemin de l’audio original absent du plan".into());
    };
    let expected_identity = plan
        .source_file_identity
        .as_deref()
        .ok_or_else(|| "SourceMissing: identité de l’audio original absente du plan".to_owned())?;
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "SourceUnavailable: vérifier l’audio avant retrait: {error}"
            ));
        }
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(
            "CleanupIdentityChanged: le chemin audio n’est plus un fichier régulier".into(),
        );
    }
    #[cfg(windows)]
    {
        let expected = parse_identity(expected_identity)?;
        let handle =
            held.ok_or_else(|| "CleanupIdentityChanged: handle de l’original absent".to_owned())?;
        handle.mark_delete(&expected, plan.original_sha256.as_deref())
    }
    #[cfg(not(windows))]
    {
        let _ = (expected_identity, held);
        Err("Unsupported: le retrait par identité nécessite Windows".into())
    }
}

#[cfg(windows)]
fn preflight_original_source(plan: &CascadePlan) -> Result<HeldOriginal, String> {
    use crate::windows_file_identity::VerifiedFile;
    if plan.original_deleted {
        return Ok(None);
    }
    let path = plan
        .view
        .original_path
        .as_deref()
        .ok_or_else(|| "SourceMissing: chemin de l’audio original absent du plan".to_owned())?;
    let expected_text = plan
        .source_file_identity
        .as_deref()
        .ok_or_else(|| "SourceMissing: identité de l’audio original absente du plan".to_owned())?;
    let expected = parse_identity(expected_text)?;
    if original_is_owned_cascade_object(plan, Path::new(path), expected_text) {
        // The original is already among the verified treatment objects. Holding
        // it a second time as `HeldOriginal` would deny delete sharing on Windows.
        return Ok(None);
    }
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "SourceUnavailable: vérifier l’audio avant retrait: {error}"
        )),
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            let expected_sha = plan.original_sha256.as_deref().ok_or_else(|| {
                "SourceProvenanceIncomplete: SHA-256 de l’original absent; aucune suppression engagée".to_owned()
            })?;
            let mut handle = VerifiedFile::open_cascade(Path::new(path), false)?;
            handle.verify(&expected)?;
            if !handle.sha256()?.eq_ignore_ascii_case(expected_sha) {
                return Err("CleanupIdentityChanged: l’audio original a été remplacé".into());
            }
            Ok(Some(handle))
        }
        Ok(_) => {
            Err("CleanupIdentityChanged: l’audio original n’est plus un fichier régulier".into())
        }
    }
}

#[cfg(windows)]
fn original_is_owned_cascade_object(plan: &CascadePlan, original: &Path, expected: &str) -> bool {
    let Ok(original) = original.canonicalize() else {
        return false;
    };
    plan.treatments.iter().any(|target| {
        target.objects.iter().any(|object| {
            if !object.owned || object.removed || object.identity.is_directory {
                return false;
            }
            let identity = format!(
                "{:016x}:{}",
                object.identity.volume_serial,
                hex_identity(&object.identity.file_id)
            );
            if identity != expected {
                return false;
            }
            Path::new(&target.treatment.destination)
                .join(&object.relative_path)
                .canonicalize()
                .is_ok_and(|path| path == original)
        })
    })
}

#[cfg(not(windows))]
fn preflight_original_source(_plan: &CascadePlan) -> Result<HeldOriginal, String> {
    Err("Unsupported: le préflight de l’original nécessite Windows".into())
}

#[cfg(windows)]
fn parse_identity(value: &str) -> Result<crate::windows_file_identity::FileIdentity, String> {
    use crate::windows_file_identity::FileIdentity;
    let (volume, file) = value
        .split_once(':')
        .ok_or_else(|| "SourceProvenanceCorrupt: identité source mal formée".to_owned())?;
    let volume_serial = u64::from_str_radix(volume, 16)
        .map_err(|_| "SourceProvenanceCorrupt: volume mal formé".to_owned())?;
    if file.len() != 32 {
        return Err("SourceProvenanceCorrupt: FileId mal formé".into());
    }
    let mut file_id = [0_u8; 16];
    for (index, byte) in file_id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&file[index * 2..index * 2 + 2], 16)
            .map_err(|_| "SourceProvenanceCorrupt: FileId mal formé".to_owned())?;
    }
    Ok(FileIdentity {
        volume_serial,
        file_id,
        is_directory: false,
    })
}

fn cascade_plan_path(
    directory: &Path,
    operation: whisper_core::ports::OperationIdentity,
) -> PathBuf {
    directory.join(format!(
        "{:032x}-{}.json",
        operation.job_id.0,
        operation.generation.get()
    ))
}

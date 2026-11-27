use serde::{Deserialize, Serialize};
use serde::{Deserializer, Serializer};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use whisper_core::{
    ComputeChoice, Generation, JobId,
    ports::{ImportQueueIntent, ImportRequest},
};

#[path = "queue_store/intents.rs"]
mod intents;
#[path = "queue_store/managed_copy.rs"]
mod managed_copy;
pub(crate) use managed_copy::CascadeManagedCopyHandles;

const QUEUE_LEGACY_SCHEMA: u32 = 1;
const QUEUE_UNIFIED_SCHEMA: u32 = 2;

fn queue_schema(request: &ImportRequest) -> u32 {
    match request.strategy {
        whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1 => QUEUE_LEGACY_SCHEMA,
        whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1 => {
            QUEUE_UNIFIED_SCHEMA
        }
    }
}

fn valid_queue_upsert(version: u32, entry: &QueueEntry) -> bool {
    version == queue_schema(&entry.request)
        && entry.sequence > 0
        && entry.intent.is_some() == entry.intent_order.is_some()
        && entry.intent_order.is_none_or(|order| order > 0)
}

pub use whisper_core::ports::{ImportQueueEntry as QueueEntry, ImportQueueStatus as QueueStatus};

#[derive(Clone, Debug)]
enum QueueRecord {
    Upsert {
        version: u32,
        entry: Box<QueueEntry>,
    },
    Remove {
        version: u32,
        job_id: JobId,
        generation: Generation,
    },
}

#[derive(Serialize, Deserialize)]
struct QueueRecordWire {
    op: String,
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entry: Option<QueueEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job_id: Option<JobId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<Generation>,
}

impl Serialize for QueueRecord {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let wire = match self {
            Self::Upsert { version, entry } => QueueRecordWire {
                op: "upsert".into(),
                version: *version,
                entry: Some((**entry).clone()),
                job_id: None,
                generation: None,
            },
            Self::Remove {
                version,
                job_id,
                generation,
            } => QueueRecordWire {
                op: "remove".into(),
                version: *version,
                entry: None,
                job_id: Some(*job_id),
                generation: Some(*generation),
            },
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for QueueRecord {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = QueueRecordWire::deserialize(deserializer)?;
        match wire.op.as_str() {
            "upsert" => wire
                .entry
                .map(|entry| Self::Upsert {
                    version: wire.version,
                    entry: Box::new(entry),
                })
                .ok_or_else(|| serde::de::Error::missing_field("entry")),
            "remove" => match (wire.job_id, wire.generation) {
                (Some(job_id), Some(generation)) => Ok(Self::Remove {
                    version: wire.version,
                    job_id,
                    generation,
                }),
                _ => Err(serde::de::Error::missing_field("job_id/generation")),
            },
            _ => Err(serde::de::Error::unknown_variant(
                &wire.op,
                &["upsert", "remove"],
            )),
        }
    }
}

/// Append-only durable FIFO. A successful mutation means the journal was synced.
pub struct QueueStore {
    path: PathBuf,
    entries: BTreeMap<u64, QueueEntry>,
    next_sequence: u64,
    next_intent_order: u64,
    retired: HashSet<(JobId, Generation)>,
}

impl QueueStore {
    /// Reads the durable queue without creating directories, opening it for
    /// repair, or changing an incomplete tail. Recovery checks must fail closed
    /// on an unreadable journal rather than making it writable as a side effect.
    pub fn inspect_read_only(destination: impl AsRef<Path>) -> Result<Vec<QueueEntry>, String> {
        let path = destination
            .as_ref()
            .join("transcriptions")
            .join("queue.jsonl");
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("StorageCorrupt: queue inspection: {error}")),
        };
        let mut entries = BTreeMap::<u64, QueueEntry>::new();
        for (line_no, line) in BufReader::new(file).lines().enumerate() {
            let line = line.map_err(|error| {
                format!(
                    "StorageCorrupt: queue inspection line {}: {error}",
                    line_no + 1
                )
            })?;
            let record: QueueRecord = serde_json::from_str(&line).map_err(|error| {
                format!(
                    "StorageCorrupt: queue inspection line {}: {error}",
                    line_no + 1
                )
            })?;
            match record {
                QueueRecord::Upsert { version, entry } if valid_queue_upsert(version, &entry) => {
                    entries.insert(entry.sequence, *entry);
                }
                QueueRecord::Remove {
                    version,
                    job_id,
                    generation,
                } if version == QUEUE_LEGACY_SCHEMA || version == QUEUE_UNIFIED_SCHEMA => entries
                    .retain(|_, entry| {
                        entry.request.job_id != job_id || entry.request.generation != generation
                    }),
                _ => {
                    return Err(format!(
                        "StorageCorrupt: unsupported queue record at line {}",
                        line_no + 1
                    ));
                }
            }
        }
        Ok(entries.into_values().collect())
    }

    pub fn open(destination: impl AsRef<Path>) -> Result<Self, String> {
        let directory = destination.as_ref().join("transcriptions");
        fs::create_dir_all(&directory).map_err(|e| format!("StorageUnavailable: {e}"))?;
        let path = directory.join("queue.jsonl");
        let mut store = Self {
            path,
            entries: BTreeMap::new(),
            next_sequence: 1,
            next_intent_order: 1,
            retired: HashSet::new(),
        };
        store.replay()?;
        Ok(store)
    }

    pub(crate) fn open_and_reconcile_managed_copies(
        destination: impl AsRef<Path>,
    ) -> Result<Self, String> {
        Self::open_and_reconcile(destination.as_ref())
    }

    pub(crate) fn open_and_reconcile_managed_copies_for_profile(
        destination: impl AsRef<Path>,
        registry_root: &Path,
    ) -> Result<Self, String> {
        managed_copy::open_and_reconcile(destination.as_ref(), Some(registry_root))
    }

    pub(crate) fn purge_managed_copy_for_cascade_locked(
        destination: &Path,
        job_id: JobId,
        generation: Generation,
        handles: &mut CascadeManagedCopyHandles,
    ) -> Result<(), String> {
        let root = managed_copy::verified_destination_for_cascade(destination)?;
        managed_copy::purge_for_cascade_with_handles(&root, job_id, generation, handles)
    }

    pub(crate) fn preflight_managed_copy_for_cascade_locked(
        destination: &Path,
        job_id: JobId,
        generation: Generation,
    ) -> Result<CascadeManagedCopyHandles, String> {
        let root = managed_copy::verified_destination_for_cascade(destination)?;
        managed_copy::preflight_for_cascade(&root, job_id, generation)
    }

    pub(crate) fn verify_managed_copy_absent_for_cascade_locked(
        destination: &Path,
        job_id: JobId,
        generation: Generation,
    ) -> Result<(), String> {
        let root = managed_copy::verified_destination_for_cascade(destination)?;
        managed_copy::verify_absent_after_cascade(&root, job_id, generation)
    }

    pub fn entries(&self) -> Vec<QueueEntry> {
        self.entries.values().cloned().collect()
    }

    /// Resolves a durable Turbo queue record to the current verified catalog path in memory.
    pub fn resolve_queued_with_catalog(
        &self,
        job_id: JobId,
        generation: Generation,
        catalog: &crate::model_catalog::CatalogSnapshot,
        known_historical_turbo_path: &str,
    ) -> Result<ImportRequest, String> {
        let first = self
            .oldest_intent()
            .map(|entry| (entry.request.job_id, entry.request.generation));
        if first != Some((job_id, generation)) {
            return Err("InvalidInput: process queued jobs in FIFO order".into());
        }
        let entry = self
            .entries
            .values()
            .find(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
            .ok_or_else(|| "InvalidInput: queue entry no longer exists".to_owned())?;
        if entry.status != QueueStatus::Waiting
            || entry.intent != Some(ImportQueueIntent::Transcribe)
        {
            return Err(
                "InvalidInput: interrupted jobs require an explicit verified resume".into(),
            );
        }
        catalog.bind_turbo_import_request(&entry.request, known_historical_turbo_path)
    }

    pub fn enqueue(&mut self, request: ImportRequest) -> Result<QueueEntry, String> {
        intents::enqueue_with_intent(self, request, None)
    }

    pub fn enqueue_with_intent(
        &mut self,
        request: ImportRequest,
        intent: Option<ImportQueueIntent>,
    ) -> Result<QueueEntry, String> {
        intents::enqueue_with_intent(self, request, intent)
    }

    pub fn set_intent(
        &mut self,
        job_id: JobId,
        generation: Generation,
        intent: Option<ImportQueueIntent>,
    ) -> Result<QueueEntry, String> {
        intents::set_intent(self, job_id, generation, intent)
    }

    pub(crate) fn refuse_interrupted_resume(
        &mut self,
        job_id: JobId,
        generation: Generation,
        resumed_generation: Generation,
    ) -> Result<Option<QueueEntry>, String> {
        intents::refuse_interrupted_resume(self, job_id, generation, resumed_generation)
    }

    pub(crate) fn recover_interrupted_resume(
        &mut self,
        previous_job_id: JobId,
        previous_generation: Generation,
        request: ImportRequest,
    ) -> Result<Option<QueueEntry>, String> {
        intents::recover_interrupted_resume(self, previous_job_id, previous_generation, request)
    }

    pub(crate) fn set_intent_with_request(
        &mut self,
        request: &ImportRequest,
        intent: ImportQueueIntent,
    ) -> Result<QueueEntry, String> {
        intents::set_intent_with_request(
            self,
            request.job_id,
            request.generation,
            Some(intent),
            Some(request),
        )
    }

    pub fn cancel(&mut self, job_id: JobId, generation: Generation) -> Result<QueueEntry, String> {
        intents::cancel(self, job_id, generation)
    }

    pub fn recover_status(
        &mut self,
        job_id: JobId,
        generation: Generation,
        status: QueueStatus,
    ) -> Result<QueueEntry, String> {
        intents::recover_status(self, job_id, generation, status)
    }

    pub fn set_status(
        &mut self,
        job_id: JobId,
        generation: Generation,
        status: QueueStatus,
    ) -> Result<QueueEntry, String> {
        let mut entry = self
            .entries
            .values()
            .find(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
            .cloned()
            .ok_or_else(|| "InvalidInput: queued job was not found".to_owned())?;
        if matches!(
            status,
            QueueStatus::Published | QueueStatus::Cancelled | QueueStatus::Failed
        ) {
            entry.intent = None;
            entry.intent_order = None;
        }
        entry.status = status;
        self.persist_entry(entry)
    }

    /// Changes only the calculation choice of a still-pending durable entry.
    /// `expected` must be the complete entry request observed by the caller so
    /// an intervening identity change cannot be overwritten.
    pub(crate) fn set_pending_compute(
        &mut self,
        expected: &ImportRequest,
        compute: ComputeChoice,
    ) -> Result<QueueEntry, String> {
        let mut entry = self
            .entries
            .values()
            .find(|entry| {
                entry.request.job_id == expected.job_id
                    && entry.request.generation == expected.generation
            })
            .cloned()
            .ok_or_else(|| "InvalidInput: queued job was not found".to_owned())?;
        if entry.status != QueueStatus::Waiting
            || entry.intent != Some(ImportQueueIntent::Transcribe)
        {
            return Err("InvalidInput: calculation can change only before processing".into());
        }
        if entry.request != *expected {
            return Err("SourceChanged: queued request identity changed before processing".into());
        }
        if self
            .oldest_intent()
            .map(|first| (first.request.job_id, first.request.generation))
            != Some((expected.job_id, expected.generation))
        {
            return Err("InvalidInput: process queued jobs in FIFO order".into());
        }
        if entry.request.config.compute == compute {
            return Ok(entry);
        }

        entry.request.config.compute = compute;
        self.append(QueueRecord::Upsert {
            version: queue_schema(&entry.request),
            entry: Box::new(entry.clone()),
        })?;
        self.entries.insert(entry.sequence, entry.clone());
        Ok(entry)
    }

    pub fn resume_interrupted(
        &mut self,
        previous_job_id: JobId,
        previous_generation: Generation,
        request: ImportRequest,
    ) -> Result<QueueEntry, String> {
        self.validate_resume(previous_job_id, previous_generation, &request)?;
        let mut entry = self
            .entries
            .values()
            .find(|entry| {
                entry.request.job_id == previous_job_id
                    && entry.request.generation == previous_generation
            })
            .cloned()
            .ok_or_else(|| "InvalidInput: interrupted queue entry was not found".to_owned())?;
        entry.request = request;
        entry.status = QueueStatus::Running;
        entry.intent = Some(ImportQueueIntent::Transcribe);
        if entry.intent_order.is_none() {
            entry.intent_order = Some(self.allocate_intent_order()?);
        }
        self.append(QueueRecord::Upsert {
            version: queue_schema(&entry.request),
            entry: Box::new(entry.clone()),
        })?;
        self.entries.insert(entry.sequence, entry.clone());
        Ok(entry)
    }

    pub fn validate_resume(
        &self,
        previous_job_id: JobId,
        previous_generation: Generation,
        request: &ImportRequest,
    ) -> Result<(), String> {
        let entry = self
            .entries
            .values()
            .find(|entry| {
                entry.request.job_id == previous_job_id
                    && entry.request.generation == previous_generation
            })
            .ok_or_else(|| "InvalidInput: interrupted queue entry was not found".to_owned())?;
        let explicitly_confirmed = entry.status == QueueStatus::Waiting
            && entry.intent
                == Some(ImportQueueIntent::ResumeInterrupted {
                    generation: request.generation,
                });
        if (entry.status != QueueStatus::Interrupted && !explicitly_confirmed)
            || request.job_id != previous_job_id
            || previous_generation.next() != Some(request.generation)
        {
            return Err("InvalidInput: interrupted queue identity cannot be resumed".into());
        }
        if self
            .oldest_resume_intent()
            .map(|first| (first.request.job_id, first.request.generation))
            != Some((previous_job_id, previous_generation))
        {
            return Err("InvalidInput: resume queued jobs in FIFO order".into());
        }
        let mut expected = entry.request.clone();
        expected.generation = request.generation;
        if expected != *request {
            return Err(
                "SourceChanged: resume request differs from the durable queue entry".into(),
            );
        }
        if self
            .entries
            .values()
            .any(|other| other.sequence != entry.sequence && other.request.job_id == request.job_id)
        {
            return Err("InvalidInput: job identity is already present in the queue".into());
        }
        Ok(())
    }

    /// Validates a resumed request against the durable path identity without rewriting the
    /// stored historical path. The returned worker request must be rebound separately through
    /// the verified catalog.
    pub fn validate_resume_with_catalog(
        &self,
        previous_job_id: JobId,
        previous_generation: Generation,
        request: &ImportRequest,
        catalog: &crate::model_catalog::CatalogSnapshot,
        known_historical_turbo_path: &str,
    ) -> Result<(), String> {
        let entry = self
            .entries
            .values()
            .find(|entry| {
                entry.request.job_id == previous_job_id
                    && entry.request.generation == previous_generation
            })
            .ok_or_else(|| "InvalidInput: interrupted queue entry was not found".to_owned())?;
        let previous_model = catalog
            .resolve_model_identity(&entry.request.model_path, known_historical_turbo_path)?;
        let requested_model =
            catalog.resolve_model_identity(&request.model_path, known_historical_turbo_path)?;
        if previous_model != whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo
            || requested_model != whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo
            || previous_model != requested_model
            || entry.request.model_sha256 != request.model_sha256
        {
            return Err(
                "ModelIdentityChanged: la reprise ne correspond pas au modèle Turbo durable".into(),
            );
        }
        let mut comparable = request.clone();
        comparable.model_path = entry.request.model_path.clone();
        self.validate_resume(previous_job_id, previous_generation, &comparable)
    }

    pub fn resume_interrupted_with_catalog(
        &mut self,
        previous_job_id: JobId,
        previous_generation: Generation,
        mut request: ImportRequest,
        catalog: &crate::model_catalog::CatalogSnapshot,
        known_historical_turbo_path: &str,
    ) -> Result<QueueEntry, String> {
        self.validate_resume_with_catalog(
            previous_job_id,
            previous_generation,
            &request,
            catalog,
            known_historical_turbo_path,
        )?;
        let durable_path = self
            .entries
            .values()
            .find(|entry| {
                entry.request.job_id == previous_job_id
                    && entry.request.generation == previous_generation
            })
            .map(|entry| entry.request.model_path.clone())
            .ok_or_else(|| "InvalidInput: interrupted queue entry was not found".to_owned())?;
        request.model_path = durable_path;
        self.resume_interrupted(previous_job_id, previous_generation, request)
    }

    pub fn remove(&mut self, job_id: JobId, generation: Generation) -> Result<(), String> {
        let Some((sequence, status, strategy)) =
            self.entries.iter().find_map(|(sequence, entry)| {
                (entry.request.job_id == job_id && entry.request.generation == generation)
                    .then_some((*sequence, entry.status, entry.request.strategy))
            })
        else {
            return Err("InvalidInput: queued job was not found".into());
        };
        if status == QueueStatus::Running {
            let destination = self
                .path
                .parent()
                .and_then(Path::parent)
                .ok_or_else(|| "StorageCorrupt: queue path has no destination".to_owned())?;
            let published =
                crate::archive::ArchiveStore::scan(destination)?
                    .iter()
                    .any(|archive| {
                        archive.complete
                            && archive.job_id == job_id
                            && archive.generation == generation
                    });
            if !published {
                return Err("Busy: a running import cannot be removed from the queue".into());
            }
        }
        self.append(QueueRecord::Remove {
            version: match strategy {
                whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1 => {
                    QUEUE_LEGACY_SCHEMA
                }
                whisper_core::parakeet_session::TranscriptionStrategy::BoundedWindowsV1 => {
                    QUEUE_UNIFIED_SCHEMA
                }
            },
            job_id,
            generation,
        })?;
        self.entries.remove(&sequence);
        self.retired.insert((job_id, generation));
        if status != QueueStatus::Running
            && let Some(destination) = self.path.parent().and_then(Path::parent)
        {
            crate::archive::ArchiveStore::clear_duplicate_reservation(
                destination,
                job_id,
                generation,
            )?;
        }
        Ok(())
    }

    pub(crate) fn compact_after_cascade_removal(
        destination: &Path,
        job_id: JobId,
        generation: Generation,
    ) -> Result<(), String> {
        let root = managed_copy::verified_destination_for_cascade(destination)?;
        let _lock = crate::archive::ArchiveStore::lock_publications(&root)?;
        Self::compact_after_cascade_removal_locked(&root, job_id, generation)
    }

    pub(crate) fn compact_after_cascade_removal_locked(
        destination: &Path,
        job_id: JobId,
        generation: Generation,
    ) -> Result<(), String> {
        let root = managed_copy::verified_destination_for_cascade(destination)?;
        let store = Self::open(&root)?;
        if store
            .entries
            .values()
            .any(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
        {
            return Err("Busy: la référence est encore présente dans la file".into());
        }
        let mut bytes = Vec::new();
        for entry in store.entries.values() {
            serde_json::to_writer(
                &mut bytes,
                &QueueRecord::Upsert {
                    version: queue_schema(&entry.request),
                    entry: Box::new(entry.clone()),
                },
            )
            .map_err(|error| format!("StorageUnavailable: compacter la file: {error}"))?;
            bytes.push(b'\n');
        }
        for (retired_job, retired_generation) in &store.retired {
            if *retired_job == job_id && *retired_generation == generation {
                continue;
            }
            serde_json::to_writer(
                &mut bytes,
                &QueueRecord::Remove {
                    version: QUEUE_UNIFIED_SCHEMA,
                    job_id: *retired_job,
                    generation: *retired_generation,
                },
            )
            .map_err(|error| format!("StorageUnavailable: préserver tombstone de file: {error}"))?;
            bytes.push(b'\n');
        }
        crate::archive::ArchiveStore::replace_cascade_metadata(&store.path, &bytes)
    }

    fn append(&self, record: QueueRecord) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("StorageUnavailable: {e}"))?;
        serde_json::to_writer(&mut file, &record)
            .map_err(|e| format!("StorageUnavailable: {e}"))?;
        file.write_all(b"\n")
            .map_err(|e| format!("StorageUnavailable: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("StorageUnavailable: queue sync failed: {e}"))
    }

    fn replay(&mut self) -> Result<(), String> {
        if !self.path.exists() {
            return Ok(());
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path)
            .map_err(|e| format!("StorageCorrupt: queue: {e}"))?;
        repair_uncommitted_tail(&mut file)?;
        file.seek(SeekFrom::Start(0))
            .map_err(|e| format!("StorageCorrupt: queue seek: {e}"))?;
        for (line_no, line) in BufReader::new(file).lines().enumerate() {
            let line =
                line.map_err(|e| format!("StorageCorrupt: queue line {}: {e}", line_no + 1))?;
            let record: QueueRecord = serde_json::from_str(&line)
                .map_err(|e| format!("StorageCorrupt: queue line {}: {e}", line_no + 1))?;
            match record {
                QueueRecord::Upsert { version, entry } if valid_queue_upsert(version, &entry) => {
                    self.next_sequence = self.next_sequence.max(entry.sequence.saturating_add(1));
                    if let Some(order) = entry.intent_order {
                        self.next_intent_order =
                            self.next_intent_order.max(order.saturating_add(1));
                    }
                    self.entries.insert(entry.sequence, *entry);
                }
                QueueRecord::Remove {
                    version,
                    job_id,
                    generation,
                } if version == QUEUE_LEGACY_SCHEMA || version == QUEUE_UNIFIED_SCHEMA => {
                    self.retired.insert((job_id, generation));
                    self.entries.retain(|_, entry| {
                        entry.request.job_id != job_id || entry.request.generation != generation
                    });
                }
                _ => {
                    return Err(format!(
                        "StorageCorrupt: unsupported queue record at line {}",
                        line_no + 1
                    ));
                }
            }
        }
        Ok(())
    }
}

fn repair_uncommitted_tail(file: &mut File) -> Result<(), String> {
    const SCAN_BYTES: usize = 8 * 1024;
    let length = file
        .metadata()
        .map_err(|e| format!("StorageCorrupt: queue metadata: {e}"))?
        .len();
    if length == 0 {
        return Ok(());
    }
    file.seek(SeekFrom::End(-1))
        .map_err(|e| format!("StorageCorrupt: queue seek: {e}"))?;
    let mut last = [0_u8; 1];
    file.read_exact(&mut last)
        .map_err(|e| format!("StorageCorrupt: queue read: {e}"))?;
    if last[0] == b'\n' {
        return Ok(());
    }
    let mut end = length;
    let mut valid_len = 0_u64;
    let mut chunk = vec![0_u8; SCAN_BYTES];
    while end > 0 {
        let start = end.saturating_sub(SCAN_BYTES as u64);
        let count = (end - start) as usize;
        file.seek(SeekFrom::Start(start))
            .map_err(|e| format!("StorageCorrupt: queue tail scan: {e}"))?;
        file.read_exact(&mut chunk[..count])
            .map_err(|e| format!("StorageCorrupt: queue tail scan: {e}"))?;
        if let Some(index) = chunk[..count].iter().rposition(|byte| *byte == b'\n') {
            valid_len = start + index as u64 + 1;
            break;
        }
        end = start;
    }
    file.set_len(valid_len)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("StorageUnavailable: queue tail repair failed: {e}"))
}
#[cfg(test)]
#[path = "queue_store/tests.rs"]
mod tests;

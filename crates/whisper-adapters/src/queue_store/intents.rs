use super::{QueueEntry, QueueRecord, QueueStatus, QueueStore, queue_schema};
use whisper_core::{
    Generation, JobId,
    ports::{ImportQueueIntent, ImportRequest},
};

impl QueueStore {
    pub(super) fn identity_is_terminal(&self, job_id: JobId, generation: Generation) -> bool {
        self.retired.contains(&(job_id, generation))
            || self.entries.values().any(|entry| {
                entry.request.job_id == job_id
                    && entry.request.generation == generation
                    && matches!(
                        entry.status,
                        QueueStatus::Published | QueueStatus::Cancelled | QueueStatus::Failed
                    )
            })
    }

    pub(crate) fn bind_pending_import(
        &mut self,
        expected: &ImportRequest,
        requested: &ImportRequest,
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
        if !expected.is_model_unbound()
            || entry.request != *expected
            || entry.status != QueueStatus::Waiting
            || entry.intent != Some(ImportQueueIntent::Transcribe)
            || self
                .oldest_intent()
                .map(|first| (first.request.job_id, first.request.generation))
                != Some((expected.job_id, expected.generation))
        {
            return Err("SourceChanged: copie en attente modifiée avant transcription".into());
        }
        if requested.job_id != expected.job_id
            || requested.generation != expected.generation
            || requested.destination != expected.destination
            || requested.source_path != expected.source_path
            || requested.source_sha256 != expected.source_sha256
            || requested.source_samples != expected.source_samples
            || requested.is_model_unbound()
        {
            return Err("SourceChanged: identité de la copie différente de la demande".into());
        }
        entry.request = requested.clone();
        self.persist_entry(entry)
    }

    pub(super) fn oldest_intent(&self) -> Option<&QueueEntry> {
        oldest_intent(self)
    }

    pub(super) fn oldest_resume_intent(&self) -> Option<&QueueEntry> {
        self.entries
            .values()
            .filter(|entry| {
                entry.status == QueueStatus::Waiting
                    && matches!(
                        entry.intent,
                        Some(ImportQueueIntent::ResumeInterrupted { .. })
                    )
                    && entry.intent_order.is_some()
            })
            .min_by_key(|entry| entry.intent_order)
    }

    pub(super) fn persist_entry(&mut self, entry: QueueEntry) -> Result<QueueEntry, String> {
        self.append(QueueRecord::Upsert {
            version: queue_schema(&entry.request),
            entry: Box::new(entry.clone()),
        })?;
        self.entries.insert(entry.sequence, entry.clone());
        Ok(entry)
    }

    pub(super) fn allocate_intent_order(&mut self) -> Result<u64, String> {
        let order = self.next_intent_order;
        self.next_intent_order = order
            .checked_add(1)
            .ok_or_else(|| "StorageUnavailable: queue intent order exhausted".to_owned())?;
        Ok(order)
    }
}

pub(super) fn oldest_intent(store: &QueueStore) -> Option<&QueueEntry> {
    store
        .entries
        .values()
        .filter(|entry| {
            entry.status == QueueStatus::Waiting
                && entry.intent.is_some()
                && entry.intent_order.is_some()
        })
        .min_by_key(|entry| entry.intent_order)
}

pub(super) fn enqueue_with_intent(
    store: &mut QueueStore,
    request: ImportRequest,
    intent: Option<ImportQueueIntent>,
) -> Result<QueueEntry, String> {
    if request.source_sha256.is_none() || request.source_samples.is_none_or(|samples| samples == 0)
    {
        return Err("InvalidInput: queue admission requires a verified source identity".into());
    }
    if store.entries.values().any(|entry| {
        entry.request.job_id == request.job_id && entry.request.generation == request.generation
    }) {
        return Err("InvalidInput: job generation is already queued".into());
    }
    let sequence = store.next_sequence;
    let next_sequence = sequence
        .checked_add(1)
        .ok_or_else(|| "StorageUnavailable: queue sequence exhausted".to_owned())?;
    let intent_order = intent.map(|_| allocate_intent_order(store)).transpose()?;
    let entry = QueueEntry {
        sequence,
        request,
        status: if intent.is_some() {
            QueueStatus::Waiting
        } else {
            QueueStatus::Imported
        },
        intent,
        intent_order,
    };
    store.append(QueueRecord::Upsert {
        version: queue_schema(&entry.request),
        entry: Box::new(entry.clone()),
    })?;
    store.next_sequence = next_sequence;
    store.entries.insert(sequence, entry.clone());
    Ok(entry)
}

pub(super) fn set_intent(
    store: &mut QueueStore,
    job_id: JobId,
    generation: Generation,
    intent: Option<ImportQueueIntent>,
) -> Result<QueueEntry, String> {
    set_intent_with_request(store, job_id, generation, intent, None)
}

pub(super) fn set_intent_with_request(
    store: &mut QueueStore,
    job_id: JobId,
    generation: Generation,
    intent: Option<ImportQueueIntent>,
    requested: Option<&ImportRequest>,
) -> Result<QueueEntry, String> {
    let mut entry = find_entry(store, job_id, generation)?;
    let resume_confirmation = matches!(
        (entry.status, intent),
        (QueueStatus::Interrupted, Some(ImportQueueIntent::ResumeInterrupted { generation }))
            if entry.request.generation.next() == Some(generation)
    );
    if !resume_confirmation
        && (!matches!(
            entry.status,
            QueueStatus::Queued
                | QueueStatus::AwaitingChoice
                | QueueStatus::Imported
                | QueueStatus::Waiting
                | QueueStatus::Interrupted
        ) || matches!(intent, Some(ImportQueueIntent::ResumeInterrupted { .. })))
    {
        return Err("InvalidInput: intent can change only before processing".into());
    }
    if let Some(requested) = requested {
        validate_selected_queue_request(&entry.request, requested, intent)?;
        entry.request = requested.clone();
    }
    entry.intent_order = intent.map(|_| allocate_intent_order(store)).transpose()?;
    entry.intent = intent;
    entry.status = if entry.intent.is_some() {
        QueueStatus::Waiting
    } else {
        QueueStatus::Imported
    };
    store.persist_entry(entry)
}

pub(super) fn refuse_interrupted_resume(
    store: &mut QueueStore,
    job_id: JobId,
    generation: Generation,
    resumed_generation: Generation,
) -> Result<Option<QueueEntry>, String> {
    let mut entry = find_entry(store, job_id, generation)?;
    if entry.status != QueueStatus::Waiting
        || entry.intent
            != Some(ImportQueueIntent::ResumeInterrupted {
                generation: resumed_generation,
            })
    {
        return Ok(None);
    }
    entry.intent = None;
    entry.intent_order = None;
    entry.status = QueueStatus::Interrupted;
    store.persist_entry(entry).map(Some)
}

pub(super) fn recover_interrupted_resume(
    store: &mut QueueStore,
    previous_job_id: JobId,
    previous_generation: Generation,
    request: ImportRequest,
) -> Result<Option<QueueEntry>, String> {
    let mut entry = find_entry(store, previous_job_id, previous_generation)?;
    if entry.status != QueueStatus::Waiting
        || entry.intent
            != Some(ImportQueueIntent::ResumeInterrupted {
                generation: request.generation,
            })
        || request.job_id != previous_job_id
        || previous_generation.next() != Some(request.generation)
        || request.destination != entry.request.destination
        || request.source_path != entry.request.source_path
        || request.source_sha256 != entry.request.source_sha256
        || request.source_samples != entry.request.source_samples
    {
        return Ok(None);
    }
    entry.request = request;
    entry.status = QueueStatus::Interrupted;
    entry.intent = None;
    entry.intent_order = None;
    store.persist_entry(entry).map(Some)
}

fn validate_selected_queue_request(
    current: &ImportRequest,
    requested: &ImportRequest,
    intent: Option<ImportQueueIntent>,
) -> Result<(), String> {
    if intent != Some(ImportQueueIntent::Transcribe)
        || requested.is_model_unbound()
        || requested.job_id != current.job_id
        || requested.generation != current.generation
        || requested.destination != current.destination
        || requested.source_path != current.source_path
        || requested.source_sha256 != current.source_sha256
        || requested.source_samples != current.source_samples
    {
        return Err("InvalidInput: la requête choisie ne correspond pas à l’audio en file".into());
    }
    if !current.is_model_unbound()
        && (requested.model_path != current.model_path
            || requested.model_sha256 != current.model_sha256
            || requested.strategy != current.strategy
            || requested.config.language != current.config.language)
    {
        return Err("SourceChanged: le modèle choisi diffère de la requête persistée".into());
    }
    Ok(())
}

pub(super) fn cancel(
    store: &mut QueueStore,
    job_id: JobId,
    generation: Generation,
) -> Result<QueueEntry, String> {
    let mut entry = find_entry(store, job_id, generation)?;
    if !matches!(
        entry.status,
        QueueStatus::Queued
            | QueueStatus::AwaitingChoice
            | QueueStatus::Imported
            | QueueStatus::Waiting
            | QueueStatus::Interrupted
            | QueueStatus::Failed
    ) {
        return Err("InvalidInput: only a pending or interrupted import can be cancelled".into());
    }
    entry.intent = None;
    entry.intent_order = None;
    entry.status = QueueStatus::Cancelled;
    let entry = store.persist_entry(entry)?;
    if let Some(destination) = store.path.parent().and_then(std::path::Path::parent) {
        crate::archive::ArchiveStore::clear_duplicate_reservation(destination, job_id, generation)?;
    }
    Ok(entry)
}

pub(super) fn recover_status(
    store: &mut QueueStore,
    job_id: JobId,
    generation: Generation,
    status: QueueStatus,
) -> Result<QueueEntry, String> {
    let mut entry = find_entry(store, job_id, generation)?;
    if entry.status == QueueStatus::Running
        && entry.intent.is_none()
        && status == QueueStatus::Interrupted
    {
        entry.intent = Some(ImportQueueIntent::Transcribe);
        entry.intent_order = Some(allocate_intent_order(store)?);
    }
    entry.status = status;
    store.persist_entry(entry)
}

fn find_entry(
    store: &QueueStore,
    job_id: JobId,
    generation: Generation,
) -> Result<QueueEntry, String> {
    store
        .entries
        .values()
        .find(|entry| entry.request.job_id == job_id && entry.request.generation == generation)
        .cloned()
        .ok_or_else(|| "InvalidInput: queued job was not found".to_owned())
}

fn allocate_intent_order(store: &mut QueueStore) -> Result<u64, String> {
    let order = store.next_intent_order;
    store.next_intent_order = order
        .checked_add(1)
        .ok_or_else(|| "StorageUnavailable: queue intent order exhausted".to_owned())?;
    Ok(order)
}

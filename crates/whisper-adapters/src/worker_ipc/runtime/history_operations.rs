use super::*;

impl ImportRuntime {
    pub(in crate::worker_ipc) fn reprocess_history_treatment(
        &mut self,
        mut operation: whisper_core::ports::ReprocessHistoryTreatment,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let submitted = (operation.request.job_id, operation.request.generation);
        let destination = PathBuf::from(&operation.request.destination);
        let result = self
            .bind_import_request(&operation.request)
            .map(|bound| operation.request = bound)
            .and_then(|()| self.ensure_source_binding(&mut operation.request))
            .and_then(|()| {
                self.bind_import_request(&operation.request)
                    .map(|bound| operation.request = bound)
            })
            .and_then(|()| self.reprocess_bound_treatment(&operation, events));
        if result.is_err() {
            let _ = self.release_source_binding(submitted.0, submitted.1, &destination);
        }
        result.map_err(|error| (submitted.0, submitted.1, error))
    }

    fn reprocess_bound_treatment(
        &mut self,
        operation: &whisper_core::ports::ReprocessHistoryTreatment,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), String> {
        let (treatment, prompt) = build_reprocess_prompt(operation)?;
        let event_count = events.len();
        let result = self.confirm_duplicate_import(
            prompt,
            DuplicateImportChoice::ReplaceSelectedPath(treatment.to_string_lossy().into_owned()),
            Some(whisper_core::ports::ImportQueueIntent::Transcribe),
            events,
        );
        finish_reprocess_confirmation(result, events, event_count)
    }

    pub(in crate::worker_ipc) fn duplicate_history_audio(
        &mut self,
        mut operation: whisper_core::ports::DuplicateHistoryAudio,
        events: &mut VecDeque<ImportEvent>,
    ) -> Result<(), (JobId, Generation, String)> {
        let submitted = (operation.request.job_id, operation.request.generation);
        let result = crate::archive::ArchiveStore::identify_source(&mut operation.request)
            .and_then(|()| {
                crate::archive::assert_campaign_archive(Path::new(&operation.request.destination))
            })
            .and_then(|()| {
                let actual = operation
                    .request
                    .source_sha256
                    .as_ref()
                    .map(format_sha256)
                    .ok_or_else(|| "SourceChanged: identité de l’audio absente".to_owned())?;
                if !actual.eq_ignore_ascii_case(&operation.expected_source_sha256) {
                    return Err(
                        "SourceChanged: le fichier ne correspond plus à l’audio source".into(),
                    );
                }
                let destination = PathBuf::from(&operation.request.destination);
                let request = operation.request;
                let entries = crate::queue_store::QueueStore::duplicate_history_audio_for_profile(
                    &destination,
                    operation.source_job_id,
                    operation.source_generation,
                    &operation.source_path,
                    &operation.expected_source_sha256,
                    request,
                    self.snapshot_registry_root.as_deref(),
                )?;
                events.push_back(ImportEvent::Queue(entries));
                Ok(())
            });
        result.map_err(|error| (submitted.0, submitted.1, error))
    }
}

fn build_reprocess_prompt(
    operation: &whisper_core::ports::ReprocessHistoryTreatment,
) -> Result<(PathBuf, DuplicateImportPrompt), String> {
    let root = Path::new(&operation.request.destination)
        .canonicalize()
        .map_err(|error| format!("InvalidInput: destination inaccessible: {error}"))?;
    let target_root = Path::new(&operation.target.destination)
        .canonicalize()
        .map_err(|_| "SourceChanged: destination du traitement différente".to_owned())?;
    if root != target_root || operation.request.destination != operation.target.destination {
        return Err("SourceChanged: destination du traitement différente".into());
    }
    let source_sha = operation
        .request
        .source_sha256
        .as_ref()
        .map(format_sha256)
        .ok_or_else(|| "SourceChanged: identité audio absente".to_owned())?;
    if !source_sha.eq_ignore_ascii_case(&operation.expected_source_sha256) {
        return Err("SourceChanged: le fichier audio ne correspond plus au traitement".into());
    }
    verify_reprocess_source(&root, operation, &source_sha)?;
    let catalog = crate::archive::ArchiveStore::reprocessing_catalog(&root, &source_sha)?;
    if !catalog.iter().any(|item| {
        item.job_id == operation.target.job_id
            && item.generation == operation.target.generation
            && item.source_sha256.eq_ignore_ascii_case(&source_sha)
            && item.verified_present
    }) {
        return Err("SourceChanged: le traitement choisi n’est pas vérifié pour cet audio".into());
    }
    let treatment = verified_reprocess_directory(&root, operation)?;
    let prompt = DuplicateImportPrompt {
        source_sha256: source_sha,
        source_samples: operation.request.source_samples.unwrap_or_default(),
        publications: verified_present_publications(catalog),
        request: operation.request.clone(),
        export_basename: String::new(),
        revalidation_notice: None,
        resume_from: None,
        reserved_export_basename: None,
    };
    Ok((treatment, prompt))
}

fn verify_reprocess_source(
    root: &Path,
    operation: &whisper_core::ports::ReprocessHistoryTreatment,
    source_sha: &str,
) -> Result<(), String> {
    let row = crate::archive::ArchiveStore::scan(root)?
        .into_iter()
        .find(|item| {
            item.complete
                && item.job_id == operation.target.job_id
                && item.generation == operation.target.generation
                && item.source_sha256.eq_ignore_ascii_case(source_sha)
        })
        .ok_or_else(|| "SourceChanged: le traitement choisi n’est plus publié".to_owned())?;
    let archived_source = row
        .source_path
        .as_deref()
        .and_then(|path| Path::new(path).canonicalize().ok());
    let requested_source = Path::new(&operation.request.source_path)
        .canonicalize()
        .ok();
    if archived_source.is_none() || archived_source != requested_source {
        return Err("SourceChanged: le fichier audio n’est plus celui du traitement choisi".into());
    }
    Ok(())
}

fn verified_reprocess_directory(
    root: &Path,
    operation: &whisper_core::ports::ReprocessHistoryTreatment,
) -> Result<PathBuf, String> {
    let treatment_root = root
        .join("transcriptions")
        .join(format!("{:032x}", operation.target.job_id.0));
    let treatment = treatment_root.join(operation.target.generation.get().to_string());
    let transcriptions = root.join("transcriptions").canonicalize().ok();
    let canonical_job = treatment_root.canonicalize().ok();
    let canonical_treatment = treatment.canonicalize().ok();
    if canonical_treatment.as_deref() != Some(treatment.as_path())
        || canonical_job
            .as_deref()
            .is_none_or(|job| job.parent() != transcriptions.as_deref())
        || canonical_treatment
            .as_deref()
            .is_none_or(|path| path.parent() != canonical_job.as_deref())
    {
        return Err("Retraitement indisponible : le traitement n’a pas de dossier de génération RTC vérifiable.".into());
    }
    Ok(treatment)
}

fn finish_reprocess_confirmation(
    effect: DuplicateEffect,
    events: &mut VecDeque<ImportEvent>,
    event_count: usize,
) -> Result<(), String> {
    match effect {
        DuplicateEffect::Return => Ok(()),
        DuplicateEffect::Continue(result) => {
            result.map_err(|(_, _, error)| error)?;
            let changed = (event_count..events.len()).find(|index| {
                matches!(
                    events.get(*index),
                    Some(ImportEvent::DuplicateImportFound(_))
                )
            });
            if let Some(index) = changed {
                events.remove(index);
                return Err("SourceChanged: le traitement a changé pendant le retraitement; aucun autre traitement n’a été ciblé".into());
            }
            Ok(())
        }
    }
}

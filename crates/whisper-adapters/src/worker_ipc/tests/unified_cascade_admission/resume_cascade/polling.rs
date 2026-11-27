use super::*;

pub(in crate::worker_ipc::tests::unified_cascade_admission) fn wait_for_published_capture_history(
    app: &mut ImportApplication<RuntimeImportPort>,
    job_id: JobId,
    generation: Generation,
    destination: String,
) {
    let generation_directory = Path::new(&destination)
        .join("transcriptions")
        .join(format!("{job_id:032x}", job_id = job_id.0))
        .join(generation.get().to_string());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut history_scan_submitted = false;
    while std::time::Instant::now() < deadline {
        let view = refresh_published_capture_history(app, job_id, generation, &destination);
        fail_if_resume_failed(&view, job_id, generation);
        if view
            .history
            .iter()
            .any(|row| row.job_id == job_id && row.generation == generation && row.complete)
        {
            return;
        }
        if !history_scan_submitted && published_marker_exists(&generation_directory) {
            app.dispatch(AppCommand::ScanHistory {
                destination: destination.clone(),
            })
            .unwrap();
            history_scan_submitted = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!(
        "unified capture did not publish into same-session history: {:?}",
        app.view()
    );
}

fn fail_if_resume_failed(view: &whisper_core::AppView, job_id: JobId, generation: Generation) {
    let failed_entry = view.queue.iter().any(|entry| {
        entry.request.job_id == job_id
            && entry.request.generation == generation
            && entry.status == whisper_core::domain::ImportQueueStatus::Failed
    });
    let failure_message = view
        .recent_queue_failures
        .iter()
        .find(|notice| notice.job_id == job_id && notice.generation == generation)
        .map(|notice| notice.message.as_str());
    if failed_entry || resume_refusal_visible(view) {
        panic!(
            "resumed generation failed before publication: message={:?}, queue failure={failure_message:?}, sessions={:?}, view={view:?}",
            view.message,
            view.unified_parakeet_sessions
                .iter()
                .filter(|session| session.job_id == job_id && session.generation == generation)
                .map(|session| session.message.as_deref())
                .collect::<Vec<_>>()
        );
    }
}

fn published_marker_exists(generation_directory: &Path) -> bool {
    generation_directory.join("CURRENT").is_file()
        && generation_directory.join("manifest.json").is_file()
        && generation_directory.join("r11-publication.json").is_file()
}

use super::*;
use crate::ports::ImportQueueEntry;

#[test]
fn queue_snapshot_from_other_destination_does_not_replace_selected_queue() {
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.dispatch(AppCommand::ScanQueue {
        destination: "destination-a".into(),
    })
    .unwrap();
    let selected = queue_entry("destination-a", JobId(70));
    app.io.events.push_back(ImportEvent::QueueForDestination {
        destination: "destination-a".into(),
        queue: vec![selected.clone()],
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.queue, vec![selected.clone()]);

    app.io.events.push_back(ImportEvent::QueueForDestination {
        destination: "destination-b".into(),
        queue: vec![queue_entry("destination-b", JobId(71))],
    });
    app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(app.view.queue, vec![selected]);
}

#[test]
fn canonical_windows_queue_and_history_events_update_only_the_selected_destination() {
    let selected_path = r"C:\Users\test\Whisper";
    let extended_path = r"\\?\C:\Users\test\Whisper";
    let other_path = r"\\?\D:\Users\test\Whisper";
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.dispatch(AppCommand::ScanQueue {
        destination: selected_path.into(),
    })
    .unwrap();
    app.dispatch(AppCommand::ScanHistory {
        destination: selected_path.into(),
    })
    .unwrap();
    let selected_entry = queue_entry(extended_path, JobId(72));
    app.io.events.push_back(ImportEvent::QueueForDestination {
        destination: extended_path.into(),
        queue: vec![selected_entry.clone()],
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.queue, [selected_entry]);

    let item = crate::application::ArchiveHistoryItem {
        job_id: JobId(72),
        generation: Generation::first(),
        complete: true,
        source_sha256: "ab".repeat(32),
        source_path: Some("capture.wav".into()),
        text_path: None,
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: None,
        live_recovery: None,
    };
    app.view.history = vec![item.clone()];
    app.io
        .events
        .push_back(ImportEvent::HistoryTreatmentRemoved {
            destination: extended_path.into(),
            job_id: item.job_id,
            generation: item.generation,
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.view.history.is_empty());

    app.view.history = vec![item];
    app.io
        .events
        .push_back(ImportEvent::HistoryTreatmentRemoved {
            destination: r"\\?\C:\Users\Test\Whisper".into(),
            job_id: JobId(72),
            generation: Generation::first(),
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.history.len(), 1);

    app.io
        .events
        .push_back(ImportEvent::HistoryTreatmentRemoved {
            destination: other_path.into(),
            job_id: JobId(72),
            generation: Generation::first(),
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.history.len(), 1);

    let unc_destination = r"\\server\share\archive";
    app.dispatch(AppCommand::ScanQueue {
        destination: unc_destination.into(),
    })
    .unwrap();
    let unc_entry = queue_entry(r"\\?\UNC\server\share\archive\", JobId(73));
    app.io.events.push_back(ImportEvent::QueueForDestination {
        destination: r"\\?\UNC\server\share\archive\".into(),
        queue: vec![unc_entry.clone()],
    });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view.queue, [unc_entry]);
}

fn queue_entry(destination: &str, job_id: JobId) -> ImportQueueEntry {
    ImportQueueEntry {
        sequence: 1,
        request: ImportRequest {
            strategy: crate::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id,
            generation: Generation::first(),
            source_path: "source.wav".into(),
            source_sha256: None,
            source_samples: None,
            model_path: "model.bin".into(),
            model_sha256: [0; 32],
            destination: destination.into(),
            config: crate::domain::JobConfig {
                language: crate::domain::LanguageChoice::Automatic,
                compute: crate::domain::ComputeChoice::Cpu,
            },
        },
        status: crate::domain::ImportQueueStatus::Running,
        intent: None,
        intent_order: None,
    }
}

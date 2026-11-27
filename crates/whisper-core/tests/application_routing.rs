use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use whisper_core::{
    AppCommand, Application, ApplicationError, ComputeChoice, Generation, ImportApplication,
    ImportEffect, ImportEvent, ImportIoPort, JobConfig, JobId, LanguageChoice,
    ports::{ArchiveHistoryItem, PortError},
};

#[derive(Default)]
struct State {
    effects: Vec<ImportEffect>,
    events: VecDeque<ImportEvent>,
}

#[derive(Clone, Default)]
struct MemoryPort(Rc<RefCell<State>>);

impl ImportIoPort for MemoryPort {
    fn submit(&mut self, effect: ImportEffect) -> Result<(), PortError> {
        self.0.borrow_mut().effects.push(effect);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<ImportEvent>, PortError> {
        Ok(self.0.borrow_mut().events.pop_front())
    }
}

#[test]
fn legacy_start_live_is_rejected_without_effects() {
    let io = MemoryPort::default();
    let mut app = ImportApplication::new(io.clone());
    let before = app.view();
    let result = app.dispatch(AppCommand::StartLive {
        job_id: JobId(1),
        generation: Generation::first(),
        config: JobConfig {
            language: LanguageChoice::Manual("fr".into()),
            compute: ComputeChoice::Cpu,
        },
    });

    assert_eq!(result, Err(ApplicationError::InvalidCommand));
    assert_eq!(app.view(), before);
    assert!(io.0.borrow().effects.is_empty());
}

#[test]
fn history_event_is_applied_without_an_active_job() {
    let io = MemoryPort::default();
    let mut app = ImportApplication::new(io.clone());
    let entry = ArchiveHistoryItem {
        job_id: JobId(12),
        generation: Generation::first(),
        complete: true,
        source_sha256: "sha256".into(),
        source_path: None,
        text_path: None,
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: None,
        live_recovery: None,
    };
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::History(vec![entry.clone()]));

    let view = app.dispatch(AppCommand::Refresh).unwrap();

    assert!(view.active_job.is_none());
    assert_eq!(view.history, vec![entry]);
    assert!(!view.history_scan_pending);
    assert!(io.0.borrow().effects.is_empty());
}

#[test]
fn history_display_name_routes_to_the_treatment_metadata_effect() {
    let io = MemoryPort::default();
    let mut app = ImportApplication::new(io.clone());
    app.dispatch(AppCommand::ScanHistory {
        destination: r"C:\Whisper\Output".into(),
    })
    .unwrap();
    io.0.borrow_mut().effects.clear();
    let command = AppCommand::SetHistoryDisplayName {
        destination: r"C:\Whisper\Output".into(),
        job_id: JobId(12),
        generation: Generation::first(),
        source_sha256: "a".repeat(64),
        display_name: "Appel client".into(),
    };

    let view = app.dispatch(command).unwrap();

    assert!(view.history_scan_pending);
    assert_eq!(
        io.0.borrow().effects,
        [ImportEffect::SetHistoryDisplayName {
            destination: r"C:\Whisper\Output".into(),
            job_id: JobId(12),
            generation: Generation::first(),
            source_sha256: "a".repeat(64),
            display_name: "Appel client".into(),
        }]
    );
}

#[test]
fn history_results_are_correlated_to_destination_and_full_treatment_identity() {
    let io = MemoryPort::default();
    let mut app = ImportApplication::new(io.clone());
    app.dispatch(AppCommand::ScanHistory {
        destination: r"C:\Whisper\A".into(),
    })
    .unwrap();
    let row = ArchiveHistoryItem {
        job_id: JobId(23),
        generation: Generation::first(),
        complete: true,
        source_sha256: "a".repeat(64),
        source_path: Some(r"C:\Audio\original.wav".into()),
        text_path: None,
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: None,
        live_recovery: None,
    };
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryForDestination {
            destination: r"C:\Whisper\B".into(),
            history: vec![row.clone()],
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.view().history.is_empty());

    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryForDestination {
            destination: r"C:\Whisper\A".into(),
            history: vec![row.clone()],
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryDisplayNameUpdated {
            destination: r"C:\Whisper\A".into(),
            job_id: row.job_id,
            generation: row.generation,
            source_sha256: "b".repeat(64),
            display_name: "Stale name".into(),
            result: Ok(()),
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert_eq!(app.view().history[0].display_name, None);

    app.dispatch(AppCommand::ScanHistory {
        destination: r"C:\Whisper\B".into(),
    })
    .unwrap();
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryDisplayNameUpdated {
            destination: r"C:\Whisper\A".into(),
            job_id: row.job_id,
            generation: row.generation,
            source_sha256: row.source_sha256.clone(),
            display_name: "Missing row".into(),
            result: Err("archive unavailable".into()),
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    assert!(app.view().history.is_empty());
    assert!(
        app.view()
            .message
            .as_deref()
            .unwrap()
            .contains("archive unavailable")
    );
}

#[test]
fn failed_history_name_save_clears_pending_and_preserves_existing_diagnostic() {
    let io = MemoryPort::default();
    let mut app = ImportApplication::new(io.clone());
    let destination = r"C:\Whisper\Output";
    app.dispatch(AppCommand::ScanHistory {
        destination: destination.into(),
    })
    .unwrap();
    let row = ArchiveHistoryItem {
        job_id: JobId(24),
        generation: Generation::first(),
        complete: true,
        source_sha256: "c".repeat(64),
        source_path: Some(r"C:\Audio\original.wav".into()),
        text_path: None,
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: Some("Diagnostic existant".into()),
        live_recovery: None,
    };
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryForDestination {
            destination: destination.into(),
            history: vec![row.clone()],
        });
    app.dispatch(AppCommand::Refresh).unwrap();
    app.dispatch(AppCommand::SetHistoryDisplayName {
        destination: destination.into(),
        job_id: row.job_id,
        generation: row.generation,
        source_sha256: row.source_sha256.clone(),
        display_name: "Nom affiché".into(),
    })
    .unwrap();
    io.0.borrow_mut()
        .events
        .push_back(ImportEvent::HistoryDisplayNameUpdated {
            destination: destination.into(),
            job_id: row.job_id,
            generation: row.generation,
            source_sha256: row.source_sha256,
            display_name: "Nom affiché".into(),
            result: Err("index en lecture seule".into()),
        });

    app.dispatch(AppCommand::Refresh).unwrap();

    let view = app.view();
    assert!(!view.history_scan_pending);
    assert!(
        view.history[0]
            .diagnostic
            .as_deref()
            .is_some_and(|message| message.contains("Diagnostic existant")
                && message.contains("index en lecture seule"))
    );
    assert!(
        view.message
            .as_deref()
            .is_some_and(|message| message.contains("index en lecture seule"))
    );
}

use super::*;

#[test]
fn cascade_preparation_accepts_extended_selected_destination_but_blocks_active_source() {
    let job_id = JobId(0xCAFE);
    let generation = Generation::first();
    let digest = "ab".repeat(32);
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.history_destination = Some(r"C:\archive".into());
    app.view
        .history
        .push(crate::application::ArchiveHistoryItem {
            job_id,
            generation,
            complete: true,
            source_sha256: digest.clone(),
            source_path: Some(r"C:\archive\audio.wav".into()),
            text_path: None,
            display_name: None,
            first_sentence_preview: None,
            output_directory: None,
            diagnostic: None,
            live_recovery: None,
        });
    let request = crate::ports::CascadeRemovalRequest {
        target: crate::ports::TreatmentIdentity {
            destination: r"\\?\C:\archive".into(),
            job_id,
            generation,
        },
        expected_source_sha256: digest,
        source_path: Some(r"C:\archive\audio.wav".into()),
    };

    app.active = Some(crate::application::CommandIdentity { job_id, generation });
    assert_eq!(
        app.dispatch(AppCommand::PrepareCascadeRemoval {
            request: Box::new(request.clone()),
        }),
        Err(ApplicationError::InvalidCommand),
        "an active source still blocks cascade preparation"
    );
    app.active = None;

    app.dispatch(AppCommand::PrepareCascadeRemoval {
        request: Box::new(request),
    })
    .unwrap();
    assert!(matches!(
        app.io.effects.last(),
        Some(ImportEffect::PrepareCascadeRemoval(_))
    ));
}

#[test]
fn asynchronous_cascade_preparation_failure_clears_pending_and_surfaces_reason() {
    let target = crate::ports::TreatmentIdentity {
        destination: "destination".into(),
        job_id: JobId(0xCAFE),
        generation: Generation::first(),
    };
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.view.cascade_removal_prepare_target = Some(target.clone());
    app.io
        .events
        .push_back(ImportEvent::CascadeRemovalPreparationFailed {
            target: target.clone(),
            reason: "Busy: un autre retrait est en cours".into(),
        });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(app.view.cascade_removal_prepare_target, None);
    assert_eq!(
        app.view.cascade_removal_prepare_error.as_deref(),
        Some("Busy: un autre retrait est en cours")
    );
    assert!(
        app.view
            .message
            .as_deref()
            .is_some_and(|message| message.contains("aucun fichier n’a été effacé"))
    );
}

#[test]
fn stale_cascade_preparation_failure_does_not_clear_a_newer_request() {
    let target = crate::ports::TreatmentIdentity {
        destination: "destination".into(),
        job_id: JobId(0xCAFE),
        generation: Generation::first(),
    };
    let newer = crate::ports::TreatmentIdentity {
        job_id: JobId(0xCAFF),
        ..target.clone()
    };
    let mut app = ImportApplication::new(ScanTestIo::default());
    app.view.cascade_removal_prepare_target = Some(newer.clone());
    app.io
        .events
        .push_back(ImportEvent::CascadeRemovalPreparationFailed {
            target,
            reason: "ancienne requête refusée".into(),
        });

    app.dispatch(AppCommand::Refresh).unwrap();

    assert_eq!(app.view.cascade_removal_prepare_target, Some(newer));
    assert_eq!(app.view.cascade_removal_prepare_error, None);
}

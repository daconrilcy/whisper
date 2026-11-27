use super::*;

fn queue_entry(
    status: whisper_core::ports::ImportQueueStatus,
    model_unbound: bool,
) -> whisper_core::ports::ImportQueueEntry {
    let mut request = whisper_core::ports::ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: whisper_core::JobId(710),
        generation: whisper_core::Generation::first(),
        source_path: "C:/audio/sample.wav".into(),
        source_sha256: Some([4; 32]),
        source_samples: Some(16_000),
        model_path: "C:/models/turbo.bin".into(),
        model_sha256: [5; 32],
        destination: "C:/output".into(),
        config: whisper_core::JobConfig {
            language: whisper_core::LanguageChoice::Automatic,
            compute: whisper_core::ComputeChoice::Auto,
        },
    };
    if model_unbound {
        request.model_path.clear();
        request.model_sha256 = [0; 32];
    }
    whisper_core::ports::ImportQueueEntry {
        sequence: 1,
        request,
        status,
        intent: None,
        intent_order: None,
    }
}

#[test]
fn queue_status_describes_engine_selection_without_inventing_old_failure_cause() {
    use whisper_core::ports::ImportQueueStatus as Status;

    assert_eq!(
        queue_status_label(&queue_entry(Status::Imported, true)),
        "Audio prêt — choisissez un moteur"
    );
    assert_eq!(
        queue_status_label(&queue_entry(Status::Waiting, true)),
        "En attente — moteur à choisir"
    );
    assert_eq!(
        queue_status_label(&queue_entry(Status::Waiting, false)),
        "Moteur choisi — en attente dans la file"
    );
    assert_eq!(
        queue_status_label(&queue_entry(Status::Failed, true)),
        queue_status_label(&queue_entry(Status::Failed, false))
    );
    assert_eq!(
        queue_status_label(&queue_entry(Status::Interrupted, false)),
        "Interrompue — reprise à vérifier"
    );
    let interrupted_detail = queue_status_detail(&queue_entry(Status::Interrupted, false)).unwrap();
    assert!(interrupted_detail.contains("annulez cette ligne"));
    assert!(interrupted_detail.contains("Retraiter"));
    assert!(interrupted_detail.contains("reste conservé"));
    assert!(
        queue_status_detail(&queue_entry(Status::Failed, false))
            .unwrap()
            .contains("ancienne erreur n’est pas conservé")
    );
}

#[test]
fn current_model_binding_failure_gets_a_specific_path_free_explanation() {
    let detail = queue_failure_detail(
        "ModelUnknown: chemin de modèle inconnu dans la file ou le checkpoint : ",
        true,
    );
    assert!(detail.is_some_and(|message| message.contains("Aucun moteur")));
    assert!(detail.is_some_and(|message| !message.contains("C:/")));
    assert_eq!(
        queue_failure_detail(
            "ModelUnknown: chemin de modèle inconnu dans la file ou le checkpoint : ",
            false,
        ),
        Some(
            "Le moteur choisi n’est plus disponible pour ce traitement. Vérifiez le moteur puis créez un nouvel essai depuis l’historique."
        )
    );
    assert_eq!(
        queue_failure_detail("UnknownFailure: internal detail", false),
        None
    );
}

#[test]
fn queue_displays_audio_name_without_exposing_its_full_path() {
    assert_eq!(
        queue_source_name("C:/private/audio/sample.wav"),
        "sample.wav"
    );
}

#[test]
fn failed_attempt_can_be_removed_without_changing_its_audio_source() {
    use whisper_core::ports::ImportQueueStatus as Status;

    let failed = queue_entry(Status::Failed, false);
    assert!(queue_cancel_enabled(failed.status, false));
    assert_eq!(queue_cancel_label(failed.status, false), "Retirer l’échec");
    assert_eq!(failed.request.source_path, "C:/audio/sample.wav");
}

#[test]
fn cancelled_attempt_keeps_an_explicit_retry_action_for_binding_release() {
    let cancelled = queue_entry(whisper_core::ports::ImportQueueStatus::Cancelled, false);
    assert!(!queue_cancel_enabled(cancelled.status, false));
    assert!(queue_cancel_enabled(cancelled.status, true));
    assert_eq!(
        queue_cancel_label(cancelled.status, true),
        "Finaliser le retrait"
    );
    assert_eq!(cancelled.request.source_path, "C:/audio/sample.wav");
}

#[test]
fn queue_failure_detail_is_correlated_to_the_exact_job_and_generation() {
    use whisper_core::{Generation, JobId, QueueFailureNotice};

    let generation = Generation::first();
    let notices = vec![QueueFailureNotice {
        job_id: JobId(711),
        generation,
        message: "Le moteur choisi n’est pas disponible.".into(),
    }];
    assert_eq!(
        queue_failure_for(&notices, (JobId(711), generation)),
        Some("Le moteur choisi n’est pas disponible.")
    );
    assert_eq!(queue_failure_for(&notices, (JobId(712), generation)), None);
    let next_generation = generation.next().unwrap();
    assert_eq!(
        queue_failure_for(&notices, (JobId(711), next_generation)),
        None
    );
}

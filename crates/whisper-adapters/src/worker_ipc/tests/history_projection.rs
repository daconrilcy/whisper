use whisper_core::{Generation, JobId};

#[test]
fn archive_history_projection_keeps_openable_source_and_published_text_paths() {
    let source_path = r"C:\Audio\meeting.wav".to_owned();
    let text_path = r"C:\Archive\exports\meeting.txt".to_owned();
    let entry = crate::archive::ArchiveEntry {
        job_id: JobId(17),
        generation: Generation::first(),
        complete: true,
        source_sha256: "a".repeat(64),
        source_path: Some(source_path.clone()),
        text_path: Some(text_path.clone()),
        diagnostic: None,
        export_basename: Some("meeting".into()),
        publication_recovery: false,
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
    };

    let history = super::archive_history_item(entry, None);

    assert_eq!(history.source_path.as_deref(), Some(source_path.as_str()));
    assert_eq!(history.text_path.as_deref(), Some(text_path.as_str()));
    assert!(history.complete);
}

#[test]
fn corrupt_display_name_index_keeps_existing_rows_and_adds_a_warning() {
    let mut history = vec![whisper_core::application::ArchiveHistoryItem {
        job_id: JobId(18),
        generation: Generation::first(),
        complete: true,
        source_sha256: "b".repeat(64),
        source_path: Some("C:\\Audio\\meeting.wav".into()),
        text_path: Some("C:\\Archive\\transcript.txt".into()),
        display_name: None,
        first_sentence_preview: None,
        output_directory: None,
        diagnostic: None,
        live_recovery: None,
    }];

    super::attach_history_metadata_warning(&mut history, "StorageCorrupt: invalid JSON");

    assert_eq!(history.len(), 1);
    assert_eq!(history[0].job_id, JobId(18));
    assert_eq!(
        history[0].source_path.as_deref(),
        Some("C:\\Audio\\meeting.wav")
    );
    assert!(
        history[0]
            .diagnostic
            .as_deref()
            .is_some_and(|message| message.contains("StorageCorrupt: invalid JSON"))
    );
}

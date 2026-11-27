#[test]
fn dropped_path_selects_only_a_regular_audio_file_and_never_starts_a_job() {
    let recording = RecordingApplication::default();
    let mut app = DesktopApp::new(recording.clone());
    app.paths.audio = "previous-selection.wav".into();
    app.select_audio_from_drop(std::path::PathBuf::from("invalid\0audio.wav"));
    assert_eq!(app.paths.audio, "previous-selection.wav");

    let path = std::env::temp_dir().join(format!(
        "whisper-ui-drop-{}-{}.WAV",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, b"test audio file").unwrap();
    let _cleanup = RemoveFile(path.clone());
    let expected = std::fs::canonicalize(&path).unwrap();

    app.select_audio_from_drop(path);

    assert_eq!(app.paths.audio, expected.to_str().unwrap());
    assert!(recording.0.borrow().is_empty());
}

struct RemoveFile(std::path::PathBuf);

impl Drop for RemoveFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

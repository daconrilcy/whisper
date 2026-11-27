use super::{open_audio_file, open_results_directory};
use std::sync::{Arc, Mutex};
use whisper_core::ports::FolderOpenerPort;

#[derive(Clone, Default)]
struct RecordingFolderOpener {
    folders: Arc<Mutex<Vec<String>>>,
    audio: Arc<Mutex<Vec<String>>>,
}

impl FolderOpenerPort for RecordingFolderOpener {
    fn open_folder(&self, path: &str) -> Result<(), String> {
        self.folders.lock().unwrap().push(path.to_owned());
        Ok(())
    }

    fn open_audio_file(&self, path: &str, _expected_sha256: &str) -> Result<(), String> {
        self.audio.lock().unwrap().push(path.to_owned());
        Ok(())
    }
}

#[test]
fn audio_action_rejects_non_audio_files_without_opening_an_alternative() {
    let executable = std::env::current_exe().expect("test executable path");
    let opener = RecordingFolderOpener::default();

    let error =
        open_audio_file(&opener, executable.to_str().unwrap(), &"0".repeat(64)).unwrap_err();

    assert!(error.contains("WAV ou MP3"));
    assert!(opener.audio.lock().unwrap().is_empty());
    assert!(opener.folders.lock().unwrap().is_empty());
}

#[test]
fn results_action_opens_only_the_verified_existing_directory() {
    let executable = std::env::current_exe().expect("test executable path");
    let parent = executable.parent().expect("test executable parent");
    let opener = RecordingFolderOpener::default();

    open_results_directory(&opener, parent.to_str().unwrap()).unwrap();

    assert_eq!(
        opener.folders.lock().unwrap().as_slice(),
        [parent.to_string_lossy().as_ref()]
    );
    assert!(opener.audio.lock().unwrap().is_empty());
}

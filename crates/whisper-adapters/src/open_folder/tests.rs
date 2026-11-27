use super::{explorer_command, open_audio_file_with, open_folder_with};
use std::{
    cell::Cell,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct TempTree(PathBuf);

impl TempTree {
    fn new() -> Self {
        let id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("whisper-open-folder-{}-{id}", std::process::id()));
        fs::create_dir(&path).expect("create unique open-folder fixture");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn invalid_or_missing_paths_are_rejected_before_spawn() {
    let tree = TempTree::new();
    let file = tree.path().join("not-a-folder.txt");
    fs::write(&file, "fixture").expect("create file fixture");
    let absent = tree.path().join("absent-folder");
    let missing_parent = tree.path().join("absent-parent").join("folder");
    let spawn_attempts = Cell::new(0);

    for (path, expected_error) in [
        (file.as_path(), "Dossier introuvable"),
        (absent.as_path(), "Dossier introuvable"),
        (missing_parent.as_path(), "Dossier parent introuvable"),
    ] {
        let result = open_folder_with(path, |_| {
            spawn_attempts.set(spawn_attempts.get() + 1);
            Ok(())
        });
        assert!(result.unwrap_err().contains(expected_error));
    }

    assert_eq!(spawn_attempts.get(), 0);
}

#[test]
fn operating_system_spawn_error_is_returned_with_context() {
    let tree = TempTree::new();
    let folder = tree.path().join("existing-folder");
    fs::create_dir(&folder).expect("create folder fixture");
    let missing_executable = tree.path().join("intentionally-missing-opener.exe");
    assert!(!missing_executable.exists());

    let result = open_folder_with(&folder, |requested| {
        Command::new(&missing_executable)
            .arg(requested)
            .spawn()
            .map(|_| ())
    });

    let error = result.unwrap_err();
    assert!(error.starts_with("Impossible d’ouvrir"));
    assert!(error.contains(&tree.path().display().to_string()));
}

#[test]
fn successful_spawn_uses_a_short_lived_harmless_executable() {
    let tree = TempTree::new();
    let folder = tree.path().join("existing-folder");
    fs::create_dir(&folder).expect("create folder fixture");

    let result = open_folder_with(&folder, |requested| {
        assert_eq!(requested, folder);
        Command::new("where.exe")
            .arg("where.exe")
            .output()
            .and_then(|output| {
                output
                    .status
                    .success()
                    .then_some(())
                    .ok_or_else(|| std::io::Error::other("where.exe did not succeed"))
            })
    });

    assert_eq!(result, Ok(()));
}

#[test]
fn explorer_command_uses_one_folder_argument_without_a_shell() {
    let folder = Path::new(r"C:\Audio Output");
    let command = explorer_command(folder);

    assert_eq!(command.get_program(), OsStr::new("explorer.exe"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), [folder.as_os_str()]);
}

#[test]
fn audio_opener_accepts_only_existing_wav_or_mp3_before_spawn() {
    let tree = TempTree::new();
    let wav = tree.path().join("voice.WAV");
    let other = tree.path().join("notes.txt");
    fs::write(&wav, b"audio fixture").expect("create wav fixture");
    fs::write(&other, b"text fixture").expect("create text fixture");
    let attempts = Cell::new(0);
    let digest = crate::archive::sha256_file(&wav)
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();

    let accepted = open_audio_file_with(&wav, &digest, |actual| {
        attempts.set(attempts.get() + 1);
        assert_eq!(actual, wav.canonicalize().unwrap());
        Ok(())
    });
    let rejected = open_audio_file_with(&other, &digest, |_| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });

    assert_eq!(accepted, Ok(()));
    assert!(rejected.unwrap_err().contains("WAV ou MP3"));
    assert_eq!(attempts.get(), 1);
}

#[test]
fn audio_opener_rejects_a_replacement_at_the_original_path() {
    let tree = TempTree::new();
    let wav = tree.path().join("voice.wav");
    fs::write(&wav, b"replacement audio").expect("create replacement fixture");
    let attempts = Cell::new(0);

    let result = open_audio_file_with(&wav, &"0".repeat(64), |_| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });

    assert!(result.unwrap_err().contains("a changé"));
    assert_eq!(attempts.get(), 0);
}

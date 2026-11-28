use std::{io, path::Path, process::Command};
use whisper_core::ports::FolderOpenerPort;

pub struct WindowsFolderOpener;

impl FolderOpenerPort for WindowsFolderOpener {
    fn open_folder(&self, path: &str) -> Result<(), String> {
        open_folder_with(Path::new(path), |folder| {
            explorer_command(folder).spawn().map(|_| ())
        })
    }

    fn open_audio_file(&self, path: &str, expected_sha256: &str) -> Result<(), String> {
        open_audio_file_with(Path::new(path), expected_sha256, |file| {
            explorer_command(file).spawn().map(|_| ())
        })
    }
}

fn open_folder_with(
    folder: &Path,
    spawn: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let parent = folder
        .parent()
        .filter(|candidate| candidate.is_dir())
        .ok_or_else(|| format!("Dossier parent introuvable : {}", folder.display()))?;
    if !folder.is_dir() {
        return Err(format!("Dossier introuvable : {}", folder.display()));
    }
    spawn(folder).map_err(|error| format!("Impossible d’ouvrir {} : {error}", parent.display()))
}

fn explorer_command(folder: &Path) -> Command {
    let mut command = Command::new("explorer.exe");
    command.arg(folder);
    command
}

fn open_audio_file_with(
    path: &Path,
    expected_sha256: &str,
    spawn: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let file = path
        .canonicalize()
        .map_err(|error| format!("Fichier audio introuvable : {} ({error})", path.display()))?;
    let extension = file.extension().and_then(std::ffi::OsStr::to_str);
    if !file.is_file()
        || !extension.is_some_and(|value| {
            value.eq_ignore_ascii_case("wav") || value.eq_ignore_ascii_case("mp3")
        })
    {
        return Err(format!(
            "Fichier audio WAV ou MP3 invalide : {}",
            file.display()
        ));
    }
    if expected_sha256.len() != 64
        || !expected_sha256
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err("L’identité de ce fichier audio n’est pas vérifiable.".into());
    }
    let actual_sha256 = crate::archive::sha256_file(&file)?;
    let actual_sha256 = actual_sha256
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if !actual_sha256.eq_ignore_ascii_case(expected_sha256) {
        return Err("Le fichier audio a changé depuis son traitement; ouverture refusée.".into());
    }
    spawn(&file).map_err(|error| format!("Impossible d’ouvrir le fichier audio : {error}"))
}

#[cfg(test)]
#[path = "open_folder/tests.rs"]
mod tests;

use eframe::egui;
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
};
use whisper_core::ports::FolderOpenerPort;

pub(super) enum HistoryOpenTarget {
    AudioFile {
        path: String,
        expected_sha256: String,
    },
    ResultsDirectory(String),
}

struct OpenRequest {
    target: HistoryOpenTarget,
    context: egui::Context,
}

pub(super) struct HistoryOpenWorker {
    requests: SyncSender<OpenRequest>,
    results: Receiver<Result<(), String>>,
    pending: bool,
}

impl HistoryOpenWorker {
    pub(super) fn new(opener: Arc<dyn FolderOpenerPort>) -> Result<Self, std::io::Error> {
        let (request_sender, request_receiver) = sync_channel::<OpenRequest>(1);
        let (result_sender, result_receiver) = sync_channel::<Result<(), String>>(1);
        std::thread::Builder::new()
            .name("whisper-history-open".into())
            .spawn(move || {
                while let Ok(request) = request_receiver.recv() {
                    let result = match request.target {
                        HistoryOpenTarget::AudioFile {
                            path,
                            expected_sha256,
                        } => open_audio_file(opener.as_ref(), &path, &expected_sha256),
                        HistoryOpenTarget::ResultsDirectory(path) => {
                            open_results_directory(opener.as_ref(), &path)
                        }
                    };
                    if result_sender.send(result).is_err() {
                        break;
                    }
                    request.context.request_repaint();
                }
            })?;
        Ok(Self {
            requests: request_sender,
            results: result_receiver,
            pending: false,
        })
    }

    pub(super) fn submit(
        &mut self,
        target: HistoryOpenTarget,
        context: egui::Context,
    ) -> Result<(), String> {
        if self.pending {
            return Err("Une ouverture est déjà en cours.".into());
        }
        self.requests
            .try_send(OpenRequest { target, context })
            .map_err(|error| match error {
                TrySendError::Full(_) => "La file d’ouverture est occupée.".to_owned(),
                TrySendError::Disconnected(_) => "Le service d’ouverture est indisponible.".into(),
            })?;
        self.pending = true;
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<Result<(), String>> {
        match self.results.try_recv() {
            Ok(result) => {
                self.pending = false;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = false;
                Some(Err("Le service d’ouverture s’est arrêté.".into()))
            }
        }
    }
}

pub(super) fn open_audio_file(
    opener: &dyn FolderOpenerPort,
    path: &str,
    expected_sha256: &str,
) -> Result<(), String> {
    let file = std::path::Path::new(path);
    let extension = file.extension().and_then(std::ffi::OsStr::to_str);
    if !file.is_file()
        || !extension.is_some_and(|value| {
            value.eq_ignore_ascii_case("wav") || value.eq_ignore_ascii_case("mp3")
        })
    {
        return Err(format!("Fichier audio WAV ou MP3 introuvable : {path}"));
    }
    opener.open_audio_file(path, expected_sha256)
}

pub(super) fn open_results_directory(
    opener: &dyn FolderOpenerPort,
    path: &str,
) -> Result<(), String> {
    if !std::path::Path::new(path).is_dir() {
        return Err(format!("Dossier des résultats introuvable : {path}"));
    }
    opener.open_folder(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Condvar, Mutex,
        mpsc::{Receiver, Sender, channel},
    };

    struct SlowOpener {
        started: Sender<()>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl FolderOpenerPort for SlowOpener {
        fn open_folder(&self, _path: &str) -> Result<(), String> {
            self.started.send(()).unwrap();
            let (lock, changed) = &*self.release;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = changed.wait(released).unwrap();
            }
            Ok(())
        }

        fn open_audio_file(&self, _path: &str, _expected_sha256: &str) -> Result<(), String> {
            self.open_folder("audio")
        }
    }

    #[test]
    fn slow_shell_open_runs_off_the_ui_poll_path() {
        let (started_sender, started_receiver): (Sender<()>, Receiver<()>) = channel();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let opener = Arc::new(SlowOpener {
            started: started_sender,
            release: Arc::clone(&release),
        });
        let mut worker = HistoryOpenWorker::new(opener).unwrap();
        let context = egui::Context::default();
        let directory = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        worker
            .submit(HistoryOpenTarget::ResultsDirectory(directory), context)
            .unwrap();

        started_receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(worker.poll().is_none());
        let (lock, changed) = &*release;
        *lock.lock().unwrap() = true;
        changed.notify_one();
    }
}

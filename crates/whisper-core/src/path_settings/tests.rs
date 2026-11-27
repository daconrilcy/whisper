use super::{PathDefaults, PathField, PathPort, PathSettingsApp, SaveAcknowledgement, StoredPaths};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

fn defaults() -> PathDefaults {
    PathDefaults {
        audio_directory: "fallback-audio".into(),
        model_path: "model".into(),
        destination: "output".into(),
    }
}

struct MemoryPort(Rc<RefCell<Option<StoredPaths>>>);

impl PathPort for MemoryPort {
    fn load(&self) -> Result<Option<StoredPaths>, String> {
        Ok(self.0.borrow().clone())
    }
    fn save(&mut self, _revision: u64, paths: StoredPaths) -> Result<(), String> {
        *self.0.borrow_mut() = Some(paths);
        Ok(())
    }
    fn pick(&mut self, _field: PathField, _directory: &Path) -> Option<PathBuf> {
        None
    }
    fn exists(&self, _path: &Path, _field: PathField) -> bool {
        true
    }
    fn has_pending_save(&self) -> bool {
        false
    }
    fn poll_save_acknowledgement(&mut self) -> Option<SaveAcknowledgement> {
        None
    }
}

struct ExistingPathsPort {
    saved: Option<StoredPaths>,
    existing: Vec<String>,
}

impl PathPort for ExistingPathsPort {
    fn load(&self) -> Result<Option<StoredPaths>, String> {
        Ok(self.saved.clone())
    }
    fn save(&mut self, _revision: u64, paths: StoredPaths) -> Result<(), String> {
        self.saved = Some(paths);
        Ok(())
    }
    fn pick(&mut self, _field: PathField, _directory: &Path) -> Option<PathBuf> {
        None
    }
    fn exists(&self, path: &Path, _field: PathField) -> bool {
        path.to_str()
            .is_some_and(|path| self.existing.iter().any(|value| value == path))
    }
    fn has_pending_save(&self) -> bool {
        false
    }
    fn poll_save_acknowledgement(&mut self) -> Option<SaveAcknowledgement> {
        None
    }
}

#[test]
fn initial_audio_directory_persists_separately_from_last_audio_directory() {
    let state = Rc::new(RefCell::new(None));
    let defaults = || PathDefaults {
        audio_directory: "fallback-audio".into(),
        model_path: "model".into(),
        destination: "output".into(),
    };
    let mut app = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state.clone())));
    app.audio_initial_directory = "initial-audio".into();
    app.commit_audio_initial_directory();
    app.audio = "last-audio/input.wav".into();
    app.commit_manual(PathField::Audio);

    let stored = state.borrow().clone().unwrap();
    assert_eq!(stored.audio_directory.as_deref(), Some("last-audio"));
    assert_eq!(
        stored.audio_initial_directory.as_deref(),
        Some("initial-audio")
    );
    let reopened = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state)));
    assert_eq!(reopened.audio_initial_directory, "initial-audio");
    assert_eq!(reopened.audio_directory, "last-audio");
}

#[test]
fn missing_last_and_initial_audio_directories_follow_the_fallback_priority() {
    let saved = StoredPaths {
        version: 3,
        audio_directory: Some("missing-last".into()),
        audio_initial_directory: Some("initial-audio".into()),
        model_path: "model".into(),
        destination: "output".into(),
        microphone_id: None,
        gpu_device_id: None,
        microphone_gains_db: Default::default(),
    };
    let port = ExistingPathsPort {
        saved: Some(saved.clone()),
        existing: vec!["initial-audio".into(), "model".into(), "output".into()],
    };
    let mut app = PathSettingsApp::new(defaults(), Box::new(port));
    assert_eq!(app.audio_directory, "initial-audio");
    assert_eq!(app.audio_initial_directory, "initial-audio");
    assert!(
        app.take_startup_notice()
            .unwrap()
            .contains("dossier du dernier audio")
    );

    let port = ExistingPathsPort {
        saved: Some(saved),
        existing: vec!["model".into(), "output".into()],
    };
    let mut app = PathSettingsApp::new(defaults(), Box::new(port));
    assert_eq!(app.audio_directory, "fallback-audio");
    assert_eq!(app.audio_initial_directory, "fallback-audio");
    assert!(
        app.take_startup_notice()
            .unwrap()
            .contains("dossier audio initial")
    );
}

#[cfg(test)]
mod microphone_tests {
    use super::super::{
        PathDefaults, PathField, PathPort, PathSettingsApp, SaveStatus, StoredPaths,
    };
    use crate::MicrophoneChoice;
    use std::{
        cell::RefCell,
        path::{Path, PathBuf},
        rc::Rc,
    };

    struct MemoryPort(Rc<RefCell<Option<StoredPaths>>>);

    struct AckPort {
        saved: Rc<RefCell<Option<StoredPaths>>>,
        acknowledgements:
            Rc<RefCell<std::collections::VecDeque<super::super::SaveAcknowledgement>>>,
        submit_error: Option<String>,
    }

    impl PathPort for AckPort {
        fn load(&self) -> Result<Option<StoredPaths>, String> {
            Ok(self.saved.borrow().clone())
        }

        fn save(&mut self, _revision: u64, paths: StoredPaths) -> Result<(), String> {
            if let Some(error) = &self.submit_error {
                return Err(error.clone());
            }
            *self.saved.borrow_mut() = Some(paths);
            Ok(())
        }

        fn pick(&mut self, _field: PathField, _directory: &Path) -> Option<PathBuf> {
            None
        }

        fn exists(&self, _path: &Path, _field: PathField) -> bool {
            true
        }

        fn has_pending_save(&self) -> bool {
            !self.acknowledgements.borrow().is_empty()
        }

        fn poll_save_acknowledgement(&mut self) -> Option<super::super::SaveAcknowledgement> {
            self.acknowledgements.borrow_mut().pop_front()
        }
    }

    impl PathPort for MemoryPort {
        fn load(&self) -> Result<Option<StoredPaths>, String> {
            Ok(self.0.borrow().clone())
        }

        fn save(&mut self, _revision: u64, paths: StoredPaths) -> Result<(), String> {
            *self.0.borrow_mut() = Some(paths);
            Ok(())
        }

        fn pick(&mut self, _field: PathField, _directory: &Path) -> Option<PathBuf> {
            None
        }

        fn exists(&self, _path: &Path, _field: PathField) -> bool {
            true
        }

        fn has_pending_save(&self) -> bool {
            false
        }

        fn poll_save_acknowledgement(&mut self) -> Option<super::super::SaveAcknowledgement> {
            None
        }
    }

    #[test]
    fn microphone_preference_survives_path_save_and_reopen() {
        let state = Rc::new(RefCell::new(None));
        let defaults = || PathDefaults {
            audio_directory: "audio".into(),
            model_path: "model".into(),
            destination: "output".into(),
        };
        let mut first = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state.clone())));
        first.set_microphone_preference(&MicrophoneChoice::Device("wasapi:one".into()));
        first.commit_manual(PathField::Model);
        let reopened = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state)));
        assert_eq!(
            reopened.microphone_preference(),
            MicrophoneChoice::Device("wasapi:one".into())
        );
        assert_eq!(reopened.model, "model");
    }

    #[test]
    fn microphone_gains_are_persisted_per_identity_and_neutral_is_absent() {
        let state = Rc::new(RefCell::new(None));
        let defaults = || PathDefaults {
            audio_directory: "audio".into(),
            model_path: "model".into(),
            destination: "output".into(),
        };
        let a = crate::microphone_level::MicrophoneIdentity::new("wasapi:id-A").unwrap();
        let b = crate::microphone_level::MicrophoneIdentity::new("wasapi:id-B").unwrap();
        let mut app = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state.clone())));
        assert_eq!(
            app.microphone_gain(&a),
            crate::microphone_level::GainDb::NEUTRAL
        );
        app.set_microphone_preference(&MicrophoneChoice::Device("wasapi:id-A".into()));
        app.set_microphone_gain(&a, crate::microphone_level::GainDb::new(9).unwrap());
        app.set_microphone_gain(&b, crate::microphone_level::GainDb::new(-3).unwrap());
        app.set_microphone_gain(&a, crate::microphone_level::GainDb::NEUTRAL);

        let reopened = PathSettingsApp::new(defaults(), Box::new(MemoryPort(state.clone())));
        assert_eq!(
            reopened.microphone_gain(&a),
            crate::microphone_level::GainDb::NEUTRAL
        );
        assert_eq!(reopened.microphone_gain(&b).value(), -3);
        assert_eq!(
            reopened.microphone_preference(),
            MicrophoneChoice::Device("wasapi:id-A".into())
        );
        let stored = state.borrow().clone().unwrap();
        assert_eq!(stored.version, 3);
        assert!(!stored.microphone_gains_db.contains_key("wasapi:id-A"));
        assert_eq!(stored.microphone_gains_db.get("wasapi:id-B"), Some(&-3));
    }

    #[test]
    fn invalid_gain_is_neutralized_alone_and_reported() {
        let saved = StoredPaths {
            version: 2,
            audio_directory: Some("audio".into()),
            audio_initial_directory: Some("initial-audio".into()),
            model_path: "model".into(),
            destination: "output".into(),
            microphone_id: Some("wasapi:preferred".into()),
            gpu_device_id: Some("gpu:preferred".into()),
            microphone_gains_db: std::collections::BTreeMap::from([
                ("wasapi:bad".into(), 100),
                ("wasapi:good".into(), 7),
            ]),
        };
        let bad = crate::microphone_level::MicrophoneIdentity::new("wasapi:bad").unwrap();
        let good = crate::microphone_level::MicrophoneIdentity::new("wasapi:good").unwrap();
        let state = Rc::new(RefCell::new(Some(saved.clone())));
        let mut app = PathSettingsApp::new(
            PathDefaults {
                audio_directory: "audio-default".into(),
                model_path: "model-default".into(),
                destination: "output-default".into(),
            },
            Box::new(MemoryPort(state.clone())),
        );
        assert_eq!(
            app.microphone_gain(&bad),
            crate::microphone_level::GainDb::NEUTRAL
        );
        assert_eq!(app.microphone_gain(&good).value(), 7);
        assert!(app.take_startup_notice().unwrap().contains("neutralisé"));
        app.set_gpu_preference(Some("gpu:new".into()));
        let saved = state.borrow().clone().unwrap();
        assert_eq!(saved.microphone_id.as_deref(), Some("wasapi:preferred"));
        assert_eq!(saved.gpu_device_id.as_deref(), Some("gpu:new"));
        assert_eq!(
            saved.microphone_gains_db,
            std::collections::BTreeMap::from([("wasapi:good".into(), 7)])
        );
    }

    #[test]
    fn stale_save_ack_is_ignored_and_failed_latest_save_is_visible_without_losing_live_gain() {
        let saved = Rc::new(RefCell::new(None));
        let acknowledgements = Rc::new(RefCell::new(std::collections::VecDeque::new()));
        let defaults = PathDefaults {
            audio_directory: "audio".into(),
            model_path: "model".into(),
            destination: "output".into(),
        };
        let identity = crate::microphone_level::MicrophoneIdentity::new("wasapi:active").unwrap();
        let mut app = PathSettingsApp::new(
            defaults,
            Box::new(AckPort {
                saved: saved.clone(),
                acknowledgements: acknowledgements.clone(),
                submit_error: None,
            }),
        );
        app.set_microphone_gain(&identity, crate::microphone_level::GainDb::new(4).unwrap());
        app.set_microphone_gain(&identity, crate::microphone_level::GainDb::new(8).unwrap());
        assert_eq!(app.save_status(), &SaveStatus::Pending { revision: 2 });
        acknowledgements
            .borrow_mut()
            .push_front(super::super::SaveAcknowledgement {
                revision: 1,
                result: Ok(()),
            });
        assert_eq!(app.poll_notice(), None);
        assert_eq!(app.save_status(), &SaveStatus::Pending { revision: 2 });
        acknowledgements
            .borrow_mut()
            .push_front(super::super::SaveAcknowledgement {
                revision: 2,
                result: Err("disque indisponible".into()),
            });
        assert!(app.poll_notice().unwrap().contains("n'a pas été mémorisée"));
        assert_eq!(
            app.save_status(),
            &SaveStatus::Failed {
                revision: 2,
                error: "disque indisponible".into()
            }
        );
        assert_eq!(app.microphone_gain(&identity).value(), 8);

        let failing = PathSettingsApp::new(
            PathDefaults {
                audio_directory: "audio".into(),
                model_path: "model".into(),
                destination: "output".into(),
            },
            Box::new(AckPort {
                saved: Rc::new(RefCell::new(None)),
                acknowledgements: Rc::new(RefCell::new(std::collections::VecDeque::new())),
                submit_error: Some("écriture refusée".into()),
            }),
        );
        let mut failing = failing;
        failing.set_microphone_gain(&identity, crate::microphone_level::GainDb::new(5).unwrap());
        assert_eq!(failing.microphone_gain(&identity).value(), 5);
        assert!(matches!(failing.save_status(), SaveStatus::Failed { .. }));
        assert!(failing.poll_notice().unwrap().contains("écriture refusée"));
    }
}

mod catalog_inspection {
    use super::*;
    use crate::ui::{
        ModelPreferenceCommand, ModelPreferenceEvent, ModelRouteAvailability,
        catalog_inspection_channel,
    };
    use whisper_core::{
        model_catalog::ModelAvailability,
        path_settings::{PreferenceOrigin, StartupComputePreference},
    };

    fn snapshot(generation: u64, a: ModelAvailability, b: ModelAvailability) -> CatalogSnapshot {
        CatalogSnapshot {
            generation,
            entries: whisper_core::model_registry::MODELS
                .iter()
                .map(|record| {
                    let availability = if record.artifact.id == ModelId::WhisperLargeV3Turbo {
                        a
                    } else {
                        b
                    };
                    whisper_adapters::model_catalog::CatalogEntry {
                        id: record.artifact.id,
                        display_name: record.display_name.into(),
                        path: std::path::PathBuf::from("synthetic-catalog")
                            .join(record.artifact.file_name),
                        availability,
                        expected_size_bytes: record.artifact.size_bytes,
                        observed_size_bytes: (availability == ModelAvailability::Ready)
                            .then_some(record.artifact.size_bytes),
                        expected_sha256: record.artifact.sha256.into(),
                        observed_sha256: (availability == ModelAvailability::Ready)
                            .then(|| record.artifact.sha256.into()),
                        diagnostic: (availability != ModelAvailability::Ready)
                            .then(|| format!("synthetic {availability:?}")),
                    }
                })
                .collect(),
        }
    }

    #[test]
    fn controller_waits_for_effective_startup_preference_before_requesting_any_model() {
        let (requester, receiver) = catalog_inspection_channel();
        let (catalog_tx, catalog_rx) = std::sync::mpsc::channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (preferences, _preference_receiver) = model_preference_command_channel();
        let mut app = DesktopApp::new(RecordingApplication::default())
            .with_model_selection_runtime(ModelSelectionRuntime {
                catalog: catalog_rx,
                preference_events: event_rx,
                preference_commands: preferences.with_inspection_requests(requester.clone()),
                routes: None,
            });
        assert!(receiver.publish(None, 1, [0, 0]).unwrap());
        catalog_tx
            .send(snapshot(
                1,
                ModelAvailability::Uninspected,
                ModelAvailability::Uninspected,
            ))
            .unwrap();
        app.poll_model_selection();
        assert!(receiver.next(Duration::ZERO).unwrap().is_none());
        assert!(app.selected_model_artifact().is_none());
        event_tx
            .send(ModelPreferenceEvent::Initialized {
                model: Some(ModelId::ParakeetTdt06BV3),
                model_origin: PreferenceOrigin::Explicit,
                startup_compute: StartupComputePreference::FollowProbe,
                compute_origin: PreferenceOrigin::Legacy,
                notice: None,
            })
            .unwrap();
        app.poll_model_selection();
        let need = receiver.next(Duration::ZERO).unwrap().unwrap();
        assert_eq!(need.model, ModelId::ParakeetTdt06BV3);
        assert!(receiver.next(Duration::ZERO).unwrap().is_none());
        assert_eq!(app.selection.model, Some(ModelId::ParakeetTdt06BV3));
        assert!(app.selected_model_artifact().is_none());
        assert!(receiver.publish(Some(need), 2, [0, need.version]).unwrap());
        catalog_tx
            .send(snapshot(
                2,
                ModelAvailability::Uninspected,
                ModelAvailability::Ready,
            ))
            .unwrap();
        app.poll_model_selection();
        assert!(app.selected_model_artifact().is_some());
        assert_eq!(
            app.catalog.as_ref().unwrap().entries[0].availability,
            ModelAvailability::Uninspected
        );
    }

    #[test]
    fn default_and_unprovenanced_turbo_choose_parakeet_then_fall_back_to_usable_turbo() {
        let (requester, receiver) = catalog_inspection_channel();
        let (catalog_tx, catalog_rx) = std::sync::mpsc::channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (preferences, _preference_receiver) = model_preference_command_channel();
        let mut app = DesktopApp::new(RecordingApplication::default())
            .with_model_selection_runtime(ModelSelectionRuntime {
                catalog: catalog_rx,
                preference_events: event_rx,
                preference_commands: preferences.with_inspection_requests(requester.clone()),
                routes: Some(ModelRouteAvailability {
                    turbo_cpu: true,
                    turbo_gpu: false,
                    parakeet_cpu: false,
                    parakeet_gpu: false,
                }),
            });
        assert!(receiver.publish(None, 1, [0, 0]).unwrap());
        catalog_tx
            .send(snapshot(
                1,
                ModelAvailability::Uninspected,
                ModelAvailability::Uninspected,
            ))
            .unwrap();
        app.poll_model_selection();
        event_tx
            .send(ModelPreferenceEvent::Initialized {
                model: Some(ModelId::WhisperLargeV3Turbo),
                model_origin: PreferenceOrigin::Default,
                startup_compute: StartupComputePreference::Auto,
                compute_origin: PreferenceOrigin::Default,
                notice: None,
            })
            .unwrap();
        app.poll_model_selection();
        assert_eq!(app.selection.model, Some(ModelId::ParakeetTdt06BV3));
        assert_eq!(app.compute_choice, ComputeChoice::Auto);
        assert!(app.compute_choice_touched);
        let parakeet = receiver.next(Duration::ZERO).unwrap().unwrap();
        assert_eq!(parakeet.model, ModelId::ParakeetTdt06BV3);
        assert!(
            receiver
                .publish(Some(parakeet), 2, [0, parakeet.version])
                .unwrap()
        );
        catalog_tx
            .send(snapshot(
                2,
                ModelAvailability::Uninspected,
                ModelAvailability::Missing,
            ))
            .unwrap();
        app.poll_model_selection();
        assert_eq!(app.selection.model, Some(ModelId::WhisperLargeV3Turbo));
        let turbo = receiver.next(Duration::ZERO).unwrap().unwrap();
        assert_eq!(turbo.model, ModelId::WhisperLargeV3Turbo);
        assert!(
            receiver
                .publish(Some(turbo), 3, [turbo.version, parakeet.version])
                .unwrap()
        );
        catalog_tx
            .send(snapshot(
                3,
                ModelAvailability::Ready,
                ModelAvailability::Missing,
            ))
            .unwrap();
        app.poll_model_selection();
        assert_eq!(app.selection.model, Some(ModelId::WhisperLargeV3Turbo));
        assert!(app.selected_model_artifact().is_some());
        assert!(!app.automatic_model_selection);
    }

    #[test]
    fn model_admission_requires_worker_for_the_requested_backend() {
        let mut turbo_without_workers = DesktopApp::new(RecordingApplication::default());
        turbo_without_workers.route_availability = Some(ModelRouteAvailability::default());
        turbo_without_workers.selection.model = Some(ModelId::WhisperLargeV3Turbo);
        assert!(turbo_without_workers.selected_model_artifact().is_none());

        let mut parakeet_cpu_only = DesktopApp::new(RecordingApplication::default());
        parakeet_cpu_only.route_availability = Some(ModelRouteAvailability {
            turbo_cpu: true,
            turbo_gpu: false,
            parakeet_cpu: true,
            parakeet_gpu: false,
        });
        parakeet_cpu_only.compute_choice = ComputeChoice::Gpu;
        parakeet_cpu_only.selection.model = Some(ModelId::ParakeetTdt06BV3);
        assert!(!parakeet_cpu_only.selected_model_is_selectable());

        let mut no_routes = DesktopApp::new(RecordingApplication::default());
        no_routes.route_availability = Some(ModelRouteAvailability::default());
        no_routes.selection.model = Some(ModelId::ParakeetTdt06BV3);
        assert!(no_routes.selected_model_artifact().is_none());
        let (_probe_sender, probe_receiver) = std::sync::mpsc::channel();
        let mut explicit_gpu_pending =
            DesktopApp::new(RecordingApplication::default()).with_gpu_probe(probe_receiver);
        explicit_gpu_pending.route_availability = Some(ModelRouteAvailability {
            turbo_cpu: false,
            turbo_gpu: true,
            parakeet_cpu: false,
            parakeet_gpu: false,
        });
        explicit_gpu_pending.compute_choice = ComputeChoice::Gpu;
        explicit_gpu_pending.selection.model = Some(ModelId::WhisperLargeV3Turbo);
        assert!(explicit_gpu_pending.model_route_is_pending(ModelId::WhisperLargeV3Turbo));
        assert!(!explicit_gpu_pending.selected_model_is_selectable());

        let (_probe_sender, probe_receiver) = std::sync::mpsc::channel();
        let mut follows_probe =
            DesktopApp::new(RecordingApplication::default()).with_gpu_probe(probe_receiver);
        follows_probe.route_availability = Some(ModelRouteAvailability {
            turbo_cpu: true,
            turbo_gpu: true,
            parakeet_cpu: false,
            parakeet_gpu: false,
        });
        follows_probe.startup_compute_follows_probe = true;
        follows_probe.selection.model = Some(ModelId::WhisperLargeV3Turbo);
        assert!(follows_probe.model_route_is_pending(ModelId::WhisperLargeV3Turbo));
        assert!(!follows_probe.selected_model_is_selectable());
    }
    #[test]
    fn newer_user_choice_survives_late_startup_preference_and_is_requested_once() {
        let (requester, receiver) = catalog_inspection_channel();
        let (_catalog_tx, catalog_rx) = std::sync::mpsc::channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (preferences, _preference_receiver) = model_preference_command_channel();
        let preferences = preferences.with_inspection_requests(requester.clone());
        let mut app = DesktopApp::new(RecordingApplication::default())
            .with_model_selection_runtime(ModelSelectionRuntime {
                catalog: catalog_rx,
                preference_events: event_rx,
                preference_commands: preferences.clone(),
                routes: None,
            });
        app.selection.model = Some(ModelId::WhisperLargeV3Turbo);
        app.selection_touched = true;
        preferences
            .send(ModelPreferenceCommand::ChooseModel(
                ModelId::WhisperLargeV3Turbo,
            ))
            .unwrap();
        event_tx
            .send(ModelPreferenceEvent::Initialized {
                model: Some(ModelId::ParakeetTdt06BV3),
                model_origin: PreferenceOrigin::Explicit,
                startup_compute: StartupComputePreference::FollowProbe,
                compute_origin: PreferenceOrigin::Legacy,
                notice: None,
            })
            .unwrap();
        app.poll_model_selection();
        assert_eq!(app.selection.model, Some(ModelId::WhisperLargeV3Turbo));
        assert_eq!(
            receiver.next(Duration::ZERO).unwrap().unwrap().model,
            ModelId::WhisperLargeV3Turbo
        );
        assert!(receiver.next(Duration::ZERO).unwrap().is_none());
    }

    #[test]
    fn command_model_observation_merges_without_changing_selection_or_dispatching() {
        let recorder = RecordingApplication::default();
        let (requester, receiver) = catalog_inspection_channel();
        let (catalog_tx, catalog_rx) = std::sync::mpsc::channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let (preferences, _preference_receiver) = model_preference_command_channel();
        let mut app =
            DesktopApp::new(recorder.clone()).with_model_selection_runtime(ModelSelectionRuntime {
                catalog: catalog_rx,
                preference_events: event_rx,
                preference_commands: preferences.with_inspection_requests(requester.clone()),
                routes: None,
            });
        event_tx
            .send(ModelPreferenceEvent::Initialized {
                model: Some(ModelId::WhisperLargeV3Turbo),
                model_origin: PreferenceOrigin::Explicit,
                startup_compute: StartupComputePreference::FollowProbe,
                compute_origin: PreferenceOrigin::Legacy,
                notice: None,
            })
            .unwrap();
        app.poll_model_selection();
        let a = receiver.next(Duration::ZERO).unwrap().unwrap();
        assert!(receiver.publish(Some(a), 2, [a.version, 0]).unwrap());
        catalog_tx
            .send(snapshot(
                2,
                ModelAvailability::Ready,
                ModelAvailability::Uninspected,
            ))
            .unwrap();
        app.poll_model_selection();
        requester.command(ModelId::ParakeetTdt06BV3).unwrap();
        let b = receiver.next(Duration::ZERO).unwrap().unwrap();
        assert!(
            receiver
                .publish(Some(b), 3, [a.version, b.version])
                .unwrap()
        );
        catalog_tx
            .send(snapshot(
                3,
                ModelAvailability::Ready,
                ModelAvailability::Ready,
            ))
            .unwrap();
        catalog_tx
            .send(snapshot(
                2,
                ModelAvailability::Missing,
                ModelAvailability::Missing,
            ))
            .unwrap();
        app.poll_model_selection();
        assert_eq!(app.selection.model, Some(ModelId::WhisperLargeV3Turbo));
        assert_eq!(app.catalog.as_ref().unwrap().generation, 3);
        assert_eq!(
            app.catalog.as_ref().unwrap().entries[1].availability,
            ModelAvailability::Ready
        );
        assert!(recorder.0.borrow().is_empty());
    }

    #[test]
    fn controller_does_not_offer_an_executable_artifact_for_missing_or_corrupt_observation() {
        for availability in [ModelAvailability::Missing, ModelAvailability::Corrupt] {
            let (requester, receiver) = catalog_inspection_channel();
            let (catalog_tx, catalog_rx) = std::sync::mpsc::channel();
            let (event_tx, event_rx) = std::sync::mpsc::channel();
            let (preferences, _preference_receiver) = model_preference_command_channel();
            let mut app = DesktopApp::new(RecordingApplication::default())
                .with_model_selection_runtime(ModelSelectionRuntime {
                    catalog: catalog_rx,
                    preference_events: event_rx,
                    preference_commands: preferences.with_inspection_requests(requester.clone()),
                    routes: None,
                });
            event_tx
                .send(ModelPreferenceEvent::Initialized {
                    model: Some(ModelId::ParakeetTdt06BV3),
                    model_origin: PreferenceOrigin::Explicit,
                    startup_compute: StartupComputePreference::FollowProbe,
                    compute_origin: PreferenceOrigin::Legacy,
                    notice: None,
                })
                .unwrap();
            app.poll_model_selection();
            let need = receiver.next(Duration::ZERO).unwrap().unwrap();
            assert!(receiver.publish(Some(need), 2, [0, need.version]).unwrap());
            catalog_tx
                .send(snapshot(2, ModelAvailability::Uninspected, availability))
                .unwrap();
            app.poll_model_selection();
            assert_eq!(app.selection.model, Some(ModelId::ParakeetTdt06BV3));
            assert!(app.selected_model_artifact().is_none());
            assert!(
                app.selection_notice
                    .as_deref()
                    .unwrap()
                    .contains("synthetic")
            );
            assert!(receiver.next(Duration::ZERO).unwrap().is_none());
        }
    }
}

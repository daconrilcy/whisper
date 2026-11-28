use super::*;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GpuRouteReadiness {
    Ready,
    Pending,
    Unavailable,
}

mod actions;
mod observability;

#[cfg(test)]
pub(in crate::ui::model) use actions::gpu_launch_proof;
pub(in crate::ui::model) use actions::queued_request_for_processing;

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn poll_gpu_probe(&mut self) {
        let result = self
            .gpu_probe
            .as_ref()
            .and_then(|probe| match probe.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(
                    "GPU indisponible : vérification interrompue ; choisissez CPU".into(),
                )),
            });
        if let Some(result) = result {
            self.gpu_worker_probe_result = Some(result.is_ok());
            self.startup_compute_follows_probe = false;
            self.gpu_probe = None;
            match result {
                Ok(()) => {
                    if !self.compute_choice_touched {
                        self.compute_choice = ComputeChoice::Gpu;
                    }
                    self.startup_message = None;
                }
                Err(message) => {
                    if !self.compute_choice_touched {
                        self.compute_choice = ComputeChoice::Cpu;
                    }
                    self.startup_message = Some(message);
                }
            }
        }
    }

    pub(in crate::ui::model) fn poll_model_selection(&mut self) {
        self.poll_model_catalog();
        self.poll_preference_events();
        self.request_current_model_inspection();
    }

    fn poll_model_catalog(&mut self) {
        while let Some(receiver) = &self.catalog_receiver {
            match receiver.try_recv() {
                Ok(mut catalog) => {
                    if !self.parakeet_edition_enabled {
                        catalog
                            .entries
                            .retain(|entry| entry.id != ModelId::ParakeetTdt06BV3);
                    }
                    if self
                        .inspection_requests
                        .as_ref()
                        .is_some_and(|requests| !requests.refresh_snapshot(&mut catalog))
                    {
                        continue;
                    }
                    if self
                        .catalog
                        .as_ref()
                        .is_some_and(|current| current.generation > catalog.generation)
                    {
                        continue;
                    }
                    self.projection = ModelSelectionApp::new(
                        catalog.engine_snapshot_for_edition(vec![], self.parakeet_edition_enabled),
                    )
                    .projection(catalog.generation)
                    .ok();
                    self.catalog = Some(catalog);
                }
                Err(TryRecvError::Disconnected) => {
                    self.selection_notice = Some("Catalogue de modèles indisponible.".into());
                    self.catalog_receiver = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }

    fn poll_preference_events(&mut self) {
        let mut events = Vec::new();
        let mut preferences_disconnected = false;
        if let Some(receiver) = &self.preference_events {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        preferences_disconnected = true;
                        break;
                    }
                }
            }
        }
        if preferences_disconnected {
            self.preference_events = None;
        }
        for event in events {
            match event {
                ModelPreferenceEvent::Initialized {
                    model: stored_model,
                    model_origin,
                    startup_compute,
                    compute_origin,
                    notice: stored_notice,
                } => {
                    let unsupported_model = !self.parakeet_edition_enabled
                        && stored_model == Some(ModelId::ParakeetTdt06BV3);
                    let model = if unsupported_model {
                        Some(ModelId::WhisperLargeV3Turbo)
                    } else {
                        stored_model
                    };
                    let notice = if unsupported_model {
                        Some(
                            "La préférence Parakeet enregistrée est ignorée dans cette édition."
                                .into(),
                        )
                    } else {
                        stored_notice
                    };
                    self.startup_preferences_loaded = true;
                    self.startup_compute_follows_probe = startup_compute
                        == whisper_core::path_settings::StartupComputePreference::FollowProbe
                        && !self.compute_choice_touched;
                    self.automatic_model_selection = !self.selection_touched
                        && model_origin == whisper_core::path_settings::PreferenceOrigin::Default;
                    self.preference_load_notice = apply_preference_event(
                        &mut self.selection,
                        self.selection_touched,
                        &mut self.compute_choice,
                        &mut self.compute_choice_touched,
                        &mut self.preference_revision,
                        ModelPreferenceEvent::Initialized {
                            model,
                            model_origin,
                            startup_compute: if compute_origin
                                == whisper_core::path_settings::PreferenceOrigin::Default
                            {
                                whisper_core::path_settings::StartupComputePreference::Auto
                            } else {
                                startup_compute
                            },
                            compute_origin,
                            notice,
                        },
                    );
                }
                saved @ ModelPreferenceEvent::Saved { .. } => {
                    if let Some(notice) = apply_preference_event(
                        &mut self.selection,
                        self.selection_touched,
                        &mut self.compute_choice,
                        &mut self.compute_choice_touched,
                        &mut self.preference_revision,
                        saved,
                    ) {
                        self.preference_notice = Some(notice);
                    }
                }
            }
        }
        self.resolve_automatic_model_selection();
        self.request_current_model_inspection();
    }

    fn resolve_automatic_model_selection(&mut self) {
        if !self.automatic_model_selection {
            return;
        }
        if self.selection_touched {
            self.automatic_model_selection = false;
            return;
        }
        let Some(model) = self.selection.model else {
            return;
        };
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Some(requests) = self.inspection_requests.as_ref() else {
            return;
        };
        if !requests.model_is_current(model, catalog.generation) {
            return;
        }
        let inspected = catalog.entries.iter().any(|entry| {
            entry.id == model
                && entry.availability != whisper_core::model_catalog::ModelAvailability::Uninspected
        });
        if !inspected {
            return;
        }
        let selectable = self.model_is_selectable_for_current_compute(model);
        if selectable {
            self.automatic_model_selection = false;
            return;
        }
        if self.model_route_is_pending(model) {
            return;
        }
        match model {
            whisper_core::model_catalog::ModelId::ParakeetTdt06BV3 => {
                self.selection.model =
                    Some(whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo);
                self.selection_notice =
                    Some("Parakeet indisponible ; vérification de Whisper large-v3-turbo.".into());
            }
            whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo => {
                self.selection.model = None;
                self.automatic_model_selection = false;
                self.selection_notice = Some(
                    "Indisponible : aucun moteur de transcription utilisable n'a été trouvé."
                        .into(),
                );
            }
        }
    }

    fn request_current_model_inspection(&mut self) {
        if !self.parakeet_edition_enabled && self.selection.model == Some(ModelId::ParakeetTdt06BV3)
        {
            self.selection.model = None;
        }
        if (self.startup_preferences_loaded || self.selection_touched)
            && let (Some(model), Some(requests), Some(preferences)) = (
                self.selection.model,
                self.inspection_requests.as_ref(),
                self.preference_commands.as_ref(),
            )
        {
            if requests.selected_model() != Some(model) {
                self.selection_notice = match preferences.inspect_selection(model) {
                    Ok(()) => Some("Vérification du modèle en cours…".into()),
                    Err(_) => Some(
                        "Catalogue de modèles indisponible : vérification non transmise.".into(),
                    ),
                };
            }
            if let Some(entry) = self
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.entries.iter().find(|entry| entry.id == model))
                && (entry.availability
                    != whisper_core::model_catalog::ModelAvailability::Uninspected
                    || entry
                        .diagnostic
                        .as_deref()
                        .is_some_and(|diagnostic| diagnostic != "Modèle non vérifié."))
                && requests.model_is_current(
                    model,
                    self.catalog.as_ref().expect("catalog entry").generation,
                )
            {
                self.selection_notice = if entry.availability
                    == whisper_core::model_catalog::ModelAvailability::Ready
                {
                    None
                } else {
                    entry.diagnostic.clone()
                };
            }
        }
    }

    pub(in crate::ui::model) fn selected_model_artifact(&self) -> Option<(String, [u8; 32])> {
        let id = self.selection.model?;
        if !self.selected_model_is_selectable() {
            return None;
        }
        let entry = self
            .catalog
            .as_ref()?
            .entries
            .iter()
            .find(|entry| entry.id == id)?;
        Some((
            entry.path.to_string_lossy().into_owned(),
            parse_sha256(&entry.expected_sha256),
        ))
    }

    pub(in crate::ui::model) fn selected_model_id(
        &self,
    ) -> Option<whisper_core::model_catalog::ModelId> {
        self.selection.model
    }

    pub(in crate::ui::model) fn selected_model_is_selectable(&self) -> bool {
        let Some(id) = self.selection.model else {
            return false;
        };
        if let Some(requests) = &self.inspection_requests
            && !self
                .catalog
                .as_ref()
                .is_some_and(|catalog| requests.model_is_current(id, catalog.generation))
        {
            return false;
        }
        self.model_is_selectable_for_current_compute(id)
    }

    fn model_is_selectable_for_current_compute(&self, id: ModelId) -> bool {
        let Some(model) = self.projected_model(id) else {
            return false;
        };
        let Some(routes) = self.route_availability else {
            return model.selectable;
        };
        let cpu_selectable = model.configurations.iter().any(|configuration| {
            configuration.key.backend == whisper_core::model_catalog::Backend::Cpu
                && configuration.selectable
                && routes.has_worker(id, whisper_core::model_catalog::Backend::Cpu)
        });
        let gpu_readiness = self.gpu_route_readiness(id, model);
        if self.startup_compute_follows_probe
            && self.gpu_probe.is_some()
            && gpu_readiness == GpuRouteReadiness::Pending
        {
            return false;
        }
        match self.compute_choice {
            ComputeChoice::Auto => cpu_selectable || gpu_readiness == GpuRouteReadiness::Ready,
            ComputeChoice::Cpu => cpu_selectable,
            ComputeChoice::Gpu => gpu_readiness == GpuRouteReadiness::Ready,
        }
    }

    pub(in crate::ui::model) fn model_route_is_pending(&self, id: ModelId) -> bool {
        let Some(model) = self.projected_model(id) else {
            return false;
        };
        let gpu_pending = self.gpu_route_readiness(id, model) == GpuRouteReadiness::Pending;
        if gpu_pending && self.startup_compute_follows_probe && self.gpu_probe.is_some() {
            return true;
        }
        match self.compute_choice {
            ComputeChoice::Gpu => gpu_pending,
            ComputeChoice::Auto => {
                let cpu_worker = self.route_availability.is_some_and(|routes| {
                    routes.has_worker(id, whisper_core::model_catalog::Backend::Cpu)
                });
                let cpu_configuration = model.configurations.iter().any(|configuration| {
                    configuration.key.backend == whisper_core::model_catalog::Backend::Cpu
                        && configuration.selectable
                });
                (!cpu_worker || !cpu_configuration) && gpu_pending
            }
            ComputeChoice::Cpu => false,
        }
    }

    fn projected_model(
        &self,
        id: ModelId,
    ) -> Option<&whisper_core::engine_capabilities::ModelOption> {
        self.projection
            .as_ref()?
            .models
            .iter()
            .find(|model| model.id == id)
    }

    fn gpu_route_readiness(
        &self,
        id: ModelId,
        model: &whisper_core::engine_capabilities::ModelOption,
    ) -> GpuRouteReadiness {
        let Some(routes) = self.route_availability else {
            return if model.selectable {
                GpuRouteReadiness::Ready
            } else {
                GpuRouteReadiness::Unavailable
            };
        };
        let gpu_configuration = model.configurations.iter().any(|configuration| {
            configuration.key.backend == whisper_core::model_catalog::Backend::Gpu
                && configuration.selectable
        });
        if !gpu_configuration || !routes.has_worker(id, whisper_core::model_catalog::Backend::Gpu) {
            return GpuRouteReadiness::Unavailable;
        }
        if id == ModelId::WhisperLargeV3Turbo {
            if self.gpu_probe.is_some() {
                return GpuRouteReadiness::Pending;
            }
            if self.gpu_worker_probe_result == Some(false) {
                return GpuRouteReadiness::Unavailable;
            }
        }
        let Some(inventory) = self.gpu_inventory.as_ref() else {
            return GpuRouteReadiness::Pending;
        };
        match inventory.resolve_selection(ComputeChoice::Gpu, self.paths.gpu_preference()) {
            SelectionResolution::Candidate(SessionCandidate::Gpu(_)) => GpuRouteReadiness::Ready,
            SelectionResolution::Waiting(_) => GpuRouteReadiness::Pending,
            SelectionResolution::Candidate(SessionCandidate::Cpu)
            | SelectionResolution::CpuFallback { .. }
            | SelectionResolution::Refused(_) => GpuRouteReadiness::Unavailable,
        }
    }

    pub(in crate::ui::model) fn stop_active(&mut self) {
        if let Some((job_id, generation)) = self.active_identity {
            self.dispatch(AppCommand::Stop { job_id, generation });
        }
    }

    pub(in crate::ui::model) fn request_quit(&mut self) -> bool {
        self.dispatch(AppCommand::RequestClose)
    }

    pub(in crate::ui::model) fn refresh_microphones(&mut self) {
        match self.microphones.refresh() {
            Ok(()) => {
                self.microphone_notice = None;
                if (self.view.microphone_test_active || self.view.active_job.is_some())
                    && let Some(notice) = microphone_source_change_notice(
                        self.view.microphone_source_identity.as_deref(),
                        self.microphones.target_identity(),
                        self.microphones.devices(),
                    )
                {
                    self.microphone_notice = Some(notice);
                }
            }
            Err(_) => self.microphone_notice = self.microphones.take_notice(),
        }
    }

    pub(in crate::ui::model) fn prepare_frame(
        &mut self,
        ui: &mut egui::Ui,
    ) -> (bool, bool, Option<JobState>, String, bool) {
        self.poll_frame_inputs(ui);
        if let (Some((job_id, _)), Some(generation)) =
            (self.view.active_job, self.view.active_generation)
            && self
                .active_identity
                .is_some_and(|(active_job, _)| active_job == job_id)
        {
            self.active_identity = Some((job_id, generation));
        }
        let state = self.view.active_job.map(|(_, state)| state);
        if state != self.observed_job_state
            && state.is_some_and(|state| {
                matches!(
                    state,
                    JobState::Complete | JobState::Recoverable | JobState::Cancelled
                )
            })
        {
            self.scanned_destination = None;
        }
        self.observed_job_state = state;
        let unified_busy = self.view.unified_parakeet_sessions.iter().any(|session| {
            matches!(
                session.phase,
                whisper_core::ports::UnifiedSessionPhase::Starting
                    | whisper_core::ports::UnifiedSessionPhase::Capturing
                    | whisper_core::ports::UnifiedSessionPhase::Finalizing
                    | whisper_core::ports::UnifiedSessionPhase::Publishing
            )
        });
        let automatic_final_pending = self.view.parakeet_captures.iter().any(|capture| {
            capture.automatic_final.as_ref().is_some_and(|final_view| {
                matches!(
                    final_view.status,
                    whisper_core::ports::AutomaticFinalTranscriptionStatus::Pending
                        | whisper_core::ports::AutomaticFinalTranscriptionStatus::Running
                )
            })
        });
        let (cascade_confirmation_pending, cascade_execution_pending, cascade_prepare_pending) =
            self.cascade_pending_states();
        let busy = self.view.microphone_test_active
            || unified_busy
            || cascade_confirmation_pending
            || cascade_execution_pending
            || cascade_prepare_pending
            || (self.view.close_requested && !self.view.close_ready)
            || self
                .view
                .active_job
                .is_some_and(|(_, state)| window_must_remain_open(state));
        let can_enqueue = import_enqueue_enabled(busy);
        self.handle_viewport_close(ui.ctx(), busy);
        let destination = self.paths.destination.trim().to_owned();
        let destination_scan_pending = !destination.is_empty()
            && self.scanned_destination.as_deref() != Some(destination.as_str());
        // Refresh consumes asynchronous scan and lifecycle events. Schedule a
        // wake for the initial destination scan too: it is submitted later in
        // this frame, while the first-frame queue view is still empty.
        if busy
            || !self.view.queue.is_empty()
            || destination_scan_pending
            || self.view.history_scan_pending
            || self.view.history_refresh_work_pending
            || automatic_final_pending
            || cascade_execution_pending
            || cascade_prepare_pending
            || self.view.queue_scan_pending
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        if !busy {
            self.active_identity = None;
            if self.quit_pending && self.view.close_ready {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        (
            busy,
            can_enqueue,
            state,
            destination,
            destination_scan_pending,
        )
    }

    fn cascade_pending_states(&self) -> (bool, bool, bool) {
        let confirmation = self.view.cascade_removal.as_ref().is_some_and(|view| {
            view.stage == whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
        });
        let execution =
            self.view.cascade_removal.as_ref().is_some_and(|view| {
                view.stage == whisper_core::ports::CascadeRemovalStage::InProgress
            });
        (
            confirmation,
            execution,
            self.view.cascade_removal_prepare_target.is_some(),
        )
    }

    fn handle_viewport_close(&mut self, context: &egui::Context, busy: bool) {
        if !context.input(|input| input.viewport().close_requested()) || !busy {
            return;
        }
        context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if let Some(operation) = self
            .view
            .cascade_removal
            .as_ref()
            .filter(|view| {
                view.stage == whisper_core::ports::CascadeRemovalStage::AwaitingConfirmation
            })
            .map(|view| view.operation)
        {
            self.dispatch(AppCommand::CancelCascadeRemoval { operation });
        }
        if !self.quit_pending && self.request_quit() {
            self.quit_pending = true;
            self.view.message = Some(
                "Fermeture en attente de l’arrêt coopératif et de la stabilisation du worker."
                    .into(),
            );
        }
    }

    fn poll_frame_inputs(&mut self, ui: &mut egui::Ui) {
        if self.view.microphone_acquisition.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.reactivity_log.record_once(
            process_log_session(),
            "first_ui_callback",
            unix_time_ms(),
            Some(self.process_started_at_unix_ms),
        );
        self.poll_model_selection();
        if self.startup_preferences_loaded || self.compute_choice_touched {
            self.poll_gpu_probe();
        }
        if self.catalog_receiver.is_some() || self.preference_events.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }
        if let Some(inventory) = &mut self.gpu_inventory {
            inventory.poll();
            if matches!(inventory.state(), GpuInventoryState::Loading) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        if self.gpu_probe.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        if let Some(message) = self.paths.poll_notice() {
            self.path_notice = Some(message);
        }
        if self.paths.has_pending_save() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.dispatch(AppCommand::Refresh);
        self.record_reactivity_milestones();
    }
}
pub(in crate::ui::model) fn import_enqueue_enabled(busy: bool) -> bool {
    !busy
}

pub(in crate::ui::model) fn manual_stop_available(state: JobState) -> bool {
    matches!(
        state,
        JobState::Preparing
            | JobState::Capturing
            | JobState::Running
            | JobState::Finalizing
            | JobState::AwaitingChoice
    )
}

#[cfg(test)]
pub(in crate::ui::model) use actions::{
    command_compute_choice, gpu_selection_identity, queued_request_for_compute,
};
pub(in crate::ui::model) use observability::{
    live_log_session, process_log_session, record_first_render, unix_time_ms,
};

use crate::reactivity_log::ReactivityLog;
use crate::ui::presentation::*;
use eframe::egui;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{
    Arc, Mutex,
    mpsc::{Receiver, SyncSender, TryRecvError, TrySendError},
};
use whisper_adapters::model_catalog::CatalogSnapshot;
use whisper_core::engine_capabilities::EngineProjection;
use whisper_core::gpu_inventory_app::{GpuInventoryApp, GpuInventoryState};
use whisper_core::gpu_selection::{SelectionResolution, SessionCandidate};
use whisper_core::model_catalog::ModelId;
use whisper_core::model_selection_app::ModelSelectionApp;
use whisper_core::path_settings::{PathDefaults, PathField, PathSettingsApp};
use whisper_core::ports::DuplicateImportChoice;
use whisper_core::{
    AppCommand, AppFacade, AppView, Application, ApplicationError, ComputeChoice, Generation,
    ImportRequest, JobConfig, JobId, JobState, LiveRequest, MicrophoneChoice, MicrophonePort,
    MicrophoneSettings, NullMicrophonePort,
};

mod controller;
mod history_open;
mod preferences;
#[cfg(test)]
use controller::{
    command_compute_choice, gpu_selection_identity, import_enqueue_enabled,
    queued_request_for_compute,
};
use controller::{live_log_session, manual_stop_available, record_first_render, unix_time_ms};
use history_open::{HistoryOpenTarget, HistoryOpenWorker};
mod view;
pub use preferences::{
    CatalogInspectionNeed, CatalogInspectionReceiver, CatalogInspectionSender,
    ModelPreferenceCommand, ModelPreferenceCommandReceiver, ModelPreferenceCommandSender,
    ModelPreferenceEvent, ModelRouteAvailability, ModelSelectionRuntime, PreferenceChannelError,
    SelectionWidgetState, catalog_inspection_channel, catalog_inspection_channel_with_parakeet,
    model_preference_command_channel,
};
#[cfg(test)]
#[path = "tests/catalog_fixture.rs"]
mod catalog_fixture;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

const IMPORT_CPU_MVP: bool = true;
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);
static NEXT_IMPORT_JOB_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
#[derive(Default)]
struct TestUiControls {
    microphone_test_button_rect: Option<egui::Rect>,
    microphone_saturation_badge_rect: Option<egui::Rect>,
    live_stop_button_rect: Option<egui::Rect>,
    live_start_button_rect: Option<egui::Rect>,
    live_start_button_enabled: Option<bool>,
    microphone_gain_slider_enabled: Option<bool>,
    interrupted_queue_cancel_rect: Option<egui::Rect>,
    transcribe_button_rect: Option<egui::Rect>,
    import_only_button_rect: Option<egui::Rect>,
    audio_source_field_rect: Option<egui::Rect>,
    advanced_settings_button_rect: Option<egui::Rect>,
    main_header_rect: Option<egui::Rect>,
    import_actions_rect: Option<egui::Rect>,
    microphone_controls_rect: Option<egui::Rect>,
    advanced_settings_visible: bool,
    queue_process_button_rects: Vec<(JobId, egui::Rect, bool)>,
    queue_cancel_button_rects: Vec<(JobId, egui::Rect)>,
}
type UnifiedAudioRequestKey = (
    JobId,
    Generation,
    u64,
    u64,
    u64,
    Option<u64>,
    whisper_core::ports::UnifiedSessionPhase,
);

pub struct DesktopApp<A> {
    application: AppFacade<A>,
    view: AppView,
    paths: PathSettingsApp,
    #[cfg(windows)]
    audio_drop_target: whisper_adapters::windows_audio_drop::AudioDropTarget,
    #[cfg(windows)]
    audio_drop_bounds: Option<whisper_adapters::windows_audio_drop::AudioDropBounds>,
    folder_opener: Option<Arc<dyn whisper_core::ports::FolderOpenerPort>>,
    history_open_worker: Option<HistoryOpenWorker>,
    microphones: MicrophoneSettings,
    path_notice: Option<String>,
    microphone_notice: Option<String>,
    auto_stop_enabled: bool,
    auto_stop_minutes: u64,
    advanced_settings_open: bool,
    compute_choice: ComputeChoice,
    unified_candidate_enabled: bool,
    parakeet_edition_enabled: bool,
    compute_choice_touched: bool,
    startup_preferences_loaded: bool,
    startup_compute_follows_probe: bool,
    automatic_model_selection: bool,
    startup_message: Option<String>,
    gpu_probe: Option<Receiver<Result<(), String>>>,
    gpu_worker_probe_result: Option<bool>,
    gpu_inventory: Option<GpuInventoryApp>,
    gpu_launch_proofs: std::collections::HashMap<
        (JobId, Generation),
        (whisper_core::gpu_inventory::GpuRuntimeIdentity, String),
    >,
    failed_queue_removals: std::collections::HashSet<(JobId, Generation)>,
    cascade_dialog_dismissed: bool,
    quit_pending: bool,
    active_identity: Option<(JobId, Generation)>,
    scanned_destination: Option<String>,
    queue_scanned_destination: Option<String>,
    observed_job_state: Option<JobState>,
    resume_confirmation: Option<(JobId, Generation)>,
    live_request: Option<LiveRequest>,
    provisional_first_rendered_at_unix_ms: Option<u64>,
    provisional_render_identity: Option<(JobId, Generation, u64)>,
    process_started_at_unix_ms: u64,
    live_clicked_at_unix_ms: Option<u64>,
    live_attempt_counter: u64,
    reactivity_log: ReactivityLog,
    catalog_receiver: Option<Receiver<CatalogSnapshot>>,
    preference_events: Option<Receiver<ModelPreferenceEvent>>,
    preference_commands: Option<ModelPreferenceCommandSender>,
    inspection_requests: Option<CatalogInspectionSender>,
    route_availability: Option<ModelRouteAvailability>,
    catalog: Option<CatalogSnapshot>,
    projection: Option<EngineProjection>,
    selection: SelectionWidgetState,
    selection_touched: bool,
    selection_notice: Option<String>,
    preference_load_notice: Option<String>,
    preference_notice: Option<String>,
    preference_revision: u64,
    selected_parakeet_capture: Option<(JobId, Generation)>,
    selected_capture_text: CaptureTextSelection,
    automatic_draft_cache: Option<((JobId, Generation), String, String)>,
    automatic_draft_error: Option<String>,
    microphone_test_identity: Option<(JobId, Generation)>,
    last_test_default_identity: Option<String>,
    confirmed_live_default_identity: Option<String>,
    last_unified_document_request: Option<(JobId, Generation, u64, u64)>,
    last_unified_audio_request: Option<UnifiedAudioRequestKey>,
    #[cfg(test)]
    test_ui: TestUiControls,
    unified_wait_tracking: std::collections::HashMap<
        (JobId, Generation),
        (
            u64,
            u64,
            whisper_core::ports::UnifiedSessionPhase,
            std::time::Instant,
        ),
    >,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum CaptureTextSelection {
    #[default]
    Confirmed,
    AutomaticDraft,
}

impl<A: Application> DesktopApp<A> {
    pub fn new(application: A) -> Self {
        Self::with_startup_compute(application, ComputeChoice::Cpu, None)
    }

    pub fn with_startup_compute(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
    ) -> Self {
        let paths = PathSettingsApp::with_defaults(PathDefaults {
            audio_directory: default_audio_directory(),
            model_path: default_model_path(),
            destination: default_destination(),
        });
        Self::with_paths(application, compute_choice, startup_message, paths)
    }

    pub fn with_paths(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
        paths: PathSettingsApp,
    ) -> Self {
        Self::with_microphones(
            application,
            compute_choice,
            startup_message,
            paths,
            Box::new(NullMicrophonePort),
        )
    }

    pub fn with_gpu_probe(mut self, gpu_probe: Receiver<Result<(), String>>) -> Self {
        self.gpu_probe = Some(gpu_probe);
        self.gpu_worker_probe_result = None;
        self
    }

    pub fn with_folder_opener(
        mut self,
        folder_opener: Box<dyn whisper_core::ports::FolderOpenerPort>,
    ) -> Self {
        let folder_opener: Arc<dyn whisper_core::ports::FolderOpenerPort> = folder_opener.into();
        self.history_open_worker = match HistoryOpenWorker::new(Arc::clone(&folder_opener)) {
            Ok(worker) => Some(worker),
            Err(error) => {
                self.path_notice = Some(format!("Ouverture asynchrone indisponible : {error}"));
                None
            }
        };
        self.folder_opener = Some(folder_opener);
        self
    }

    pub fn with_gpu_inventory(mut self, gpu_inventory: GpuInventoryApp) -> Self {
        self.gpu_inventory = Some(gpu_inventory);
        self
    }

    pub fn with_process_started(mut self, started_at_unix_ms: u64) -> Self {
        self.process_started_at_unix_ms = started_at_unix_ms;
        self
    }

    pub(crate) fn with_unified_candidate_enabled(mut self, enabled: bool) -> Self {
        self.unified_candidate_enabled = enabled;
        self
    }

    pub(crate) fn with_parakeet_edition_enabled(mut self, enabled: bool) -> Self {
        self.parakeet_edition_enabled = enabled;
        self
    }

    pub fn with_microphones(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
        paths: PathSettingsApp,
        microphone_port: Box<dyn MicrophonePort>,
    ) -> Self {
        Self::with_microphones_and_log(
            application,
            compute_choice,
            startup_message,
            paths,
            microphone_port,
            None,
            false,
        )
    }

    pub(crate) fn with_turbo_microphones(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
        paths: PathSettingsApp,
        microphone_port: Box<dyn MicrophonePort>,
        reactivity_log_path: Option<std::path::PathBuf>,
    ) -> Self {
        Self::with_microphones_and_log(
            application,
            compute_choice,
            startup_message,
            paths,
            microphone_port,
            reactivity_log_path,
            true,
        )
    }

    fn with_microphones_and_log(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
        paths: PathSettingsApp,
        microphone_port: Box<dyn MicrophonePort>,
        reactivity_log_path: Option<std::path::PathBuf>,
        turbo_edition: bool,
    ) -> Self {
        let mut microphones =
            MicrophoneSettings::new(microphone_port, paths.microphone_preference());
        let microphone_notice = microphones.take_notice();
        let reactivity_log = if turbo_edition {
            ReactivityLog::start_at(reactivity_log_path)
        } else {
            ReactivityLog::start()
        };
        Self::build_with_microphone_settings(
            application,
            compute_choice,
            startup_message,
            paths,
            microphones,
            microphone_notice,
            reactivity_log,
        )
    }

    fn build_with_microphone_settings(
        application: A,
        compute_choice: ComputeChoice,
        startup_message: Option<String>,
        paths: PathSettingsApp,
        microphones: MicrophoneSettings,
        microphone_notice: Option<String>,
        reactivity_log: ReactivityLog,
    ) -> Self {
        let application = AppFacade::new(application);
        let view = application.view();
        let app = Self {
            application,
            view,
            paths,
            #[cfg(windows)]
            audio_drop_target: whisper_adapters::windows_audio_drop::AudioDropTarget::new(),
            #[cfg(windows)]
            audio_drop_bounds: None,
            microphones,
            path_notice: None,
            microphone_notice,
            folder_opener: None,
            history_open_worker: None,
            auto_stop_enabled: false,
            auto_stop_minutes: 120,
            advanced_settings_open: false,
            compute_choice,
            unified_candidate_enabled: false,
            parakeet_edition_enabled: true,
            compute_choice_touched: false,
            startup_preferences_loaded: true,
            startup_compute_follows_probe: false,
            automatic_model_selection: false,
            startup_message,
            gpu_probe: None,
            gpu_worker_probe_result: None,
            gpu_inventory: None,
            gpu_launch_proofs: std::collections::HashMap::new(),
            failed_queue_removals: std::collections::HashSet::new(),
            cascade_dialog_dismissed: false,
            quit_pending: false,
            active_identity: None,
            scanned_destination: None,
            queue_scanned_destination: None,
            observed_job_state: None,
            resume_confirmation: None,
            live_request: None,
            provisional_first_rendered_at_unix_ms: None,
            provisional_render_identity: None,
            process_started_at_unix_ms: unix_time_ms(),
            live_clicked_at_unix_ms: None,
            live_attempt_counter: 0,
            reactivity_log,
            catalog_receiver: None,
            preference_events: None,
            preference_commands: None,
            inspection_requests: None,
            route_availability: None,
            catalog: None,
            projection: None,
            selection: SelectionWidgetState {
                model: Some(ModelId::WhisperLargeV3Turbo),
                manual_language: None,
            },
            selection_touched: false,
            selection_notice: None,
            preference_load_notice: None,
            preference_notice: None,
            preference_revision: 0,
            selected_parakeet_capture: None,
            selected_capture_text: CaptureTextSelection::Confirmed,
            automatic_draft_cache: None,
            automatic_draft_error: None,
            microphone_test_identity: None,
            last_test_default_identity: None,
            confirmed_live_default_identity: None,
            last_unified_document_request: None,
            last_unified_audio_request: None,
            #[cfg(test)]
            test_ui: TestUiControls::default(),
            unified_wait_tracking: std::collections::HashMap::new(),
        };
        #[cfg(test)]
        {
            let mut app = app;
            app.install_test_model_catalog();
            app
        }
        #[cfg(not(test))]
        {
            app
        }
    }

    pub fn with_model_selection_runtime(mut self, runtime: ModelSelectionRuntime) -> Self {
        self.inspection_requests = runtime.inspection_requests();
        self.route_availability = runtime.routes;
        self.catalog = None;
        self.projection = None;
        self.catalog_receiver = Some(runtime.catalog);
        self.preference_events = Some(runtime.preference_events);
        self.preference_commands = Some(runtime.preference_commands);
        self.startup_preferences_loaded = false;
        self
    }
}

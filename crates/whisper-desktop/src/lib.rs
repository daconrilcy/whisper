#![forbid(unsafe_code)]

mod reactivity_log;
pub mod ui;

const MINIMUM_WINDOW_SIZE: [f32; 2] = [960.0, 640.0];
pub const TURBO_EDITION: bool = option_env!("WHISPER_DISTRIBUTION_EDITION_TURBO").is_some();

pub struct DesktopStartup {
    pub compute_choice: whisper_core::ComputeChoice,
    pub startup_message: Option<String>,
    pub paths: whisper_core::path_settings::PathSettingsApp,
    pub folder_opener: Box<dyn whisper_core::ports::FolderOpenerPort>,
    pub microphone_port: Box<dyn whisper_core::MicrophonePort>,
    pub gpu_probe: std::sync::mpsc::Receiver<Result<(), String>>,
    pub gpu_inventory: whisper_core::gpu_inventory_app::GpuInventoryApp,
    pub process_started_at_unix_ms: u64,
    pub model_selection: ui::ModelSelectionRuntime,
    pub unified_candidate_enabled: bool,
    pub parakeet_edition_enabled: bool,
    pub reactivity_log_path: Option<std::path::PathBuf>,
}

pub fn run<A: whisper_core::Application + 'static>(
    application: A,
    startup: DesktopStartup,
) -> eframe::Result {
    let DesktopStartup {
        compute_choice,
        startup_message,
        paths,
        folder_opener,
        microphone_port,
        gpu_probe,
        gpu_inventory,
        process_started_at_unix_ms,
        model_selection,
        unified_candidate_enabled,
        parakeet_edition_enabled,
        reactivity_log_path,
    } = startup;
    eframe::run_native(
        "Whisper",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: eframe::egui::ViewportBuilder::default()
                .with_min_inner_size(MINIMUM_WINDOW_SIZE)
                .with_drag_and_drop(false),
            ..Default::default()
        },
        Box::new(move |_creation_context| {
            let app = if parakeet_edition_enabled {
                ui::DesktopApp::with_microphones(
                    application,
                    compute_choice,
                    startup_message,
                    paths,
                    microphone_port,
                )
            } else {
                ui::DesktopApp::with_turbo_microphones(
                    application,
                    compute_choice,
                    startup_message,
                    paths,
                    microphone_port,
                    reactivity_log_path,
                )
            }
            .with_folder_opener(folder_opener)
            .with_gpu_probe(gpu_probe)
            .with_gpu_inventory(gpu_inventory)
            .with_process_started(process_started_at_unix_ms)
            .with_model_selection_runtime(model_selection)
            .with_unified_candidate_enabled(unified_candidate_enabled)
            .with_parakeet_edition_enabled(parakeet_edition_enabled);
            Ok(Box::new(app))
        }),
    )
}

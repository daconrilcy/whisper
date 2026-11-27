use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, TryRecvError},
};
use std::{collections::HashMap, path::PathBuf, time::Duration};
use whisper_adapters::model_catalog::CatalogSnapshot;
use whisper_adapters::{
    gpu_inventory::WindowsGpuInventoryPort,
    model_catalog::LocalModelCatalog,
    path_settings::WindowsModelPreferencePort,
    path_settings::WindowsPathPort,
    supervisor::WorkerPaths,
    worker_ipc::{AsyncImportIo, probe_cuda_worker},
};
use whisper_core::gpu_inventory_app::GpuInventoryApp;
use whisper_core::model_selection_app::ModelCommandGuard;
use whisper_core::path_settings::{
    ModelPreferenceSaveStatus, ModelPreferencesApp, PreferenceOrigin, StartupComputePreference,
};
use whisper_core::path_settings::{PathDefaults, PathSettingsApp};
use whisper_core::{
    AppCommand, AppView, Application, ApplicationError, ComputeChoice, ImportApplication,
    ImportEffect, ImportIoPort,
    model_catalog::{ModelAvailability, ModelId},
    model_registry,
};
use whisper_desktop::ui::{
    ModelPreferenceCommand, ModelPreferenceEvent, ModelRouteAvailability, ModelSelectionRuntime,
    model_preference_command_channel,
};

mod distribution_edition;
mod edition_admission;
mod model_catalog;
#[cfg(test)]
use distribution_edition::personal_worker_paths;
#[cfg(test)]
#[path = "root/tests/msix_paths.rs"]
mod msix_paths_tests;
use distribution_edition::{PACKAGED_DISTRIBUTION, TURBO_DISTRIBUTION};

pub struct DesktopComposition {
    pub application: DesktopAdmissionApplication<AsyncImportIo>,
    pub compute_choice: ComputeChoice,
    pub unified_candidate_enabled: bool,
    pub startup_message: Option<String>,
    pub paths: PathSettingsApp,
    pub folder_opener: Box<dyn whisper_core::ports::FolderOpenerPort>,
    pub gpu_probe: Receiver<Result<(), String>>,
    pub gpu_inventory: GpuInventoryApp,
    pub model_selection: ModelSelectionRuntime,
    pub reactivity_log_path: Option<PathBuf>,
}

pub fn compose() -> DesktopComposition {
    let runtime_roots = if PACKAGED_DISTRIBUTION {
        distribution_edition::current_runtime_roots()
    } else {
        Ok(None)
    };
    let runtime_root_error = runtime_roots.as_ref().err().cloned();
    let runtime_roots = runtime_roots.ok().flatten();
    let personal_root = distribution_edition::personal_root(runtime_roots.as_ref()).or_else(|| {
        runtime_root_error
            .is_none()
            .then(personal_install_root)
            .flatten()
    });
    let turbo_root = distribution_edition::data_root(runtime_roots.as_ref()).or_else(|| {
        runtime_root_error
            .is_none()
            .then(|| distribution_edition::turbo_install_root(std::env::var_os("LOCALAPPDATA")))?
    });
    let asset_root = distribution_edition::assets_root(runtime_roots.as_ref()).or_else(|| {
        runtime_root_error
            .is_none()
            .then(|| turbo_root.clone())
            .flatten()
    });
    let repository_root = if PACKAGED_DISTRIBUTION || cfg!(feature = "personal-install") {
        PathBuf::new()
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf()
    };
    let model_root = distribution_edition::model_root(
        asset_root.as_deref(),
        personal_root.as_deref(),
        cfg!(feature = "personal-install"),
        repository_root,
        TURBO_DISTRIBUTION,
    );
    let turbo_log_paths = turbo_root.as_deref().map(distribution_edition::log_paths);
    let (inspection_requests, catalog_receiver, admission_receiver) =
        model_catalog::start_catalog_service_for_edition(model_root.clone(), TURBO_DISTRIBUTION);

    let (preference_command_sender, preference_command_receiver) =
        model_preference_command_channel();
    let preference_command_sender = preference_command_sender
        .with_inspection_requests(inspection_requests.clone())
        .with_parakeet_enabled(!TURBO_DISTRIBUTION);
    let (preference_event_sender, preference_event_receiver) = std::sync::mpsc::sync_channel(4);
    let personal_install = cfg!(feature = "personal-install");
    let preference_root =
        if TURBO_DISTRIBUTION || runtime_roots.as_ref().is_some_and(|roots| roots.msix) {
            turbo_root.as_ref()
        } else {
            personal_root.as_ref()
        };
    let preference_file = preference_root.map(|root| distribution_edition::settings_path(root));
    let preference_model_path = if TURBO_DISTRIBUTION {
        model_root
            .join(
                model_registry::model(ModelId::WhisperLargeV3Turbo)
                    .artifact
                    .file_name,
            )
            .to_string_lossy()
            .into_owned()
    } else {
        whisper_desktop::ui::default_model_path()
    };
    std::thread::spawn(move || {
        if (personal_install || TURBO_DISTRIBUTION) && preference_file.is_none() {
            let _ = preference_event_sender.send(ModelPreferenceEvent::Initialized {
                model: None,
                model_origin: PreferenceOrigin::Default,
                startup_compute: StartupComputePreference::Auto,
                compute_origin: PreferenceOrigin::Default,
                notice: Some(if TURBO_DISTRIBUTION {
                    "Édition Turbo indisponible : LOCALAPPDATA n'est pas défini.".into()
                } else {
                    "Profil Perso indisponible : LOCALAPPDATA n'est pas défini.".into()
                }),
            });
            return;
        }
        let preference_port: Box<dyn whisper_core::path_settings::ModelPreferencePort> =
            if personal_install || TURBO_DISTRIBUTION {
                Box::new(WindowsModelPreferencePort::new_at(
                    preference_file.expect("preference root checked above"),
                    preference_model_path,
                ))
            } else {
                Box::new(WindowsModelPreferencePort::new())
            };
        let preferences = ModelPreferencesApp::new(preference_port);
        let Ok(mut preferences) = preferences else {
            let _ = preference_event_sender.send(ModelPreferenceEvent::Initialized {
                model: None,
                model_origin: PreferenceOrigin::Default,
                startup_compute: StartupComputePreference::Auto,
                compute_origin: PreferenceOrigin::Default,
                notice: Some("Impossible de lire les préférences de modèle.".into()),
            });
            return;
        };
        let preferred_model = distribution_edition::preferred_model(preferences.preferred_model);
        let notice =
            if distribution_edition::ignores_parakeet_preference(preferences.preferred_model) {
                Some(
                    "La préférence Parakeet enregistrée est ignorée dans cette édition Turbo."
                        .into(),
                )
            } else {
                preferences.legacy_path_notice()
            };
        if preference_event_sender
            .send(ModelPreferenceEvent::Initialized {
                model: preferred_model,
                model_origin: preferences.model_origin,
                startup_compute: preferences.startup_compute,
                compute_origin: preferences.compute_origin,
                notice,
            })
            .is_err()
        {
            return;
        }
        while let Ok(commands) = preference_command_receiver.recv() {
            for command in commands {
                match command {
                    ModelPreferenceCommand::ChooseModel(model) => preferences.choose_model(model),
                    ModelPreferenceCommand::ChooseStartupCompute(choice) => {
                        preferences.choose_startup_compute(choice)
                    }
                }
                let (revision, message) = match preferences.save_status() {
                    Some(ModelPreferenceSaveStatus::Saved { revision }) => (
                        *revision,
                        format!("Préférence enregistrée (révision {revision})."),
                    ),
                    Some(ModelPreferenceSaveStatus::Failed { revision, error }) => {
                        (*revision, format!("Préférence non enregistrée : {error}"))
                    }
                    None => (0, "Aucun accusé de sauvegarde reçu.".into()),
                };
                if preference_event_sender
                    .send(ModelPreferenceEvent::Saved { revision, message })
                    .is_err()
                {
                    return;
                }
            }
        }
    });
    let path_port = if TURBO_DISTRIBUTION || runtime_roots.as_ref().is_some_and(|roots| roots.msix)
    {
        turbo_root.as_ref().map(|root| {
            Box::new(WindowsPathPort::new_at(
                distribution_edition::settings_path(root),
            )) as Box<dyn whisper_core::path_settings::PathPort>
        })
    } else if cfg!(feature = "personal-install") {
        personal_root.as_ref().map(|root| {
            Box::new(WindowsPathPort::new_at(personal_settings_path(root)))
                as Box<dyn whisper_core::path_settings::PathPort>
        })
    } else {
        Some(Box::new(WindowsPathPort::new()) as Box<dyn whisper_core::path_settings::PathPort>)
    };
    let paths = PathSettingsApp::new(
        PathDefaults {
            audio_directory: whisper_desktop::ui::default_audio_directory(),
            model_path: distribution_edition::default_model_path(
                cfg!(feature = "personal-install"),
                &model_root,
                whisper_desktop::ui::default_model_path(),
                TURBO_DISTRIBUTION,
            ),
            destination: whisper_desktop::ui::default_destination(),
        },
        path_port.unwrap_or_else(|| Box::new(WindowsPathPort::new_at(PathBuf::new()))),
    );
    let executable = (!PACKAGED_DISTRIBUTION)
        .then(|| std::env::current_exe().ok())
        .flatten();
    let worker_path = |worker_name: &str| {
        distribution_edition::worker_path(
            asset_root.as_deref(),
            executable.as_deref(),
            worker_name,
            cfg!(feature = "personal-install"),
            PACKAGED_DISTRIBUTION,
        )
    };
    let workers = WorkerPaths {
        cpu: worker_path("whisper-worker-cpu.exe"),
        gpu: worker_path("whisper-worker-gpu.exe"),
    };
    let inventory_worker = workers.gpu.clone();
    let (sender, receiver) = mpsc::channel();
    let gpu_worker = workers.gpu.clone();
    std::thread::spawn(move || {
        let result = probe_cuda_worker(&gpu_worker);
        let _ = sender.send(result);
    });
    let historical_model_path = whisper_desktop::ui::default_model_path();
    let cpu_parakeet = configured_parakeet_worker();
    let gpu_parakeet = configured_gpu_parakeet_worker();
    let route_availability = ModelRouteAvailability {
        turbo_cpu: workers.cpu.is_file(),
        turbo_gpu: workers.gpu.is_file(),
        parakeet_cpu: cpu_parakeet
            .as_ref()
            .is_some_and(parakeet_worker_runtime_is_qualified),
        parakeet_gpu: gpu_parakeet
            .as_ref()
            .is_some_and(parakeet_gpu_worker_runtime_is_qualified),
    };
    let snapshot_registry = reprocessing_snapshot_registry_root(turbo_root.as_deref());
    let native_candidate_enabled = !TURBO_DISTRIBUTION
        && cfg!(feature = "personal-install")
        && std::env::var_os("WHISPER_PARAKEET_UNIFIED_NATIVE_CANDIDATE").as_deref()
            == Some(std::ffi::OsStr::new("1"));
    let io = if native_candidate_enabled {
        AsyncImportIo::start_with_model_catalog_and_parakeet_routes_and_snapshot_registry_native_candidate(
            workers,
            model_root.clone(),
            historical_model_path.clone(),
            cpu_parakeet,
            gpu_parakeet,
            snapshot_registry,
        )
    } else {
        AsyncImportIo::start_with_model_catalog_and_parakeet_routes_and_snapshot_registry(
            workers,
            model_root.clone(),
            historical_model_path.clone(),
            cpu_parakeet,
            gpu_parakeet,
            snapshot_registry,
        )
    };
    let application = guarded_application_for_edition(
        io,
        &model_root,
        historical_model_path,
        admission_receiver,
        TURBO_DISTRIBUTION,
    )
    .with_inspection_requests(inspection_requests);
    let gpu_log_route = distribution_edition::gpu_inventory_log_route(
        turbo_root.as_deref(),
        runtime_roots.as_ref().is_some_and(|roots| roots.msix) || runtime_root_error.is_some(),
        TURBO_DISTRIBUTION,
    );
    let inventory = WindowsGpuInventoryPort::new(inventory_worker);
    let gpu_inventory = match gpu_log_route {
        distribution_edition::GpuInventoryLogRoute::Default => inventory,
        distribution_edition::GpuInventoryLogRoute::Disabled => inventory.without_log(),
        distribution_edition::GpuInventoryLogRoute::Explicit(path) => inventory.with_log_path(path),
    };
    DesktopComposition {
        application,
        compute_choice: ComputeChoice::Cpu,
        unified_candidate_enabled: native_candidate_enabled,
        startup_message: if let Some(error) = runtime_root_error {
            Some(format!("Racines MSIX indisponibles : {error}"))
        } else if TURBO_DISTRIBUTION && turbo_root.is_none() {
            Some("Édition Turbo indisponible : LOCALAPPDATA n'est pas défini.".into())
        } else if cfg!(feature = "personal-install") && personal_root.is_none() {
            Some("Profil Perso indisponible : LOCALAPPDATA n'est pas défini.".into())
        } else {
            Some("Vérification du GPU en cours…".into())
        },
        paths,
        folder_opener: Box::new(whisper_adapters::open_folder::WindowsFolderOpener),
        gpu_probe: receiver,
        gpu_inventory: GpuInventoryApp::new(Box::new(gpu_inventory)),
        model_selection: ModelSelectionRuntime {
            catalog: catalog_receiver,
            preference_events: preference_event_receiver,
            preference_commands: preference_command_sender,
            routes: Some(route_availability),
        },
        reactivity_log_path: if PACKAGED_DISTRIBUTION {
            turbo_log_paths.map(|(reactivity_log, _)| reactivity_log)
        } else {
            None
        },
    }
}

fn configured_parakeet_worker() -> Option<whisper_adapters::parakeet_import::ParakeetWorkerPaths> {
    if PACKAGED_DISTRIBUTION {
        let Ok(Some(roots)) = distribution_edition::current_runtime_roots() else {
            return None;
        };
        if roots.msix {
            return distribution_edition::msix_cpu_parakeet_worker(Some(&roots));
        }
    }
    configured_parakeet_worker_for_edition(TURBO_DISTRIBUTION, |name| std::env::var_os(name))
}

fn configured_parakeet_worker_for_edition(
    turbo_edition: bool,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<whisper_adapters::parakeet_import::ParakeetWorkerPaths> {
    if turbo_edition {
        return None;
    }
    if cfg!(feature = "personal-install") {
        let root = personal_install_root()?;
        return Some(distribution_edition::personal_worker_paths(
            &root,
            whisper_core::model_catalog::Backend::Cpu,
        ));
    }
    let runtime_root = PathBuf::from(variable("PARAKEET_L2_RUNTIME_ROOT")?);
    Some(whisper_adapters::parakeet_import::ParakeetWorkerPaths {
        executable: variable("PARAKEET_L2_CPU_WORKER")
            .map(PathBuf::from)
            .unwrap_or_else(|| runtime_root.join("worker/parakeet-worker.exe")),
        native_dir: variable("PARAKEET_L2_CPU_NATIVE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| runtime_root.join("native")),
        model: variable("PARAKEET_L2_MODEL")
            .map(PathBuf::from)
            .unwrap_or_else(|| runtime_root.join("runtime/model/parakeet-tdt-0.6b-v3.q8_0.gguf")),
        runtime_root: runtime_root.clone(),
    })
}

fn configured_gpu_parakeet_worker() -> Option<whisper_adapters::parakeet_import::ParakeetWorkerPaths>
{
    configured_gpu_parakeet_worker_for_distribution(
        distribution_edition::DUAL_DISTRIBUTION,
        TURBO_DISTRIBUTION,
        |name| std::env::var_os(name),
    )
}

fn configured_gpu_parakeet_worker_for_distribution(
    dual_distribution: bool,
    turbo_distribution: bool,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<whisper_adapters::parakeet_import::ParakeetWorkerPaths> {
    if dual_distribution {
        None
    } else {
        configured_gpu_parakeet_worker_for_edition(turbo_distribution, variable)
    }
}

fn configured_gpu_parakeet_worker_for_edition(
    turbo_edition: bool,
    variable: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<whisper_adapters::parakeet_import::ParakeetWorkerPaths> {
    if turbo_edition {
        return None;
    }
    if cfg!(feature = "personal-install") {
        let root = personal_install_root()?;
        return Some(distribution_edition::personal_worker_paths(
            &root,
            whisper_core::model_catalog::Backend::Gpu,
        ));
    }
    let runtime_root = PathBuf::from(variable("PARAKEET_L2_RUNTIME_ROOT")?);
    Some(whisper_adapters::parakeet_import::ParakeetWorkerPaths {
        executable: PathBuf::from(variable("PARAKEET_L2_WORKER")?),
        native_dir: PathBuf::from(variable("PARAKEET_L2_NATIVE_DIR")?),
        model: PathBuf::from(variable("PARAKEET_L2_MODEL")?),
        runtime_root,
    })
}

fn personal_install_root() -> Option<PathBuf> {
    if !cfg!(feature = "personal-install") {
        return None;
    }
    distribution_edition::private_install_root(
        std::env::var_os("LOCALAPPDATA"),
        distribution_edition::DUAL_DISTRIBUTION,
    )
}

fn turbo_install_root(local_app_data: Option<std::ffi::OsString>) -> Option<PathBuf> {
    local_app_data
        .map(PathBuf::from)
        .map(|root| root.join("WhisperTurbo"))
}

fn personal_settings_path(root: &std::path::Path) -> PathBuf {
    distribution_edition::settings_path(root)
}

fn reprocessing_snapshot_registry_root(turbo_root: Option<&std::path::Path>) -> Option<PathBuf> {
    if PACKAGED_DISTRIBUTION {
        return turbo_root.map(|root| root.join("settings/reprocessing-snapshots"));
    }
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Whisper")
            .join("settings/reprocessing-snapshots")
    })
}

fn qualify_parakeet_catalog_entry(snapshot: &mut CatalogSnapshot) {
    use whisper_core::model_catalog::{Backend, ModelId};
    if !snapshot.entries.iter().any(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3 && entry.availability == ModelAvailability::Ready
    }) {
        return;
    }
    let record = model_registry::model(ModelId::ParakeetTdt06BV3);
    let qualification_builds = if distribution_edition::DUAL_DISTRIBUTION {
        whisper_adapters::archive::ArchiveQualificationKey::parakeet_dual_cpu()
            .map(|key| (key.runtime_build, key.worker_build))
    } else {
        let key = if cfg!(feature = "personal-install") {
            model_registry::personal_configuration_key(record, Backend::Cpu)
        } else {
            model_registry::configuration_key(record, Backend::Cpu)
        };
        Some((key.runtime_build, key.worker_build))
    };
    let catalog_model_ready = snapshot.entries.iter().any(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3
            && entry.availability == ModelAvailability::Ready
            && entry.observed_sha256.as_deref() == Some(record.artifact.sha256)
            && entry.observed_size_bytes == Some(record.artifact.size_bytes)
    });
    let qualified = catalog_model_ready
        && qualification_builds.is_some_and(|(runtime_build, worker_build)| {
            configured_parakeet_worker().is_some_and(|paths| {
                paths
                    .verify_qualification(record.artifact.sha256, &runtime_build, &worker_build)
                    .is_ok()
            })
        });
    apply_parakeet_key_availability(snapshot, qualified);
    apply_parakeet_gpu_availability(snapshot, parakeet_gpu_route_is_qualified(snapshot));
}

fn parakeet_gpu_route_is_qualified(snapshot: &CatalogSnapshot) -> bool {
    if !parakeet_artifact_matches(snapshot) {
        return false;
    }
    configured_gpu_parakeet_worker()
        .as_ref()
        .is_some_and(parakeet_gpu_worker_runtime_is_qualified)
}

fn parakeet_gpu_worker_runtime_is_qualified(
    paths: &whisper_adapters::parakeet_import::ParakeetWorkerPaths,
) -> bool {
    paths
        .gpu_qualification_key(whisper_core::parakeet_ipc::PARAKEET_PROFILE_IMPORT_SINGLE_PASS)
        .is_ok_and(|actual| {
            if cfg!(feature = "personal-install") {
                actual.is_registered_personal_import()
            } else {
                actual == whisper_adapters::archive::ArchiveQualificationKey::parakeet_gpu_test()
            }
        })
}
fn gpu_worker_file_metadata(
    paths: &whisper_adapters::parakeet_import::ParakeetWorkerPaths,
) -> Option<Vec<whisper_adapters::model_catalog::ArtifactFileIdentity>> {
    const GPU_DLLS: [&str; 9] = [
        "cublas64_12.dll",
        "cublasLt64_12.dll",
        "cudart64_12.dll",
        "nemo_speech_asr_c.dll",
        "nemo_speech_asr.dll",
        "ggml.dll",
        "ggml-base.dll",
        "ggml-cpu.dll",
        "ggml-cuda.dll",
    ];
    let mut metadata = vec![file_metadata(&paths.executable)?];
    metadata.extend(
        GPU_DLLS
            .into_iter()
            .map(|name| file_metadata(&paths.native_dir.join(name)))
            .collect::<Option<Vec<_>>>()?,
    );
    Some(metadata)
}

fn parakeet_worker_runtime_is_qualified(
    paths: &whisper_adapters::parakeet_import::ParakeetWorkerPaths,
) -> bool {
    let record = model_registry::model(ModelId::ParakeetTdt06BV3);
    let key = if cfg!(feature = "personal-install") {
        model_registry::personal_configuration_key(
            record,
            whisper_core::model_catalog::Backend::Cpu,
        )
    } else {
        model_registry::configuration_key(record, whisper_core::model_catalog::Backend::Cpu)
    };
    paths
        .verify_worker_runtime(&key.runtime_build, &key.worker_build)
        .is_ok()
}

fn file_metadata(
    path: &std::path::Path,
) -> Option<whisper_adapters::model_catalog::ArtifactFileIdentity> {
    let identity = whisper_adapters::model_catalog::artifact_file_identity(path).ok()?;
    Some(identity)
}

fn parakeet_artifact_matches(snapshot: &CatalogSnapshot) -> bool {
    let record = model_registry::model(ModelId::ParakeetTdt06BV3);
    snapshot.entries.iter().any(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3
            && entry.observed_sha256.as_deref() == Some(record.artifact.sha256)
            && entry.observed_size_bytes == Some(record.artifact.size_bytes)
    })
}

fn parakeet_available(snapshot: &CatalogSnapshot) -> bool {
    snapshot.entries.iter().any(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3 && entry.availability == ModelAvailability::Ready
    })
}

fn apply_parakeet_key_availability(snapshot: &mut CatalogSnapshot, key_verified: bool) {
    use whisper_core::model_catalog::ModelId;
    if !snapshot.entries.iter().any(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3
            && entry.availability != ModelAvailability::Uninspected
    }) {
        return;
    }
    let catalog_model_ready = parakeet_artifact_matches(snapshot);
    if !(key_verified && catalog_model_ready)
        && let Some(entry) = snapshot
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
    {
        entry.availability = ModelAvailability::Missing;
        entry.diagnostic = Some(
            "Worker, DLL ou modèle Parakeet absent ou différent de la fiche Test qualifiée.".into(),
        );
    } else if key_verified
        && catalog_model_ready
        && let Some(entry) = snapshot
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
    {
        entry.availability = ModelAvailability::Ready;
        entry.diagnostic = None;
    }
}

fn apply_parakeet_gpu_availability(snapshot: &mut CatalogSnapshot, gpu_verified: bool) {
    if let Some(entry) = snapshot.entries.iter_mut().find(|entry| {
        entry.id == ModelId::ParakeetTdt06BV3 && entry.availability == ModelAvailability::Ready
    }) {
        if gpu_verified {
            if entry
                .diagnostic
                .as_deref()
                .is_some_and(|text| text.starts_with("GPU indisponible :"))
            {
                entry.diagnostic = None;
            }
        } else {
            entry.diagnostic = Some(
                "GPU indisponible : worker ou DLL absent, divergent de la fiche Test qualifiée."
                    .into(),
            );
        }
    }
}

pub struct DesktopAdmissionApplication<P> {
    inner: ImportApplication<DeferredGpuCandidateIo<P>>,
    admission_catalog: Receiver<CatalogSnapshot>,
    admission_guard: Option<ModelCommandGuard>,
    admission_catalog_failed: bool,
    historical_model_path: String,
    admission_notice: Option<String>,
    inspection_requests: Option<whisper_desktop::ui::CatalogInspectionSender>,
    admission_generation: u64,
    inspection_interests: std::collections::BTreeMap<InspectionActionKey, InspectionInterest>,
    visible_inspection: Option<InspectionActionKey>,
    inspection_sequence: u64,
    admission_snapshot: CatalogSnapshot,
    pending_gpu_candidates: PendingGpuCandidates,
    turbo_edition: bool,
}

type GpuCandidateKey = (whisper_core::JobId, whisper_core::Generation);
type GpuCandidate = Option<whisper_core::gpu_inventory::GpuRuntimeIdentity>;
type GpuCandidateMap = HashMap<GpuCandidateKey, GpuCandidate>;
type PortResult<T> = Result<T, whisper_core::ports::PortError>;

#[derive(Clone, Default)]
struct PendingGpuCandidates(Arc<Mutex<GpuCandidateMap>>);

impl PendingGpuCandidates {
    fn insert(&self, identity: GpuCandidateKey, candidate: GpuCandidate) -> PortResult<()> {
        self.0
            .lock()
            .map_err(|_| whisper_core::ports::PortError::Unavailable)?
            .insert(identity, candidate);
        Ok(())
    }

    fn candidate(&self, identity: &GpuCandidateKey) -> PortResult<Option<GpuCandidate>> {
        Ok(self
            .0
            .lock()
            .map_err(|_| whisper_core::ports::PortError::Unavailable)?
            .get(identity)
            .cloned())
    }

    fn remove(&self, identity: &GpuCandidateKey) -> PortResult<Option<GpuCandidate>> {
        Ok(self
            .0
            .lock()
            .map_err(|_| whisper_core::ports::PortError::Unavailable)?
            .remove(identity))
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.0.lock().is_ok_and(|values| values.is_empty())
    }
}

struct DeferredGpuCandidateIo<P> {
    inner: P,
    pending_gpu_candidates: PendingGpuCandidates,
}

impl<P: ImportIoPort> ImportIoPort for DeferredGpuCandidateIo<P> {
    fn submit(&mut self, effect: ImportEffect) -> PortResult<()> {
        if let ImportEffect::ProcessQueued(request) = &effect {
            let identity = (request.job_id, request.generation);
            let candidate = self.pending_gpu_candidates.candidate(&identity)?;
            if let Some(candidate) = candidate {
                self.inner.submit(ImportEffect::SetGpuCandidate {
                    job_id: identity.0,
                    generation: identity.1,
                    candidate,
                })?;
                self.pending_gpu_candidates.remove(&identity)?;
            }
        }
        self.inner.submit(effect)
    }

    fn poll(&mut self) -> PortResult<Option<whisper_core::ports::ImportEvent>> {
        self.inner.poll()
    }
}

fn guarded_application<P: ImportIoPort>(
    io: P,
    model_root: &std::path::Path,
    historical_model_path: String,
    admission_catalog: Receiver<CatalogSnapshot>,
) -> DesktopAdmissionApplication<P> {
    guarded_application_for_edition(
        io,
        model_root,
        historical_model_path,
        admission_catalog,
        false,
    )
}

fn guarded_application_for_edition<P: ImportIoPort>(
    io: P,
    model_root: &std::path::Path,
    historical_model_path: String,
    admission_catalog: Receiver<CatalogSnapshot>,
    turbo_edition: bool,
) -> DesktopAdmissionApplication<P> {
    let pending_gpu_candidates = PendingGpuCandidates::default();
    edition_admission::guarded_application_for_edition(
        io,
        model_root,
        historical_model_path,
        admission_catalog,
        turbo_edition,
        pending_gpu_candidates,
    )
}

impl<P: ImportIoPort> DesktopAdmissionApplication<P> {
    fn with_inspection_requests(
        mut self,
        requests: whisper_desktop::ui::CatalogInspectionSender,
    ) -> Self {
        self.inspection_requests = Some(requests);
        self.admission_guard = Some(self.guard_for_snapshot(&self.admission_snapshot));
        self
    }

    fn guard_for_snapshot(&self, snapshot: &CatalogSnapshot) -> ModelCommandGuard {
        let paths = distribution_edition::admission_paths(
            snapshot,
            &self.historical_model_path,
            self.turbo_edition,
        );
        ModelCommandGuard::new_with_model_paths(
            snapshot.engine_snapshot_for_edition(Vec::new(), !self.turbo_edition),
            snapshot.generation,
            paths,
        )
    }

    fn requested_model(&self, path: &str) -> Option<ModelId> {
        use whisper_core::model_selection_app::is_known_historical_path;
        if is_known_historical_path(path, &self.historical_model_path) {
            return Some(ModelId::WhisperLargeV3Turbo);
        }
        self.admission_snapshot
            .entries
            .iter()
            .find(|entry| is_known_historical_path(path, &entry.path.to_string_lossy()))
            .map(|entry| entry.id)
    }

    fn inspection_notice(&mut self, command: &AppCommand, reason: AdmissionFailure) -> String {
        let id = match reason {
            AdmissionFailure::NotInspected(id) => id,
            AdmissionFailure::Unavailable(reason) => {
                return format!("Modèle indisponible : {reason}");
            }
        };
        let action = match command {
            AppCommand::ProcessQueued { .. } => "cliquez à nouveau sur Traiter après vérification",
            AppCommand::ResumeInterrupted { .. } => {
                "confirmez à nouveau la reprise après vérification"
            }
            _ => "relancez l'action après vérification",
        };
        let key = inspection_action_key(command).expect("model-bearing admission refusal");
        let superseded = self
            .inspection_interests
            .iter()
            .filter_map(|(previous, interest)| {
                (*previous != key && previous.kind == key.kind && !interest.queue_visible)
                    .then_some(*previous)
            })
            .collect::<Vec<_>>();
        for previous in superseded {
            self.release_inspection(previous);
        }
        match self
            .inspection_requests
            .as_ref()
            .map(|requests| requests.command(id))
        {
            Some(Ok(version)) => {
                let queue_visible = key.kind.is_queued()
                    && self.inner.view().queue.iter().any(|entry| {
                        entry.request.job_id.0 == key.job
                            && entry.request.generation.get() == key.generation
                    });
                self.inspection_sequence = self.inspection_sequence.saturating_add(1);
                self.inspection_interests.insert(
                    key,
                    InspectionInterest {
                        model: id,
                        version,
                        action,
                        queue_visible,
                        sequence: self.inspection_sequence,
                    },
                );
                self.visible_inspection = Some(key);
                format!("Vérification du modèle en cours ; {action}.")
            }
            _ => {
                "Catalogue de modèles indisponible : demande de vérification non transmise.".into()
            }
        }
    }

    fn update_inspection_notice(&mut self) {
        let Some(interest) = self
            .visible_inspection
            .and_then(|key| self.inspection_interests.get(&key))
        else {
            return;
        };
        let completed = self.inspection_requests.as_ref().is_some_and(|requests| {
            requests.observation_completes(
                interest.model,
                interest.version,
                self.admission_snapshot.generation,
            )
        });
        self.admission_notice = Some(if completed {
            let entry = self
                .admission_snapshot
                .entries
                .iter()
                .find(|entry| entry.id == interest.model)
                .expect("known model");
            if entry.availability == ModelAvailability::Ready {
                format!("Modèle vérifié ; {}.", interest.action)
            } else {
                format!(
                    "Vérification du modèle échouée : {}",
                    entry.diagnostic.as_deref().unwrap_or("modèle indisponible")
                )
            }
        } else {
            format!("Vérification du modèle en cours ; {}.", interest.action)
        });
    }

    fn release_inspection(&mut self, key: InspectionActionKey) {
        let Some(removed) = self.inspection_interests.remove(&key) else {
            return;
        };
        if !self
            .inspection_interests
            .values()
            .any(|interest| interest.model == removed.model)
            && let Some(requests) = &self.inspection_requests
        {
            requests.command_finished(removed.model);
        }
        if self.visible_inspection == Some(key) {
            self.visible_inspection = self
                .inspection_interests
                .iter()
                .max_by_key(|(_, interest)| interest.sequence)
                .map(|(key, _)| *key);
            self.admission_notice = None;
            self.update_inspection_notice();
        }
    }

    fn reconcile_inspection_interests(&mut self, view: &AppView) {
        let removed = self
            .inspection_interests
            .iter_mut()
            .filter_map(|(key, interest)| {
                if !key.kind.is_queued() {
                    return None;
                }
                let present = view.queue.iter().any(|entry| {
                    entry.request.job_id.0 == key.job
                        && entry.request.generation.get() == key.generation
                });
                let removed = interest.queue_visible && !present;
                interest.queue_visible |= present;
                removed.then_some(*key)
            })
            .collect::<Vec<_>>();
        for key in removed {
            self.release_inspection(key);
        }
    }

    fn abandon_inspection_actions(&mut self, command: &AppCommand) {
        let target = match command {
            AppCommand::Stop { job_id, generation }
            | AppCommand::Quit { job_id, generation }
            | AppCommand::StopUnifiedLive { job_id, generation } => {
                Some((job_id.0, generation.get()))
            }
            _ => None,
        };
        let cancelled = self
            .inspection_interests
            .keys()
            .filter(|key| {
                target
                    .is_some_and(|(job, generation)| key.job == job && key.generation == generation)
                    || matches!(command, AppCommand::CancelDuplicateImport)
                        && matches!(
                            key.kind,
                            InspectionActionKind::StartImport | InspectionActionKind::EnqueueImport
                        )
            })
            .copied()
            .collect::<Vec<_>>();
        for key in cancelled {
            self.release_inspection(key);
        }
    }

    fn poll_admission_catalog(&mut self) {
        loop {
            match self.admission_catalog.try_recv() {
                Ok(mut snapshot) => {
                    if self
                        .inspection_requests
                        .as_ref()
                        .is_some_and(|requests| !requests.refresh_snapshot(&mut snapshot))
                    {
                        continue;
                    }
                    if snapshot.generation < self.admission_generation {
                        continue;
                    }
                    self.admission_generation = snapshot.generation;
                    let paths = distribution_edition::admission_paths(
                        &snapshot,
                        &self.historical_model_path,
                        self.turbo_edition,
                    );
                    let guard = ModelCommandGuard::new_with_model_paths(
                        snapshot.engine_snapshot_for_edition(Vec::new(), !self.turbo_edition),
                        snapshot.generation,
                        paths,
                    );
                    self.admission_guard = Some(guard);
                    self.admission_snapshot = snapshot;
                    self.update_inspection_notice();
                    self.admission_catalog_failed = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.admission_catalog_failed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }

    fn admission_result(&self, command: &AppCommand) -> Option<Result<(), AdmissionFailure>> {
        let import = match command {
            AppCommand::StartImport { request }
            | AppCommand::EnqueueImport { request }
            | AppCommand::ProcessQueued { request }
            | AppCommand::ResumeInterrupted { request } => Some(request),
            _ => None,
        };
        let live = match command {
            AppCommand::StartLiveConfigured { request }
            | AppCommand::StartUnifiedLiveConfigured { request }
            | AppCommand::StartDirectLiveConfigured { request } => Some(request),
            _ => None,
        };
        if import.is_none() && live.is_none() {
            return None;
        }
        if self.inspection_requests.is_some() && self.admission_catalog_failed {
            return Some(Err(AdmissionFailure::Unavailable(
                "catalogue de modèles indisponible",
            )));
        }
        let Some(guard) = self.admission_guard.as_ref() else {
            return Some(Err(AdmissionFailure::Unavailable(
                if self.admission_catalog_failed {
                    "catalogue de modèles indisponible"
                } else {
                    "catalogue de modèles en cours de vérification"
                },
            )));
        };
        let path = import
            .map(|request| request.model_path.as_str())
            .or_else(|| live.map(|request| request.model_path.as_str()))
            .expect("model-bearing command");
        let model = self.requested_model(path);
        let stale_snapshot = model
            .filter(|id| {
                self.inspection_requests.as_ref().is_some_and(|requests| {
                    !requests.model_is_current(*id, self.admission_snapshot.generation)
                })
            })
            .map(|id| {
                let mut snapshot = self.admission_snapshot.clone();
                if let Some(entry) = snapshot.entries.iter_mut().find(|entry| entry.id == id) {
                    entry.availability = ModelAvailability::Uninspected;
                }
                self.guard_for_snapshot(&snapshot)
            });
        let guard = stale_snapshot.as_ref().unwrap_or(guard);
        let result = if let Some(request) = import {
            guard.admit_import(
                request,
                whisper_core::model_selection_app::InferencePath::Import,
            )
        } else {
            guard.admit_live(live.expect("live request matched above"))
        };
        Some(result.map(|_| ()).map_err(|error| match error {
            whisper_core::model_selection_app::SelectionRefusal::UnknownHistoricalModelPath => {
                AdmissionFailure::Unavailable("chemin ou empreinte non reconnu dans le catalogue")
            }
            whisper_core::model_selection_app::SelectionRefusal::Capability(
                whisper_core::engine_capabilities::Refusal {
                    cause: whisper_core::engine_capabilities::RefusalCause::ModelNotInspected,
                },
            ) if model.is_some() => {
                AdmissionFailure::NotInspected(model.expect("recognized model"))
            }
            whisper_core::model_selection_app::SelectionRefusal::Capability(_) => {
                AdmissionFailure::Unavailable("combinaison modèle, calcul ou langue non admissible")
            }
        }))
    }

    fn core_refuses_before_effect(&self, command: &AppCommand) -> bool {
        let view = self.inner.view();
        let active = view.active_job.is_some_and(|(_, state)| {
            !matches!(
                state,
                whisper_core::JobState::Complete
                    | whisper_core::JobState::Recoverable
                    | whisper_core::JobState::Cancelled
            )
        });
        match command {
            AppCommand::StartImport { .. } => view.close_requested,
            AppCommand::StartLiveConfigured { .. }
            | AppCommand::StartUnifiedLiveConfigured { .. }
            | AppCommand::StartDirectLiveConfigured { .. } => view.close_requested || active,
            AppCommand::ResumeInterrupted { request } => {
                let identity = (request.job_id, request.generation);
                let next_generation = request.generation.next();
                let resumable = view.queue.iter().any(|entry| {
                    (entry.request.job_id, entry.request.generation) == identity
                        && (entry.status == whisper_core::ports::ImportQueueStatus::Interrupted
                            || (entry.status == whisper_core::ports::ImportQueueStatus::Waiting
                                && entry.intent
                                    == next_generation.map(|generation| {
                                        whisper_core::ports::ImportQueueIntent::ResumeInterrupted {
                                            generation,
                                        }
                                    })))
                });
                view.close_requested || active || next_generation.is_none() || !resumable
            }
            AppCommand::ProcessQueued { request } => {
                let identity = (request.job_id, request.generation);
                let Some(entry) = view
                    .queue
                    .iter()
                    .find(|entry| (entry.request.job_id, entry.request.generation) == identity)
                else {
                    return true;
                };
                let can_process = match entry.status {
                    whisper_core::ports::ImportQueueStatus::Queued
                    | whisper_core::ports::ImportQueueStatus::AwaitingChoice
                    | whisper_core::ports::ImportQueueStatus::Imported => true,
                    whisper_core::ports::ImportQueueStatus::Waiting => {
                        entry.intent == Some(whisper_core::ports::ImportQueueIntent::Transcribe)
                            && view
                                .queue
                                .iter()
                                .filter(|candidate| {
                                    candidate.status
                                        == whisper_core::ports::ImportQueueStatus::Waiting
                                        && candidate.intent.is_some()
                                        && candidate.intent_order.is_some()
                                })
                                .min_by_key(|candidate| candidate.intent_order)
                                .is_some_and(|head| {
                                    (head.request.job_id, head.request.generation) == identity
                                })
                    }
                    _ => false,
                };
                view.close_requested || active || !can_process
            }
            AppCommand::EnqueueImport { .. } => {
                view.close_requested || (active && view.direct_capture_phase.is_some())
            }
            _ => false,
        }
    }
}

#[derive(Debug)]
enum AdmissionFailure {
    NotInspected(ModelId),
    Unavailable(&'static str),
}

impl<P: ImportIoPort> Application for DesktopAdmissionApplication<P> {
    fn dispatch(&mut self, command: AppCommand) -> Result<AppView, ApplicationError> {
        self.reconcile_inspection_interests(&self.inner.view());
        self.abandon_inspection_actions(&command);
        self.poll_admission_catalog();
        if let Some(Err(reason)) = self.admission_result(&command) {
            let notice = self.inspection_notice(&command, reason);
            self.admission_notice = Some(notice.clone());
            if let Some(identity) = gpu_candidate_identity(&command) {
                self.pending_gpu_candidates
                    .remove(&identity)
                    .map_err(|_| ApplicationError::PortUnavailable)?;
            }
            let mut view = self.inner.view();
            view.message = Some(notice);
            return Ok(view);
        }
        self.apply_pending_gpu_candidate(&command)?;
        let is_refresh = matches!(&command, AppCommand::Refresh);
        if matches!(&command, AppCommand::RequestClose) {
            if let Some(requests) = &self.inspection_requests {
                requests.close();
            }
            self.inspection_interests.clear();
            self.visible_inspection = None;
            self.admission_notice = None;
        }
        if let Some(key) = inspection_action_key(&command) {
            self.release_inspection(key);
        }
        let mut view = self.inner.dispatch(command)?;
        self.reconcile_inspection_interests(&view);
        if is_refresh {
            self.update_inspection_notice();
            if let Some(notice) = &self.admission_notice {
                view.message = Some(notice.clone());
            }
        } else {
            self.admission_notice = None;
        }
        Ok(view)
    }

    fn view(&self) -> AppView {
        self.inner.view()
    }

    fn set_gpu_candidate(
        &mut self,
        job_id: whisper_core::JobId,
        generation: whisper_core::Generation,
        candidate: Option<whisper_core::gpu_inventory::GpuRuntimeIdentity>,
    ) -> Result<(), ApplicationError> {
        self.pending_gpu_candidates
            .insert((job_id, generation), candidate)
            .map_err(|_| ApplicationError::PortUnavailable)?;
        Ok(())
    }
}

impl<P: ImportIoPort> DesktopAdmissionApplication<P> {
    fn apply_pending_gpu_candidate(
        &mut self,
        command: &AppCommand,
    ) -> Result<(), ApplicationError> {
        let Some(identity) = gpu_candidate_identity(command) else {
            return Ok(());
        };
        let admission_is_durable = matches!(
            command,
            AppCommand::StartImport { .. } | AppCommand::EnqueueImport { .. }
        );
        if admission_is_durable || !self.core_refuses_before_effect(command) {
            let candidate = self
                .pending_gpu_candidates
                .remove(&identity)
                .map_err(|_| ApplicationError::PortUnavailable)?;
            if let Some(candidate) = candidate {
                self.inner
                    .set_gpu_candidate(identity.0, identity.1, candidate)?;
            }
        }
        Ok(())
    }
}

fn gpu_candidate_identity(
    command: &AppCommand,
) -> Option<(whisper_core::JobId, whisper_core::Generation)> {
    match command {
        AppCommand::ResumeInterrupted { request } => {
            Some((request.job_id, request.generation.next()?))
        }
        AppCommand::StartImport { .. }
        | AppCommand::EnqueueImport { .. }
        | AppCommand::ProcessQueued { .. }
        | AppCommand::StartLiveConfigured { .. }
        | AppCommand::StartUnifiedLiveConfigured { .. }
        | AppCommand::StartDirectLiveConfigured { .. } => command
            .identity()
            .map(|identity| (identity.job_id, identity.generation)),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum InspectionActionKind {
    StartImport,
    EnqueueImport,
    ProcessQueued,
    ResumeInterrupted,
    StartLive,
    StartUnifiedLive,
    StartDirectLive,
}

impl InspectionActionKind {
    fn is_queued(self) -> bool {
        matches!(self, Self::ProcessQueued | Self::ResumeInterrupted)
    }
}

/// Identity/lifetime metadata only: no executable command, configuration or GPU proof.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct InspectionActionKey {
    job: u128,
    generation: u64,
    kind: InspectionActionKind,
}

struct InspectionInterest {
    model: ModelId,
    version: u64,
    action: &'static str,
    queue_visible: bool,
    sequence: u64,
}

fn inspection_action_key(command: &AppCommand) -> Option<InspectionActionKey> {
    let (kind, job, generation) = match command {
        AppCommand::StartImport { request } => (
            InspectionActionKind::StartImport,
            request.job_id,
            request.generation,
        ),
        AppCommand::EnqueueImport { request } => (
            InspectionActionKind::EnqueueImport,
            request.job_id,
            request.generation,
        ),
        AppCommand::ProcessQueued { request } => (
            InspectionActionKind::ProcessQueued,
            request.job_id,
            request.generation,
        ),
        AppCommand::ResumeInterrupted { request } => (
            InspectionActionKind::ResumeInterrupted,
            request.job_id,
            request.generation,
        ),
        AppCommand::StartLiveConfigured { request } => (
            InspectionActionKind::StartLive,
            request.job_id,
            request.generation,
        ),
        AppCommand::StartUnifiedLiveConfigured { request } => (
            InspectionActionKind::StartUnifiedLive,
            request.job_id,
            request.generation,
        ),
        AppCommand::StartDirectLiveConfigured { request } => (
            InspectionActionKind::StartDirectLive,
            request.job_id,
            request.generation,
        ),
        _ => return None,
    };
    Some(InspectionActionKey {
        job: job.0,
        generation: generation.get(),
        kind,
    })
}

#[cfg(test)]
mod tests {
    #[path = "turbo_admission.rs"]
    mod turbo_admission;

    use super::*;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};
    use whisper_core::ports::{ImportEvent, PortError};
    use whisper_core::{
        AppCommand, Application, ComputeChoice, Generation, ImportEffect, ImportRequest, JobConfig,
        JobId, LanguageChoice,
    };

    #[derive(Default)]
    struct RecordingIo {
        effects: std::sync::Arc<std::sync::Mutex<Vec<ImportEffect>>>,
        events: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<ImportEvent>>>,
    }

    impl ImportIoPort for RecordingIo {
        fn submit(&mut self, effect: ImportEffect) -> Result<(), PortError> {
            self.effects.lock().unwrap().push(effect);
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<ImportEvent>, PortError> {
            Ok(self.events.lock().unwrap().pop_front())
        }
    }

    fn fixture_root(name: &str) -> PathBuf {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .to_path_buf();
        let base = if let Some(configured) = std::env::var_os("WHISPER_DESKTOP_TEST_ROOT") {
            let configured = PathBuf::from(configured)
                .canonicalize()
                .expect("WHISPER_DESKTOP_TEST_ROOT must exist and resolve canonically");
            let repository = repo.canonicalize().expect("canonical repository root");
            assert!(
                is_allowed_campaign_root(&configured, &repository),
                "WHISPER_DESKTOP_TEST_ROOT must be inside canonical L3b, L3c, or L3d"
            );
            configured
        } else {
            std::env::temp_dir().join("whisper-desktop-tests")
        };
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        base.join(format!("{name}-{}-{suffix}", std::process::id()))
    }

    fn is_allowed_campaign_root(configured: &Path, repository: &Path) -> bool {
        let l6_perso = repository
            .join("target/parakeet-tests/l6-perso")
            .canonicalize()
            .is_ok_and(|expected| configured == expected || configured.starts_with(expected));
        l6_perso
            || ["l3b", "l3c", "l3d"].into_iter().any(|lot| {
                repository
                    .join(format!("target/parakeet-tests/l3/{lot}"))
                    .canonicalize()
                    .is_ok_and(|expected| {
                        configured == expected || configured.starts_with(expected)
                    })
            })
    }

    #[test]
    #[cfg_attr(
        not(feature = "native-tests"),
        ignore = "requires WHISPER_DESKTOP_TEST_ROOT pointing to the canonical L3b/L3c/L3d campaign root"
    )]
    fn fixture_root_uses_canonical_l3b_campaign_root_when_configured() {
        let configured = std::env::var_os("WHISPER_DESKTOP_TEST_ROOT").expect(
            "WHISPER_DESKTOP_TEST_ROOT must point to the canonical L3b/L3c/L3d campaign root",
        );
        let configured = PathBuf::from(configured).canonicalize().unwrap();
        let fixture = fixture_root("redirect-check");
        assert!(
            fixture.starts_with(&configured),
            "desktop fixture escaped L3b: {fixture:?}"
        );
    }

    #[test]
    #[cfg_attr(
        not(feature = "native-tests"),
        ignore = "requires WHISPER_DESKTOP_TEST_ROOT pointing to the canonical L3c/L3d campaign root"
    )]
    fn fixture_root_accepts_only_the_canonical_l3c_campaign_root() {
        let configured = std::env::var_os("WHISPER_DESKTOP_TEST_ROOT")
            .expect("WHISPER_DESKTOP_TEST_ROOT must point to the canonical L3c/L3d campaign root");
        let configured = PathBuf::from(configured).canonicalize().unwrap();
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo = manifest_dir.ancestors().nth(2).unwrap();
        let l3c = repo
            .join("target/parakeet-tests/l3/l3c")
            .canonicalize()
            .unwrap();
        let l3d = repo
            .join("target/parakeet-tests/l3/l3d")
            .canonicalize()
            .unwrap();
        assert!(is_allowed_campaign_root(&l3c, repo));
        assert!(is_allowed_campaign_root(&l3d, repo));
        assert!(!is_allowed_campaign_root(
            &repo.join("target/parakeet-tests/l3/l3d-neighbor"),
            repo
        ));
        let fixture = fixture_root("l3c-redirect-check");
        assert!(fixture.starts_with(&configured));
    }

    #[test]
    fn artifact_metadata_detects_replacement_with_same_size_and_modified_time() {
        use std::fs::{self, File, FileTimes};
        use std::io::Write;

        let root = fixture_root("artifact-identity");
        fs::create_dir_all(&root).unwrap();
        let original = root.join("worker.dll");
        fs::write(&original, b"alpha").unwrap();
        let before = file_metadata(&original).unwrap();
        let metadata = fs::metadata(&original).unwrap();
        let replacement = root.join("replacement.dll");
        let mut file = File::create(&replacement).unwrap();
        file.write_all(b"bravo").unwrap();
        file.set_times(FileTimes::new().set_modified(metadata.modified().unwrap()))
            .unwrap();
        drop(file);
        fs::rename(&original, root.join("parked.dll")).unwrap();
        fs::rename(&replacement, &original).unwrap();

        let after = file_metadata(&original).unwrap();
        let after_metadata = fs::metadata(&original).unwrap();
        assert_eq!(after_metadata.len(), metadata.len());
        assert_eq!(
            after_metadata.modified().unwrap(),
            metadata.modified().unwrap()
        );
        assert_ne!(
            before, after,
            "the file identifier must distinguish replacement"
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn turbo_sha() -> [u8; 32] {
        let value =
            model_registry::model(whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo)
                .artifact
                .sha256;
        let mut result = [0_u8; 32];
        for (index, byte) in result.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).unwrap();
        }
        result
    }

    fn model_sha(id: ModelId) -> [u8; 32] {
        let value = model_registry::model(id).artifact.sha256;
        let mut result = [0_u8; 32];
        for (index, byte) in result.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).unwrap();
        }
        result
    }

    fn request(model_path: String, model_sha256: [u8; 32], destination: String) -> ImportRequest {
        ImportRequest {
            strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
            job_id: JobId(901),
            generation: Generation::first(),
            source_path: "unused.wav".into(),
            source_sha256: None,
            source_samples: None,
            model_path,
            model_sha256,
            destination,
            config: JobConfig {
                language: LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        }
    }

    fn admission_snapshot(
        model_root: &std::path::Path,
        turbo_availability: ModelAvailability,
    ) -> CatalogSnapshot {
        CatalogSnapshot {
            generation: 1,
            entries: model_registry::MODELS
                .iter()
                .map(|record| {
                    let availability = if record.artifact.id == ModelId::WhisperLargeV3Turbo {
                        turbo_availability
                    } else {
                        ModelAvailability::Missing
                    };
                    whisper_adapters::model_catalog::CatalogEntry {
                        id: record.artifact.id,
                        display_name: record.display_name.to_owned(),
                        path: model_root.join(record.artifact.file_name),
                        availability,
                        expected_size_bytes: record.artifact.size_bytes,
                        observed_size_bytes: (availability == ModelAvailability::Ready)
                            .then_some(record.artifact.size_bytes),
                        expected_sha256: record.artifact.sha256.to_owned(),
                        observed_sha256: (availability == ModelAvailability::Ready)
                            .then(|| record.artifact.sha256.to_owned()),
                        diagnostic: (availability != ModelAvailability::Ready)
                            .then(|| "Fichier absent ou invalide.".into()),
                    }
                })
                .collect(),
        }
    }

    fn admission_receiver(snapshot: CatalogSnapshot) -> Receiver<CatalogSnapshot> {
        let (sender, receiver) = mpsc::sync_channel(1);
        sender.send(snapshot).unwrap();
        receiver
    }

    #[test]
    fn parakeet_selection_and_admission_require_the_exact_test_key() {
        let model_root = fixture_root("parakeet-key-gate");
        let mut catalog = admission_snapshot(&model_root, ModelAvailability::Ready);
        let record = model_registry::model(ModelId::ParakeetTdt06BV3);
        let parakeet = catalog
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
            .unwrap();
        parakeet.availability = ModelAvailability::Ready;
        parakeet.observed_sha256 = Some(record.artifact.sha256.to_owned());
        parakeet.observed_size_bytes = Some(record.artifact.size_bytes);
        parakeet.diagnostic = None;

        let parakeet_request = || {
            request(
                model_root
                    .join(record.artifact.file_name)
                    .to_string_lossy()
                    .into_owned(),
                model_sha(ModelId::ParakeetTdt06BV3),
                "archive".into(),
            )
        };
        let paths = |snapshot: &CatalogSnapshot| {
            snapshot
                .entries
                .iter()
                .map(|entry| (entry.id, entry.path.to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
        };

        let mut unavailable = catalog.clone();
        apply_parakeet_key_availability(&mut unavailable, false);
        let unavailable_projection = whisper_core::model_selection_app::ModelSelectionApp::new(
            unavailable.engine_snapshot(Vec::new()),
        )
        .projection(1)
        .unwrap();
        assert!(
            !unavailable_projection
                .models
                .iter()
                .find(|model| model.id == ModelId::ParakeetTdt06BV3)
                .unwrap()
                .selectable
        );
        let unavailable_guard = ModelCommandGuard::new_with_model_paths(
            unavailable.engine_snapshot(Vec::new()),
            1,
            paths(&unavailable),
        );
        assert!(
            unavailable_guard
                .admit_import(
                    &parakeet_request(),
                    whisper_core::model_selection_app::InferencePath::Import,
                )
                .is_err()
        );

        let mut qualified = catalog;
        apply_parakeet_key_availability(&mut qualified, true);
        let qualified_projection = whisper_core::model_selection_app::ModelSelectionApp::new(
            qualified.engine_snapshot(Vec::new()),
        )
        .projection(1)
        .unwrap();
        assert!(
            qualified_projection
                .models
                .iter()
                .find(|model| model.id == ModelId::ParakeetTdt06BV3)
                .unwrap()
                .selectable
        );
        let qualified_guard = ModelCommandGuard::new_with_model_paths(
            qualified.engine_snapshot(Vec::new()),
            1,
            paths(&qualified),
        );
        assert!(
            qualified_guard
                .admit_import(
                    &parakeet_request(),
                    whisper_core::model_selection_app::InferencePath::Import,
                )
                .is_ok()
        );
        assert!(
            qualified
                .entries
                .iter()
                .find(|entry| entry.id == ModelId::WhisperLargeV3Turbo)
                .unwrap()
                .availability
                == ModelAvailability::Ready
        );
    }

    #[test]
    fn valid_cpu_route_remains_ready_when_gpu_route_is_missing_or_mismatched() {
        let model_root = fixture_root("parakeet-gpu-route-availability");
        let mut snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let entry = snapshot
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
            .unwrap();
        let record = model_registry::model(ModelId::ParakeetTdt06BV3);
        entry.availability = ModelAvailability::Ready;
        entry.observed_sha256 = Some(record.artifact.sha256.to_owned());
        entry.observed_size_bytes = Some(record.artifact.size_bytes);

        apply_parakeet_key_availability(&mut snapshot, true);
        apply_parakeet_gpu_availability(&mut snapshot, false);
        let entry = snapshot
            .entries
            .iter()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
            .unwrap();
        assert_eq!(entry.availability, ModelAvailability::Ready);
        assert!(
            entry
                .diagnostic
                .as_deref()
                .is_some_and(|message| message.starts_with("GPU indisponible :"))
        );

        apply_parakeet_gpu_availability(&mut snapshot, true);
        let entry = snapshot
            .entries
            .iter()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
            .unwrap();
        assert_eq!(entry.availability, ModelAvailability::Ready);
        assert_eq!(entry.diagnostic, None);
    }

    #[test]
    #[cfg_attr(
        not(feature = "native-tests"),
        ignore = "requires PARAKEET_L2_RUNTIME_ROOT and the installed Parakeet worker/DLLs"
    )]
    fn parakeet_worker_key_changes_regray_and_readmit_without_restarting() {
        use std::io::Write;
        use whisper_adapters::parakeet_import::ParakeetWorkerPaths;

        let runtime_root = PathBuf::from(
            std::env::var_os("PARAKEET_L2_RUNTIME_ROOT").expect("L2a-2 runtime root is required"),
        );
        let original_paths = configured_parakeet_worker().expect("qualified worker paths");
        let mutated_worker = runtime_root.join(format!(
            "worker/a8-runtime-change-{}.exe",
            std::process::id()
        ));
        std::fs::copy(&original_paths.executable, &mutated_worker).unwrap();
        let paths = ParakeetWorkerPaths {
            executable: mutated_worker.clone(),
            ..original_paths.clone()
        };
        let record = model_registry::model(ModelId::ParakeetTdt06BV3);
        let key =
            model_registry::configuration_key(record, whisper_core::model_catalog::Backend::Cpu);
        paths
            .verify_qualification(
                record.artifact.sha256,
                &key.runtime_build,
                &key.worker_build,
            )
            .expect("copied worker initially has the exact Test key");

        let model_root = paths.model.parent().unwrap().to_path_buf();
        let historical = "C:/known/turbo.bin".to_owned();
        let mut snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let parakeet = snapshot
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
            .unwrap();
        parakeet.availability = ModelAvailability::Ready;
        parakeet.observed_sha256 = Some(record.artifact.sha256.to_owned());
        parakeet.observed_size_bytes = Some(record.artifact.size_bytes);
        parakeet.diagnostic = None;

        let (sender, receiver) = mpsc::channel();
        let effects = RecordingIo::default().effects.clone();
        let mut app = guarded_application(
            RecordingIo {
                effects: effects.clone(),
                ..RecordingIo::default()
            },
            &model_root,
            historical,
            receiver,
        );
        let parakeet_request = || {
            request(
                model_root
                    .join(record.artifact.file_name)
                    .to_string_lossy()
                    .into_owned(),
                model_sha(ModelId::ParakeetTdt06BV3),
                "archive".into(),
            )
        };
        let is_selectable = |snapshot: &CatalogSnapshot| {
            whisper_core::model_selection_app::ModelSelectionApp::new(
                snapshot.engine_snapshot(Vec::new()),
            )
            .projection(snapshot.generation)
            .unwrap()
            .models
            .iter()
            .find(|model| model.id == ModelId::ParakeetTdt06BV3)
            .unwrap()
            .selectable
        };
        let start = || AppCommand::StartImport {
            request: parakeet_request(),
        };

        assert!(parakeet_worker_runtime_is_qualified(&paths));
        apply_parakeet_key_availability(&mut snapshot, true);
        sender.send(snapshot.clone()).unwrap();
        app.poll_admission_catalog();
        assert!(is_selectable(&snapshot));
        assert!(app.admission_result(&start()).unwrap().is_ok());

        std::fs::OpenOptions::new()
            .append(true)
            .open(&mutated_worker)
            .unwrap()
            .write_all(b"changed worker build")
            .unwrap();
        assert!(!parakeet_worker_runtime_is_qualified(&paths));
        snapshot.generation += 1;
        apply_parakeet_key_availability(&mut snapshot, false);
        sender.send(snapshot.clone()).unwrap();
        app.poll_admission_catalog();
        assert!(!is_selectable(&snapshot));
        assert!(app.admission_result(&start()).unwrap().is_err());
        let refused = app.dispatch(start()).unwrap();
        assert!(
            refused
                .message
                .as_deref()
                .is_some_and(|message| message.contains("Modèle indisponible"))
        );
        assert!(effects.lock().unwrap().is_empty());

        std::fs::copy(&original_paths.executable, &mutated_worker).unwrap();
        assert!(parakeet_worker_runtime_is_qualified(&paths));
        snapshot.generation += 1;
        apply_parakeet_key_availability(&mut snapshot, true);
        sender.send(snapshot.clone()).unwrap();
        app.poll_admission_catalog();
        assert!(is_selectable(&snapshot));
        assert!(app.admission_result(&start()).unwrap().is_ok());
        assert_eq!(
            snapshot
                .entries
                .iter()
                .find(|entry| entry.id == ModelId::WhisperLargeV3Turbo)
                .unwrap()
                .availability,
            ModelAvailability::Ready
        );
    }

    #[test]
    fn composed_guard_rejects_direct_unknown_model_before_any_effect() {
        let model_root = fixture_root("admission");
        std::fs::create_dir_all(&model_root).unwrap();
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver(snapshot),
        );
        let view = app
            .dispatch(AppCommand::StartImport {
                request: request("C:/unknown/model.bin".into(), turbo_sha(), "archive".into()),
            })
            .unwrap();
        assert!(
            effects.lock().unwrap().is_empty(),
            "an inadmissible direct command must have no effects"
        );
        assert!(
            view.message
                .as_deref()
                .is_some_and(|message| message.contains("Modèle indisponible"))
        );
    }

    #[test]
    fn observed_missing_model_is_refused_before_any_effect() {
        let model_root = fixture_root("missing-admission");
        std::fs::create_dir_all(&model_root).unwrap();
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let model_path = model_root
            .join(
                model_registry::model(ModelId::WhisperLargeV3Turbo)
                    .artifact
                    .file_name,
            )
            .to_string_lossy()
            .into_owned();
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Missing);
        let (admission_sender, admission_receiver) = mpsc::sync_channel(1);
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver,
        );
        let command = AppCommand::StartImport {
            request: request(model_path, turbo_sha(), "archive".into()),
        };
        let loading = app.dispatch(command.clone()).unwrap();
        assert!(
            loading
                .message
                .as_deref()
                .is_some_and(|message| { message.contains("en cours de vérification") })
        );
        admission_sender.send(snapshot).unwrap();
        let view = app.dispatch(command).unwrap();
        assert!(effects.lock().unwrap().is_empty());
        assert!(
            view.message
                .as_deref()
                .is_some_and(|message| message.contains("Modèle indisponible"))
        );
    }

    #[test]
    fn unified_live_start_applies_its_staged_candidate_before_the_start_effect() {
        let model_root = fixture_root("unified-live-staged-candidate");
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let mut snapshot = admission_snapshot(&model_root, ModelAvailability::Missing);
        let record = model_registry::model(ModelId::ParakeetTdt06BV3);
        if let Some(entry) = snapshot
            .entries
            .iter_mut()
            .find(|entry| entry.id == ModelId::ParakeetTdt06BV3)
        {
            entry.availability = ModelAvailability::Ready;
            entry.observed_sha256 = Some(record.artifact.sha256.to_owned());
            entry.observed_size_bytes = Some(record.artifact.size_bytes);
            entry.diagnostic = None;
        }
        apply_parakeet_key_availability(&mut snapshot, true);
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver(snapshot),
        );
        let job_id = JobId(903);
        let generation = Generation::first();
        let request = whisper_core::LiveRequest {
            job_id,
            generation,
            model_path: model_root
                .join(record.artifact.file_name)
                .to_string_lossy()
                .into_owned(),
            model_sha256: model_sha(ModelId::ParakeetTdt06BV3),
            destination: "archive".into(),
            group_offset_samples: 0,
            auto_stop_after_speech_samples: None,
            microphone: whisper_core::microphone::MicrophoneChoice::WindowsDefault,
            microphone_gain_db: 0,
            config: JobConfig {
                language: LanguageChoice::Automatic,
                compute: ComputeChoice::Cpu,
            },
        };
        app.set_gpu_candidate(job_id, generation, None).unwrap();
        app.dispatch(AppCommand::StartUnifiedLiveConfigured { request })
            .unwrap();

        assert!(matches!(
            effects.lock().unwrap().as_slice(),
            [
                ImportEffect::SetGpuCandidate { job_id: actual, generation: actual_generation, candidate: None },
                ImportEffect::StartUnifiedLive(request),
            ] if *actual == job_id
                && *actual_generation == generation
                && request.job_id == job_id
                && request.generation == generation
        ));
    }

    #[test]
    fn refused_ui_request_drops_staged_gpu_candidate_and_refresh_keeps_notice() {
        let model_root = fixture_root("refused-ui-request");
        std::fs::create_dir_all(&model_root).unwrap();
        let io = RecordingIo::default();
        let effects = io.effects.clone();
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Missing);
        let model_path = model_root
            .join(
                model_registry::model(ModelId::WhisperLargeV3Turbo)
                    .artifact
                    .file_name,
            )
            .to_string_lossy()
            .into_owned();
        let mut app = guarded_application(
            io,
            &model_root,
            "C:/known/turbo.bin".into(),
            admission_receiver(snapshot),
        );
        let request = request(model_path, turbo_sha(), "archive".into());
        app.set_gpu_candidate(request.job_id, request.generation, None)
            .unwrap();
        let refused = app.dispatch(AppCommand::EnqueueImport { request }).unwrap();
        assert!(
            refused
                .message
                .as_deref()
                .is_some_and(|message| message.contains("Modèle indisponible"))
        );
        assert!(
            effects.lock().unwrap().is_empty(),
            "refused UI command must not submit SetGpuCandidate or any other IO effect"
        );

        let refreshed = app.dispatch(AppCommand::Refresh).unwrap();
        assert!(
            refreshed
                .message
                .as_deref()
                .is_some_and(|message| message.contains("Modèle indisponible"))
        );
        assert!(
            effects.lock().unwrap().is_empty(),
            "refresh must not submit the staged GPU candidate"
        );
    }

    #[test]
    fn composed_catalog_rejects_turbo_changed_after_admission_before_worker_start() {
        let model_root = fixture_root("runtime-catalog");
        std::fs::create_dir_all(&model_root).unwrap();
        let record =
            model_registry::model(whisper_core::model_catalog::ModelId::WhisperLargeV3Turbo);
        let model_path = model_root.join(record.artifact.file_name);
        std::fs::File::create(&model_path)
            .unwrap()
            .set_len(record.artifact.size_bytes)
            .unwrap();
        let workers = WorkerPaths {
            cpu: model_root.join("missing-cpu-worker.exe"),
            gpu: model_root.join("missing-gpu-worker.exe"),
        };
        let historical = "C:/known/turbo.bin".to_owned();
        let io = AsyncImportIo::start_with_model_catalog(
            workers,
            model_root.clone(),
            historical.clone(),
        );
        let snapshot = admission_snapshot(&model_root, ModelAvailability::Ready);
        let mut app =
            guarded_application(io, &model_root, historical, admission_receiver(snapshot));

        // The admission snapshot marked the artifact ready; mutate it before runtime verification
        // to prove the adapter rechecks its digest before launching a worker.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&model_path)
            .unwrap()
            .set_len(1)
            .unwrap();
        let archive = model_root.join("archive");
        app.dispatch(AppCommand::StartImport {
            request: request(
                model_path.to_string_lossy().into_owned(),
                turbo_sha(),
                archive.to_string_lossy().into_owned(),
            ),
        })
        .unwrap();

        let mut refusal = None;
        for _ in 0..300 {
            let view = app.dispatch(AppCommand::Refresh).unwrap();
            if view
                .message
                .as_deref()
                .is_some_and(|message| message.contains("Taille ou SHA-256 différent du catalogue"))
            {
                refusal = view.message;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            refusal.is_some(),
            "changed catalog artifact must be rejected before worker delegation; view={:?}",
            app.view().message
        );
    }

    #[cfg(feature = "personal-install")]
    #[test]
    fn personal_profile_uses_only_the_stable_model_worker_and_settings_layout() {
        let root = PathBuf::from(r"C:\Users\tester\AppData\Local\Whisper");
        assert_eq!(
            distribution_edition::personal_model_root(&root),
            root.join("models")
        );
        let cpu = distribution_edition::personal_worker_paths(
            &root,
            whisper_core::model_catalog::Backend::Cpu,
        );
        assert_eq!(
            cpu.executable,
            root.join("worker/whisper-worker-parakeet-cpu.exe")
        );
        assert_eq!(cpu.native_dir, root.join("native/cpu"));
        assert_eq!(
            cpu.model,
            root.join("models/parakeet-tdt-0.6b-v3.q8_0.gguf")
        );
        let gpu = distribution_edition::personal_worker_paths(
            &root,
            whisper_core::model_catalog::Backend::Gpu,
        );
        assert_eq!(
            gpu.executable,
            root.join("worker/whisper-worker-parakeet-gpu.exe")
        );
        assert_eq!(gpu.native_dir, root.join("native/gpu"));
        assert_eq!(
            personal_settings_path(&root),
            root.join("settings/settings.json")
        );
    }
    include!("root/tests/queue_admission.rs");
}

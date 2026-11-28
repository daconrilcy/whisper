use super::*;

impl<A: Application> DesktopApp<A> {
    pub(super) fn engine_badge(&self, palette: ViewPalette) -> (String, egui::Color32, String) {
        if self.engine_is_active() {
            return (
                "Actif".into(),
                palette.signal,
                "Moteur de transcription actif".into(),
            );
        }
        if self.selected_model_artifact().is_some()
            && let Some(name) = self.selected_model_name()
        {
            return (
                "Prêt".into(),
                palette.signal,
                format!("Moteur disponible : {name}"),
            );
        }
        (
            "Indisponible".into(),
            palette.live_action,
            "Moteur indisponible".into(),
        )
    }

    pub(super) fn compute_badge(&self, palette: ViewPalette) -> (String, egui::Color32, String) {
        match self.compute_choice {
            ComputeChoice::Auto => self.auto_compute_badge(palette),
            ComputeChoice::Cpu => ("CPU".into(), palette.signal, "Calcul demandé : CPU".into()),
            ComputeChoice::Gpu => {
                let gpu = self.selected_gpu_name();
                let label =
                    gpu.map_or_else(|| "GPU indisponible".into(), |name| format!("GPU · {name}"));
                let color = if label == "GPU indisponible" {
                    palette.live_action
                } else {
                    palette.signal
                };
                (label.clone(), color, format!("Calcul demandé : {label}"))
            }
        }
    }

    fn auto_compute_badge(&self, palette: ViewPalette) -> (String, egui::Color32, String) {
        let effective = self.effective_backend();
        let material = effective.map_or_else(
            || "Auto".to_owned(),
            |backend| {
                if backend.starts_with("CUDA") {
                    self.effective_gpu_name(backend)
                        .map_or_else(|| "Auto · GPU".into(), |name| format!("Auto · {name}"))
                } else {
                    format!("Auto · {backend}")
                }
            },
        );
        (
            material.clone(),
            palette.signal,
            format!("Calcul automatique : {material}"),
        )
    }

    fn selected_gpu_name(&self) -> Option<String> {
        let model = self.selection.model?;
        if self.route_availability.as_ref().is_some_and(|routes| {
            !routes.has_worker(model, whisper_core::model_catalog::Backend::Gpu)
        }) {
            return None;
        }
        let gpu_configuration_selectable =
            self.projection.as_ref()?.models.iter().any(|candidate| {
                candidate.id == model
                    && candidate.configurations.iter().any(|configuration| {
                        configuration.key.backend == whisper_core::model_catalog::Backend::Gpu
                            && configuration.selectable
                    })
            });
        if !gpu_configuration_selectable {
            return None;
        }
        let inventory = self.gpu_inventory.as_ref()?;
        match inventory.resolve_selection(ComputeChoice::Gpu, self.paths.gpu_preference()) {
            whisper_core::gpu_selection::SelectionResolution::Candidate(
                whisper_core::gpu_selection::SessionCandidate::Gpu(candidate),
            ) => Some(candidate.name),
            _ => None,
        }
    }

    fn effective_gpu_name(&self, backend: &str) -> Option<String> {
        let ordinal = backend.strip_prefix("CUDA")?.parse::<u32>().ok()?;
        let (job_id, _) = self.view.active_job?;
        let generation = self.view.active_generation?;
        let capture = self.view.parakeet_captures.iter().rev().find(|capture| {
            (capture.identity.job_id == job_id && capture.identity.generation == generation)
                || capture.automatic_final_identity == Some((job_id, generation))
        })?;
        let effective = capture.effective_gpu_identity.as_ref()?;
        let (qualified, name) = self
            .gpu_launch_proofs
            .get(&(capture.identity.job_id, capture.identity.generation))?;
        (qualified == effective && effective.cuda_ordinal == ordinal).then(|| name.clone())
    }

    fn effective_backend(&self) -> Option<&str> {
        let (job_id, _) = self.view.active_job?;
        let generation = self.view.active_generation?;
        let active_identity = (job_id, generation);
        let capture = self.view.parakeet_captures.iter().rev().find(|capture| {
            (capture.identity.job_id == job_id && capture.identity.generation == generation)
                || capture.automatic_final_identity == Some(active_identity)
        })?;
        let final_view = capture.automatic_final.as_ref();
        let final_backend_is_current = capture.automatic_final_identity == Some(active_identity)
            || final_view.is_some_and(|final_view| {
                matches!(
                    final_view.status,
                    whisper_core::ports::AutomaticFinalTranscriptionStatus::Running
                        | whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified
                )
            });
        if final_backend_is_current {
            return capture
                .automatic_final
                .as_ref()
                .and_then(|result| result.effective_backend.as_deref())
                .or_else(|| {
                    self.view
                        .automatic_final_transcription
                        .as_ref()
                        .and_then(|result| result.effective_backend.as_deref())
                });
        }
        capture.effective_backend.as_deref()
    }

    fn engine_is_active(&self) -> bool {
        let live_job_active = self.view.active_job.is_some_and(|(_, state)| {
            matches!(
                state,
                whisper_core::JobState::Preparing
                    | whisper_core::JobState::Capturing
                    | whisper_core::JobState::Draining
                    | whisper_core::JobState::Finalizing
                    | whisper_core::JobState::Running
                    | whisper_core::JobState::Cancelling
            )
        });
        let active_identity = self.view.active_job.and_then(|(job_id, _)| {
            self.view
                .active_generation
                .map(|generation| (job_id, generation))
        });
        let final_job_active = active_identity.is_some_and(|identity| {
            self.view.parakeet_captures.iter().any(|capture| {
                let belongs_to_active_job = (capture.identity.job_id, capture.identity.generation)
                    == identity
                    || capture.automatic_final_identity == Some(identity);
                belongs_to_active_job
                    && capture.automatic_final.as_ref().is_some_and(|final_view| {
                        final_view.status
                            == whisper_core::ports::AutomaticFinalTranscriptionStatus::Running
                    })
            })
        });
        final_job_active
            || (live_job_active
                && (self.effective_backend().is_some() || self.selected_model_artifact().is_some()))
    }
}

pub(super) fn status_badge(ui: &mut egui::Ui, label: &str, fill: egui::Color32, accessible: &str) {
    let badge = egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .color(egui::Color32::WHITE)
                    .strong(),
            )
        });
    badge
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, accessible));
}

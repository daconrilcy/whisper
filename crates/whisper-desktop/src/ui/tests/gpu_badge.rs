#[test]
fn auto_badge_resolves_cuda_ordinal_only_through_current_gpu_identity() {
    let job_id = JobId(820);
    let generation = Generation::first();
    let mut launch_inventory = GpuInventoryApp::new(Box::new(GpuBadgeInventory::original()));
    launch_inventory.poll();
    let (proof, name) =
        super::controller::gpu_launch_proof(&launch_inventory, ComputeChoice::Auto, None)
            .expect("qualified inventory selects one launch GPU");
    let mut capture = test_parakeet_capture(job_id, generation, Some("CUDA0"));
    capture.effective_gpu_identity = Some(proof.clone());
    let mut view = AppView::default();
    view.active_job = Some((job_id, JobState::Running));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view)).with_gpu_inventory(
        GpuInventoryApp::new(Box::new(GpuBadgeInventory::replaced_ordinal_zero())),
    );
    app.compute_choice = ComputeChoice::Auto;
    app.gpu_launch_proofs
        .insert((job_id, generation), (proof, name));
    app.gpu_inventory.as_mut().unwrap().poll();

    let context = eframe::egui::Context::default();
    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());
    assert!(
        header
            .iter()
            .any(|(text, _)| text.contains("NVIDIA GeForce GTX 1080 Ti"))
    );
    assert!(header.iter().any(|(text, _)| text.starts_with("Auto ·")));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));

    let other = DesktopApp::new(QueueAdmissionApplication::new({
        let mut view = AppView::default();
        view.active_job = Some((job_id, JobState::Running));
        view.active_generation = Some(generation);
        view.parakeet_captures
            .push(test_parakeet_capture(job_id, generation, Some("CUDA1")));
        view
    }))
    .with_gpu_inventory(GpuInventoryApp::new(
        Box::new(GpuBadgeInventory::original()),
    ));
    let mut other = other;
    other.compute_choice = ComputeChoice::Auto;
    assert_eq!(other.engine_badge_for_diagnostics().0, "Actif");
    let (compute, _) = other.compute_badge_for_diagnostics();
    assert_eq!(compute, "Auto · GPU");
}

#[test]
fn completed_capture_keeps_the_qualified_gpu_name_without_claiming_active() {
    let job_id = JobId(826);
    let generation = Generation::first();
    let mut inventory = GpuInventoryApp::new(Box::new(GpuBadgeInventory::original()));
    inventory.poll();
    let (proof, name) =
        super::controller::gpu_launch_proof(&inventory, ComputeChoice::Auto, None).unwrap();
    let mut capture = test_parakeet_capture(job_id, generation, Some("CUDA0"));
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture.effective_gpu_identity = Some(proof.clone());
    capture.automatic_final_identity = Some((job_id, generation));
    capture.automatic_final = Some(test_automatic_final("CUDA0"));
    let mut view = AppView::default();
    view.active_job = Some((job_id, JobState::Complete));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    app.gpu_launch_proofs
        .insert((job_id, generation), (proof, name));
    let context = eframe::egui::Context::default();

    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());

    assert!(
        header
            .iter()
            .any(|(text, _)| text.starts_with("Auto · NVIDIA GeForce GTX 1080 Ti"))
    );
    assert!(!header.iter().any(|(text, _)| text == "Actif"));
    assert!(!header.iter().any(|(text, _)| text.contains("CUDA0")));
}

#[test]
fn running_final_keeps_engine_active_after_capture_finishes() {
    let job_id = JobId(827);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(job_id, generation, Some("CUDA0"));
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture.automatic_final = Some(test_automatic_final("CUDA0"));
    capture.automatic_final.as_mut().unwrap().status =
        whisper_core::ports::AutomaticFinalTranscriptionStatus::Running;
    let mut view = AppView::default();
    view.active_job = Some((job_id, JobState::Complete));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;
    let context = eframe::egui::Context::default();

    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let header = rendered_header_texts(&output, app.test_ui.main_header_rect.unwrap());

    assert!(header.iter().any(|(text, _)| text == "Actif"));
}

#[test]
fn stale_final_for_previous_capture_does_not_mark_new_job_active() {
    let generation = Generation::first();
    let previous_id = JobId(828);
    let next_id = JobId(829);
    let mut previous = test_parakeet_capture(previous_id, generation, Some("CUDA0"));
    previous.automatic_final = Some(test_automatic_final("CUDA0"));
    previous.automatic_final_identity = Some((previous_id, generation));
    previous.automatic_final.as_mut().unwrap().status =
        whisper_core::ports::AutomaticFinalTranscriptionStatus::ProducedUnverified;

    let mut view = AppView::default();
    view.active_job = Some((next_id, JobState::Complete));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(previous);
    view.automatic_final_transcription = Some(test_automatic_final("CUDA0"));
    view.automatic_final_transcription.as_mut().unwrap().status =
        whisper_core::ports::AutomaticFinalTranscriptionStatus::Running;
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    app.compute_choice = ComputeChoice::Auto;

    assert_ne!(app.engine_badge_for_diagnostics().0, "Actif");
}

#[test]
fn ambiguous_launch_ordinal_has_no_display_name() {
    let mut inventory = GpuInventoryApp::new(Box::new(GpuBadgeInventory::ambiguous_ordinal_zero()));
    inventory.poll();
    assert!(super::controller::gpu_launch_proof(&inventory, ComputeChoice::Auto, None).is_none());
}

#[test]
fn active_capture_text_stays_visible_while_details_remain_collapsed() {
    let job_id = JobId(822);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(job_id, generation, Some("CUDA0"));
    capture
        .confirmed_segments
        .push(whisper_core::ports::WorkerSegment {
            job_id,
            generation,
            instance_id: 1,
            segment_id: whisper_core::SegmentId(1),
            range: whisper_core::SourceRange::new(0, 800, 16_000).unwrap(),
            text: "texte micro confirmé".into(),
        });
    capture.provisional_text = Some("prochain fragment provisoire".into());
    capture.provisional_range = Some(whisper_core::SourceRange::new(800, 1_600, 16_000).unwrap());
    let mut view = AppView::default();
    view.active_job = Some((job_id, JobState::Capturing));
    view.active_generation = Some(generation);
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    let context = eframe::egui::Context::default();

    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let texts = rendered_texts(&output);

    assert!(texts.iter().any(|(text, _)| text == "texte micro confirmé"));
    assert!(
        texts
            .iter()
            .any(|(text, _)| text == "prochain fragment provisoire")
    );
    assert!(
        texts
            .iter()
            .any(|(text, _)| text == "En cours — non confirmé")
    );
    assert!(
        !texts
            .iter()
            .any(|(text, _)| text.contains("Calcul demandé"))
    );
}

#[test]
fn published_microphone_capture_details_are_collapsed_below_the_main_history() {
    let job_id = JobId(821);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(job_id, generation, Some("CUDA0"));
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture.automatic_final = Some(test_automatic_final("CUDA0"));
    let mut view = AppView::default();
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    let context = eframe::egui::Context::default();

    let output = render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());
    let texts = rendered_texts(&output);

    assert!(
        texts
            .iter()
            .any(|(text, _)| text.contains("transcription publiée, à relire"))
    );
    assert!(!texts.iter().any(|(text, _)| text.contains("TXT confirmé")));
    assert!(
        !texts
            .iter()
            .any(|(text, _)| text.contains("Brouillon final disponible"))
    );
}

#[test]
fn finalized_capture_details_toggle_open_and_closed_after_one_time_collapse() {
    let job_id = JobId(823);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(job_id, generation, None);
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture
        .unresolved
        .push(whisper_core::SourceRange::new(0, 800, 16_000).unwrap());
    let mut view = AppView::default();
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    let context = eframe::egui::Context::default();
    let size = egui::vec2(1536.0, 864.0);

    let output = render_cycle2_frame(&context, &mut app, size, Vec::new());
    let texts = rendered_texts(&output);
    assert!(
        !texts
            .iter()
            .any(|(text, _)| text.contains("portions restent à confirmer"))
    );
    let header = text_position(&texts, "Captures Parakeet");
    click_cycle2_point(&context, &mut app, size, header);
    let mut opened = render_cycle2_frame(&context, &mut app, size, Vec::new());
    for _ in 0..5 {
        opened = render_cycle2_frame(&context, &mut app, size, Vec::new());
    }
    assert!(
        rendered_texts(&opened)
            .iter()
            .any(|(text, _)| text.contains("portions restent à confirmer"))
    );

    click_cycle2_point(&context, &mut app, size, header);
    let mut closed = render_cycle2_frame(&context, &mut app, size, Vec::new());
    for _ in 0..5 {
        closed = render_cycle2_frame(&context, &mut app, size, Vec::new());
    }
    assert!(
        !rendered_texts(&closed)
            .iter()
            .any(|(text, _)| text.contains("portions restent à confirmer"))
    );
}

#[test]
fn non_selected_history_retry_requests_repaint_after_the_capture_job_ends() {
    use std::sync::{Arc, Mutex};

    let job_id = JobId(824);
    let generation = Generation::first();
    let mut capture = test_parakeet_capture(job_id, generation, None);
    capture.capture_state = whisper_core::ports::ParakeetCaptureViewState::Finalized;
    capture.automatic_final = Some(test_automatic_final("CPU"));
    capture.automatic_final.as_mut().unwrap().status =
        whisper_core::ports::AutomaticFinalTranscriptionStatus::Running;
    let mut view = AppView::default();
    view.active_job = Some((job_id, JobState::Complete));
    view.active_generation = Some(generation);
    view.history_refresh_work_pending = true;
    view.parakeet_captures.push(capture);
    let mut app = DesktopApp::new(QueueAdmissionApplication::new(view));
    let context = eframe::egui::Context::default();
    let requested = Arc::new(Mutex::new(None));
    let callback_result = Arc::clone(&requested);
    context.set_request_repaint_callback(move |info| {
        *callback_result.lock().unwrap() = Some(info.delay);
    });

    render_cycle2_frame(&context, &mut app, egui::vec2(1536.0, 864.0), Vec::new());

    assert!(
        requested
            .lock()
            .unwrap()
            .is_some_and(|delay| { delay <= std::time::Duration::from_millis(33) })
    );
}

struct GpuBadgeInventory {
    runtime: Vec<whisper_core::gpu_inventory::GpuRuntimeIdentity>,
}

impl GpuBadgeInventory {
    fn original() -> Self {
        Self {
            runtime: vec![runtime_identity(r"PCI\VEN_10DE&DEV_1B06\NVIDIA", 0)],
        }
    }

    fn replaced_ordinal_zero() -> Self {
        Self {
            runtime: vec![runtime_identity(r"PCI\VEN_1002\OTHER", 0)],
        }
    }

    fn ambiguous_ordinal_zero() -> Self {
        Self {
            runtime: vec![
                runtime_identity(r"PCI\VEN_10DE&DEV_1B06\NVIDIA", 0),
                runtime_identity(r"PCI\VEN_1002\OTHER", 0),
            ],
        }
    }
}

fn runtime_identity(
    pnp_instance_id: &str,
    cuda_ordinal: u32,
) -> whisper_core::gpu_inventory::GpuRuntimeIdentity {
    whisper_core::gpu_inventory::GpuRuntimeIdentity {
        generation: 1,
        pnp_instance_id: pnp_instance_id.into(),
        dxgi_rank: 0,
        luid: 103900,
        pci_id: "0000:01:00.0".into(),
        cuda_ordinal,
        ggml_ordinal: 0,
    }
}

impl whisper_core::gpu_inventory_app::GpuInventoryPort for GpuBadgeInventory {
    fn start(&mut self, _generation: u64) -> Result<(), String> {
        Ok(())
    }

    fn poll(
        &mut self,
    ) -> Option<(
        u64,
        Result<whisper_core::gpu_inventory_app::GpuCollection, String>,
    )> {
        None
    }

    fn uses_qualified_catalogue(&self) -> bool {
        true
    }

    fn poll_qualified(
        &mut self,
    ) -> Option<(
        u64,
        Result<whisper_core::gpu_inventory_app::GpuQualifiedCollection, String>,
    )> {
        let nvidia = qualified_gpu(
            r"PCI\VEN_10DE&DEV_1B06\NVIDIA",
            "NVIDIA GeForce GTX 1080 Ti",
            0,
            whisper_core::gpu_inventory::GpuIdentityMatch::Unique,
            whisper_core::gpu_inventory::GpuSupport::ConfirmedSupported,
            whisper_core::gpu_inventory::GpuAvailability::Available,
        );
        let intel = qualified_gpu(
            r"PCI\VEN_8086\INTEL",
            "Intel(R) UHD Graphics 770",
            1,
            whisper_core::gpu_inventory::GpuIdentityMatch::Missing,
            whisper_core::gpu_inventory::GpuSupport::ConfirmedUnsupported,
            whisper_core::gpu_inventory::GpuAvailability::NotVerified,
        );
        let parsec = qualified_gpu(
            r"ROOT\DISPLAY\0000",
            "Parsec Virtual Display Adapter",
            2,
            whisper_core::gpu_inventory::GpuIdentityMatch::Missing,
            whisper_core::gpu_inventory::GpuSupport::Undetermined,
            whisper_core::gpu_inventory::GpuAvailability::NotVerified,
        );
        Some((
            1,
            Ok(whisper_core::gpu_inventory_app::GpuQualifiedCollection {
                observations: vec![nvidia, intel, parsec],
                error: None,
            }),
        ))
    }

    fn poll_runtime_identities(
        &mut self,
    ) -> Option<(
        u64,
        Result<Vec<whisper_core::gpu_inventory::GpuRuntimeIdentity>, String>,
    )> {
        Some((1, Ok(self.runtime.clone())))
    }
}

fn qualified_gpu(
    identity: &str,
    name: &str,
    rank: u32,
    identity_match: whisper_core::gpu_inventory::GpuIdentityMatch,
    support: whisper_core::gpu_inventory::GpuSupport,
    availability: whisper_core::gpu_inventory::GpuAvailability,
) -> whisper_core::gpu_inventory::GpuQualifiedObservation {
    whisper_core::gpu_inventory::GpuQualifiedObservation {
        observation: whisper_core::gpu_inventory::GpuObservation {
            identity: identity.into(),
            name: Some(name.into()),
            state: Some(whisper_core::gpu_inventory::GpuState::Ready),
            presence: whisper_core::gpu_inventory::GpuPresence::Current,
        },
        windows_rank: Some(whisper_core::gpu_inventory::GpuWindowsRank {
            ordinal: rank,
            source: whisper_core::gpu_inventory::GpuRankSource::DxgiEnumeration,
        }),
        identity_match,
        support,
        availability,
        causes: Vec::new(),
    }
}

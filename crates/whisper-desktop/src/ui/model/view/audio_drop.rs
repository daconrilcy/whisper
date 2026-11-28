use super::*;

#[cfg(windows)]
pub(super) fn render_frame<A: whisper_core::Application>(
    app: &mut super::DesktopApp<A>,
    ui: &mut egui::Ui,
    frame: &mut eframe::Frame,
) {
    app.audio_drop_bounds = None;
    app.receive_audio_drop();
    let context = ui.ctx().clone();
    if context.input(|input| input.viewport().close_requested()) {
        app.audio_drop_target.detach();
    } else {
        let _ = app.audio_drop_target.attach_window(frame);
    }
    let content = context.content_rect();
    let content_mapping = whisper_adapters::windows_audio_drop::AudioDropContent {
        origin_x: content.left(),
        origin_y: content.top(),
        width: content.width(),
        height: content.height(),
    };
    app.audio_drop_target
        .set_visible_geometry(None, content_mapping);
    app.show_ui(ui);
    let modal_open = app.view.duplicate_import_prompt.is_some()
        || app
            .view
            .source_snapshot_recovery
            .as_ref()
            .is_some_and(|candidates| !candidates.is_empty());
    let bounds = if app.view.close_requested || modal_open || context.any_popup_open() {
        None
    } else {
        app.audio_drop_bounds
    };
    app.audio_drop_target
        .set_visible_geometry(bounds, content_mapping);
    app.audio_drop_target
        .set_repaint_callback(move || context.request_repaint());
}

#[cfg(windows)]
pub(super) fn visible_bounds(
    card: egui::Rect,
    clip: egui::Rect,
    viewport: egui::Rect,
) -> Option<whisper_adapters::windows_audio_drop::AudioDropBounds> {
    let rect = card.intersect(clip).intersect(viewport);
    (rect.is_finite() && rect.width() > 0.0 && rect.height() > 0.0).then_some(
        whisper_adapters::windows_audio_drop::AudioDropBounds {
            left: rect.left(),
            top: rect.top(),
            right: rect.right(),
            bottom: rect.bottom(),
        },
    )
}

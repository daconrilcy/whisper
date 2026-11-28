use super::*;
mod actions;
mod active_job;
mod audio_drop;
mod capture;
mod dialogs;
mod engine_badges;
mod history;
mod microphone;
mod notices;
mod queue;
mod settings;
mod unified;
use self::engine_badges::status_badge;

#[derive(Clone, Copy)]
struct ViewPalette {
    canvas: egui::Color32,
    card: egui::Color32,
    border: egui::Color32,
    muted: egui::Color32,
    primary: egui::Color32,
    signal: egui::Color32,
    track: egui::Color32,
    history_row: egui::Color32,
    live_action: egui::Color32,
    warning: egui::Color32,
    error: egui::Color32,
    success: egui::Color32,
}

impl ViewPalette {
    fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                canvas: egui::Color32::from_rgb(5, 10, 20),
                card: egui::Color32::from_rgb(20, 40, 68),
                border: egui::Color32::from_rgb(52, 76, 108),
                muted: egui::Color32::from_rgb(172, 190, 215),
                primary: egui::Color32::from_rgb(82, 104, 255),
                signal: egui::Color32::from_rgb(35, 215, 194),
                track: egui::Color32::from_rgb(58, 77, 105),
                history_row: egui::Color32::from_rgb(16, 26, 44),
                live_action: egui::Color32::from_rgb(194, 66, 66),
                warning: egui::Color32::from_rgb(255, 209, 102),
                error: egui::Color32::from_rgb(255, 138, 128),
                success: egui::Color32::from_rgb(94, 234, 212),
            }
        } else {
            Self {
                canvas: egui::Color32::from_rgb(239, 244, 251),
                card: egui::Color32::WHITE,
                border: egui::Color32::from_rgb(169, 188, 214),
                muted: egui::Color32::from_rgb(59, 76, 102),
                primary: egui::Color32::from_rgb(75, 49, 162),
                signal: egui::Color32::from_rgb(0, 130, 119),
                track: egui::Color32::from_rgb(193, 205, 223),
                history_row: egui::Color32::from_rgb(246, 248, 252),
                live_action: egui::Color32::from_rgb(179, 38, 30),
                warning: egui::Color32::from_rgb(138, 75, 0),
                error: egui::Color32::from_rgb(180, 35, 24),
                success: egui::Color32::from_rgb(0, 107, 88),
            }
        }
    }
}

fn card_frame(style: &egui::Style, palette: ViewPalette) -> egui::Frame {
    egui::Frame::group(style)
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(egui::CornerRadius::same(14))
        .inner_margin(egui::Margin::same(12))
}

fn paint_dashed_border(ui: &egui::Ui, rect: egui::Rect, color: egui::Color32) {
    let radius = 12.0;
    let painter = ui.painter();
    let rect = rect.shrink(1.0);
    let top_left = egui::pos2(rect.left() + radius, rect.top());
    let top_right = egui::pos2(rect.right() - radius, rect.top());
    let right_top = egui::pos2(rect.right(), rect.top() + radius);
    let right_bottom = egui::pos2(rect.right(), rect.bottom() - radius);
    let bottom_right = egui::pos2(rect.right() - radius, rect.bottom());
    let bottom_left = egui::pos2(rect.left() + radius, rect.bottom());
    let left_bottom = egui::pos2(rect.left(), rect.bottom() - radius);
    let left_top = egui::pos2(rect.left(), rect.top() + radius);
    let dash = 7.0;
    let gap = 5.0;
    for (start, end) in [
        (top_left, top_right),
        (right_top, right_bottom),
        (bottom_right, bottom_left),
        (left_bottom, left_top),
    ] {
        paint_dashed_line(painter, start, end, dash, gap, color);
    }
    let corners = [
        (
            egui::pos2(rect.right() - radius, rect.top() + radius),
            -0.5,
            0.0,
        ),
        (
            egui::pos2(rect.right() - radius, rect.bottom() - radius),
            0.0,
            0.5,
        ),
        (
            egui::pos2(rect.left() + radius, rect.bottom() - radius),
            0.5,
            1.0,
        ),
        (
            egui::pos2(rect.left() + radius, rect.top() + radius),
            1.0,
            1.5,
        ),
    ];
    for (center, start, end) in corners {
        for step in 0..=6 {
            let fraction = step as f32 / 6.0;
            let angle = (start + (end - start) * fraction) * std::f32::consts::PI;
            painter.circle_filled(
                center + egui::vec2(angle.cos(), angle.sin()) * radius,
                1.0,
                color,
            );
        }
    }
}

fn paint_dashed_line(
    painter: &egui::Painter,
    start: egui::Pos2,
    end: egui::Pos2,
    dash: f32,
    gap: f32,
    color: egui::Color32,
) {
    let delta = end - start;
    let length = delta.length();
    let direction = delta / length.max(1.0);
    let mut offset = 0.0;
    while offset < length {
        let finish = (offset + dash).min(length);
        painter.line_segment(
            [start + direction * offset, start + direction * finish],
            egui::Stroke::new(1.0, color),
        );
        offset += dash + gap;
    }
}

fn brand_mark(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let heights = [8.0, 14.0, 22.0, 15.0, 9.0];
    let bar_width = 3.0;
    let gap = 2.0;
    let total_width = heights.len() as f32 * bar_width + (heights.len() - 1) as f32 * gap;
    let left = rect.center().x - total_width * 0.5;
    for (index, height) in heights.into_iter().enumerate() {
        let bar = egui::Rect::from_center_size(
            egui::pos2(
                left + index as f32 * (bar_width + gap) + bar_width * 0.5,
                rect.center().y,
            ),
            egui::vec2(bar_width, height),
        );
        painter.rect_filled(bar, bar_width, color);
    }
}

impl<A: Application> eframe::App for DesktopApp<A> {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        self.audio_drop_target.detach();
        if self.view.microphone_test_active {
            self.stop_microphone_test();
        }
        self.paths.commit_audio_initial_directory();
        self.paths.commit_manual(PathField::Audio);
        self.paths.commit_manual(PathField::Destination);
        if let Some(inventory) = &mut self.gpu_inventory {
            inventory.close();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(windows)]
        audio_drop::render_frame(self, ui, frame);
        #[cfg(not(windows))]
        self.show_ui(ui);
    }
}

impl<A: Application> DesktopApp<A> {
    pub(in crate::ui::model) fn show_ui(&mut self, ui: &mut egui::Ui) {
        self.poll_history_open();
        let (busy, can_enqueue, state, destination, destination_scan_pending) =
            self.prepare_frame(ui);
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        ui.painter()
            .rect_filled(ui.max_rect(), egui::CornerRadius::ZERO, palette.canvas);
        ui.visuals_mut().panel_fill = palette.canvas;
        ui.visuals_mut().weak_text_color = Some(palette.muted);
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.open.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(2.0, palette.signal);
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 8.0);
        let frame_style = ui.style().clone();
        let content_width = (ui.available_width() - 36.0).max(0.0);
        let side_margin = 18.0;
        let content_height = ui.available_height();
        ui.horizontal(|ui| {
            ui.add_space(side_margin);
            ui.vertical(|ui| {
                ui.set_width(content_width);
                ui.set_min_height(content_height);
                ui.add_space(8.0);
                self.render_header(ui, &frame_style, palette, state);
                self.render_page_content(
                    ui,
                    &frame_style,
                    busy,
                    can_enqueue,
                    destination,
                    destination_scan_pending,
                );
            });
            ui.add_space(side_margin);
        });
    }

    fn render_header(
        &mut self,
        ui: &mut egui::Ui,
        frame_style: &egui::Style,
        palette: ViewPalette,
        state: Option<JobState>,
    ) {
        let _header = card_frame(frame_style, palette).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.horizontal_wrapped(|ui| {
                ui.horizontal(|ui| {
                    brand_mark(ui, palette.primary);
                    ui.heading("Whisper");
                    ui.label(format!(
                        "Modèle · {}",
                        self.selected_model_name().unwrap_or("indisponible")
                    ));
                });
                let active_state = self
                    .view
                    .active_job
                    .map(|(_, state)| format!("{state:?}"))
                    .unwrap_or_else(|| "Prêt".to_owned());
                let status_label = format!("État : {active_state}");
                let (engine_label, engine_color, engine_accessible) = self.engine_badge(palette);
                let (compute_label, compute_color, compute_accessible) =
                    self.compute_badge(palette);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.stop_action_ui(ui, state);
                    let settings = ui
                        .add_sized(
                            [132.0, 44.0],
                            egui::Button::new("⚙  Paramètres")
                                .fill(palette.primary)
                                .stroke(egui::Stroke::new(1.0, palette.border)),
                        )
                        .on_hover_text("Paramètres avancés");
                    settings.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            settings.enabled(),
                            "Paramètres avancés",
                        )
                    });
                    #[cfg(test)]
                    {
                        self.test_ui.advanced_settings_button_rect = Some(settings.rect);
                    }
                    if settings.clicked() {
                        self.advanced_settings_open = !self.advanced_settings_open;
                    }
                    status_badge(ui, &compute_label, compute_color, &compute_accessible);
                    status_badge(ui, &engine_label, engine_color, &engine_accessible);
                    ui.small(status_label);
                });
            });
        });
        #[cfg(test)]
        {
            self.test_ui.main_header_rect = Some(_header.response.rect);
        }
    }

    fn render_page_content(
        &mut self,
        ui: &mut egui::Ui,
        frame_style: &egui::Style,
        busy: bool,
        can_enqueue: bool,
        destination: String,
        destination_scan_pending: bool,
    ) {
        let palette = ViewPalette::for_mode(ui.visuals().dark_mode);
        self.notices_ui(ui);
        egui::ScrollArea::vertical()
            .id_salt("desktop_main_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.advanced_settings_open {
                    card_frame(frame_style, palette).show(ui, |ui| {
                        ui.heading("Paramètres avancés");
                        self.settings_ui(ui, can_enqueue);
                    });
                    #[cfg(test)]
                    {
                        self.test_ui.advanced_settings_visible = true;
                    }
                    ui.add_space(8.0);
                } else {
                    #[cfg(test)]
                    {
                        self.test_ui.advanced_settings_visible = false;
                    }
                }
                self.render_primary_cards(ui, frame_style, palette, busy, can_enqueue);
                if !self.view.queue.is_empty() {
                    card_frame(frame_style, palette).show(ui, |ui| {
                        self.queue_ui(ui, busy);
                    });
                }
                card_frame(frame_style, palette).show(ui, |ui| {
                    self.history_ui(ui, busy, destination, destination_scan_pending);
                });
            });
    }

    fn render_primary_cards(
        &mut self,
        ui: &mut egui::Ui,
        frame_style: &egui::Style,
        palette: ViewPalette,
        busy: bool,
        can_enqueue: bool,
    ) {
        if ui.available_width() >= 1200.0 {
            ui.columns(2, |columns| {
                let _import = card_frame(frame_style, palette).show(&mut columns[0], |ui| {
                    ui.set_min_height(420.0);
                    self.start_actions_ui(ui, busy, can_enqueue, 324.0);
                    self.dialogs_ui(ui);
                });
                let _microphone = card_frame(frame_style, palette).show(&mut columns[1], |ui| {
                    ui.set_min_height(420.0);
                    self.microphone_settings_ui(ui, busy);
                    self.active_job_ui(ui);
                    if self.parakeet_edition_enabled {
                        self.render_unified_parakeet_ui(ui);
                        self.render_parakeet_capture_ui(ui);
                    }
                });
                #[cfg(test)]
                {
                    self.test_ui.import_actions_rect = Some(_import.response.rect);
                    self.test_ui.microphone_controls_rect = Some(_microphone.response.rect);
                }
                #[cfg(windows)]
                {
                    self.audio_drop_bounds = audio_drop::visible_bounds(
                        _import.response.rect,
                        columns[0].clip_rect(),
                        columns[0].ctx().viewport_rect(),
                    );
                }
                paint_dashed_border(&columns[0], _import.response.rect, palette.border);
            });
        } else {
            let _import = card_frame(frame_style, palette).show(ui, |ui| {
                self.start_actions_ui(ui, busy, can_enqueue, 178.0);
                self.dialogs_ui(ui);
            });
            let _microphone = card_frame(frame_style, palette).show(ui, |ui| {
                self.microphone_settings_ui(ui, busy);
                self.active_job_ui(ui);
                if self.parakeet_edition_enabled {
                    self.render_unified_parakeet_ui(ui);
                    self.render_parakeet_capture_ui(ui);
                }
            });
            #[cfg(test)]
            {
                self.test_ui.import_actions_rect = Some(_import.response.rect);
                self.test_ui.microphone_controls_rect = Some(_microphone.response.rect);
            }
            #[cfg(windows)]
            {
                self.audio_drop_bounds = audio_drop::visible_bounds(
                    _import.response.rect,
                    ui.clip_rect(),
                    ui.ctx().viewport_rect(),
                );
            }
            paint_dashed_border(ui, _import.response.rect, palette.border);
        }
    }

    fn selected_model_name(&self) -> Option<&str> {
        let selected = self.selection.model?;
        self.projection
            .as_ref()?
            .models
            .iter()
            .find(|model| model.id == selected)
            .map(|model| model.display_name.as_str())
    }

    #[cfg(test)]
    pub(in crate::ui::model) fn engine_badge_for_diagnostics(&self) -> (String, String) {
        let (label, _, accessible) = self.engine_badge(ViewPalette::for_mode(true));
        (label, accessible)
    }

    #[cfg(test)]
    pub(in crate::ui::model) fn compute_badge_for_diagnostics(&self) -> (String, String) {
        let (label, _, accessible) = self.compute_badge(ViewPalette::for_mode(true));
        (label, accessible)
    }
}

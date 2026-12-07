use crate::panels::input_script::{runs_from_log, InputEvent};
use crate::recording::format_recording_duration;
use crate::theme;
use eframe::egui;
use tas_shared::input_bits::{self, ALL};
use tas_shared::{TasMode, TasSharedState};

const ROW_COLORS: &[(u8, egui::Color32)] = &[
    (input_bits::LEFT, egui::Color32::from_rgb(91, 155, 245)),
    (input_bits::RIGHT, egui::Color32::from_rgb(242, 157, 56)),
    (input_bits::UP, egui::Color32::from_rgb(70, 194, 122)),
    (input_bits::DOWN, egui::Color32::from_rgb(229, 83, 75)),
    (input_bits::JUMP, egui::Color32::from_rgb(176, 124, 240)),
    (input_bits::SHIFT, egui::Color32::from_rgb(230, 195, 74)),
];

const ROW_NAMES: [&str; 6] = ["Left", "Right", "Up", "Down", "Jump", "Shift"];
const ROW_HEIGHT: f32 = 22.0;
const COMPACT_ROW_HEIGHT: f32 = 18.0;
const BLOCK_INSET: f32 = 3.0;
const RULER_HEIGHT: f32 = 22.0;

fn lane_height(compact: bool) -> f32 {
    if compact {
        COMPACT_ROW_HEIGHT
    } else {
        ROW_HEIGHT
    }
}

const MIN_WINDOW: u32 = 60;
const DEFAULT_WINDOW: u32 = 6000;
const GRAB_MARGIN: f32 = 4.0;
const MIN_LEN: u32 = 1;

fn brush_start(t: i32, end: u32) -> u32 {
    t.min(end as i32 - MIN_WINDOW as i32).max(0) as u32
}

fn brush_end(t: i32, start: u32, total: u32) -> u32 {
    t.max((start + MIN_WINDOW) as i32).min(total as i32).max(0) as u32
}

pub fn format_game_time(tick: u32, timer_anchor: u32) -> String {
    if tick < timer_anchor {
        format!("-{}", format_recording_duration(timer_anchor - tick))
    } else {
        format_recording_duration(tick - timer_anchor)
    }
}

pub fn game_timer_anchor(state: &TasSharedState, take_level: Option<&str>) -> u32 {
    let level = take_level.or_else(|| crate::level::resolved_level_code(state));
    crate::start_line::start_cross_tick(&state.rec_coords, state.recorded_count, level)
        .or_else(|| tas_shared::align::detect_first_moving(&state.rec_coords, state.recorded_count))
        .unwrap_or(0)
}

fn row_index(bit: u8) -> Option<usize> {
    ROW_COLORS.iter().position(|(b, _)| *b == bit)
}

fn ruler_tick_step(span: u32, bar_width: f32) -> u32 {
    const STEPS: [u32; 12] = [
        10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000,
    ];
    let span_f = span.max(1) as f32;
    for step in STEPS {
        if (step as f32 / span_f) * bar_width >= 76.0 {
            return step;
        }
    }
    50000
}

#[derive(Debug, Clone, Copy, Eq, Default)]
pub struct TimelineView {
    pub start: u32,
    pub end: u32,
    chosen: bool,
    last_total: u32,
}

impl PartialEq for TimelineView {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start && self.end == other.end && self.chosen == other.chosen
    }
}

impl TimelineView {
    #[cfg(test)]
    pub fn chosen(start: u32, end: u32) -> Self {
        Self {
            start,
            end,
            chosen: true,
            last_total: 0,
        }
    }

    pub fn reset_default(&mut self) {
        *self = Self::default();
    }

    pub fn fit(&mut self, total: u32) {
        self.start = 0;
        self.end = total;
        self.chosen = true;
    }

    fn span(&self) -> u32 {
        self.end.saturating_sub(self.start)
    }

    fn clamp(&mut self, total: u32) {
        if total == 0 {
            self.start = 0;
            self.end = 0;
            self.chosen = false;
            self.last_total = 0;
            return;
        }
        let shrank = total < self.last_total;
        self.last_total = total;
        if shrank && (total < self.span() || self.start >= total) {
            self.chosen = false;
        }
        if !self.chosen {
            let extent = total.max(DEFAULT_WINDOW);
            self.end = (self.start + DEFAULT_WINDOW).min(extent);
            self.start = self.end.saturating_sub(DEFAULT_WINDOW);
            return;
        }
        let extent = if self.end > total {
            total.max(DEFAULT_WINDOW)
        } else {
            total
        };
        if self.end > extent {
            self.end = extent;
        }
        if self.start >= self.end {
            self.start = 0;
        }
        let min_win = MIN_WINDOW.min(extent);
        if self.span() < min_win {
            self.end = (self.start + min_win).min(extent);
            if self.span() < min_win {
                self.start = self.end.saturating_sub(min_win);
            }
        }
    }

    pub fn zoom_at(&mut self, cursor_tick: f32, factor: f32, total: u32) {
        let span = self.span() as f32;
        if span <= 0.0 {
            return;
        }
        self.chosen = true;
        let new_span = (span * factor).clamp(MIN_WINDOW.min(total) as f32, total as f32);
        let frac = ((cursor_tick - self.start as f32) / span).clamp(0.0, 1.0);
        let mut s = cursor_tick - frac * new_span;
        if s < 0.0 {
            s = 0.0;
        }
        if s + new_span > total as f32 {
            s = total as f32 - new_span;
        }
        if s < 0.0 {
            s = 0.0;
        }
        self.start = s.round() as u32;
        self.end = (self.start + new_span.round() as u32).min(total);
    }

    pub fn zoom_center(&mut self, factor: f32, total: Option<u32>) {
        let span = self.span() as f32;
        if span <= 0.0 {
            return;
        }
        self.chosen = true;
        let center = self.start as f32 + span / 2.0;
        if let Some(total) = total.filter(|&t| t > 0) {
            let min_win = MIN_WINDOW.min(total) as f32;
            let new_span = (span * factor).clamp(min_win, total as f32);
            let s = (center - new_span / 2.0).clamp(0.0, (total as f32 - new_span).max(0.0));
            self.start = s.round() as u32;
            self.end = (self.start + new_span.round() as u32).min(total);
        } else {
            let new_span = (span * factor).max(MIN_WINDOW as f32);
            let s = (center - new_span / 2.0).max(0.0);
            self.start = s.round() as u32;
            self.end = self.start + new_span.round() as u32;
        }
    }

    fn pan(&mut self, delta: i64, total: u32) {
        self.chosen = true;
        let span = self.span() as i64;
        let mut s = self.start as i64 + delta;
        if s + span > total as i64 {
            s = total as i64 - span;
        }
        if s < 0 {
            s = 0;
        }
        self.start = s as u32;
        self.end = (self.start + span as u32).min(total);
    }

    fn follow(&mut self, pos: u32, total: u32) {
        let span = self.span();
        let max_scroll = total.saturating_sub(span);
        let new_start = auto_scroll_position(
            pos as usize,
            self.start as usize,
            span as usize,
            max_scroll as usize,
        ) as u32;
        self.start = new_start;
        self.end = (new_start + span).min(total);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Start,
    End,
    Move,
}

struct BlockDrag {
    idx: usize,
    mode: DragMode,
    orig: InputEvent,
    pointer_start_x: f32,
}

fn dragged_event(drag: &BlockDrag, pointer_x: f32, px_per_tick: f32, total: u32) -> InputEvent {
    let dt = ((pointer_x - drag.pointer_start_x) / px_per_tick).round() as i64;
    let mut event = drag.orig;
    match drag.mode {
        DragMode::Start => {
            event.start =
                (event.start as i64 + dt).clamp(0, event.end as i64 - MIN_LEN as i64) as u32;
        }
        DragMode::End => {
            event.end = (event.end as i64 + dt)
                .clamp(event.start as i64 + MIN_LEN as i64, total as i64)
                as u32;
        }
        DragMode::Move => {
            let len = event.end - event.start;
            event.start = (event.start as i64 + dt).clamp(0, (total - len) as i64) as u32;
            event.end = event.start + len;
        }
    }
    event
}

#[derive(Default)]
pub struct TimelineEdit {
    pub selected: Option<InputEvent>,
    work: Vec<InputEvent>,
    cached_runs: Vec<InputEvent>,
    cached_key: Option<(u32, u32)>,
    drag: Option<BlockDrag>,
    field: Option<(InputEvent, InputEvent)>,
}

#[derive(Default)]
pub struct TimelineProps {
    pub watching_script: bool,
    pub compact: bool,
    pub catchup_active: bool,
    pub aligned_bases: Option<(u32, u32)>,
    pub timer_anchor: Option<u32>,
}

#[derive(Default)]
pub struct TimelineOutcome {
    pub continue_changed: bool,
    pub events: Option<Vec<InputEvent>>,
    pub commit_undo: bool,
    pub action_label: Option<String>,
    pub open_text_script: bool,
    pub hovered: bool,
    pub wheel_used: bool,
}

fn edit_action_label(mode: DragMode, orig: InputEvent, now: InputEvent) -> String {
    let k = ALL[row_index(orig.bit).unwrap_or(0)].1;
    match mode {
        DragMode::Move => format!("Moved {} {} to {}t", k, orig.start, now.start),
        DragMode::Start => format!("Set {} start {} to {}t", k, orig.start, now.start),
        DragMode::End => format!("Set {} end {} to {}t", k, orig.end, now.end),
    }
}

fn render_toolbar(
    ui: &mut egui::Ui,
    total: u32,
    editable: bool,
    timer_anchor: u32,
    view: &mut TimelineView,
    props: &TimelineProps,
    outcome: &mut TimelineOutcome,
) {
    let canvas_end = total.max(view.end);
    let render_actions = |ui: &mut egui::Ui, view: &mut TimelineView, out: &mut TimelineOutcome| {
        if total > 0 {
            let zoom_btn = |ui: &mut egui::Ui, label: &str, hover: &str| {
                ui.add(
                    egui::Button::new(
                        egui::RichText::new(label)
                            .size(11.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .min_size(egui::vec2(24.0, 22.0)),
                )
                .on_hover_text(hover)
            };
            if zoom_btn(ui, "Fit", "Show the entire recording").clicked() {
                view.fit(total);
            }
            if zoom_btn(ui, "\u{2212}", "Zoom out (-)").clicked() {
                view.zoom_center(1.35, Some(canvas_end));
            }
            if zoom_btn(ui, "+", "Zoom in (+)").clicked() {
                view.zoom_center(0.72, Some(canvas_end));
            }
        }
        if props.watching_script {
            theme::status_pill(
                ui,
                "watching",
                theme::ACCENT_PLAY,
                theme::CHIP_GREEN_BG,
                theme::CHIP_GREEN_FG,
                10.5,
            )
            .on_hover_text("Watching the script file — saving it reloads this recording");
        }
        let script_btn = ui
            .add_enabled(
                total > 0,
                egui::Button::new(egui::RichText::new("\u{2197} Text Script").size(11.5))
                    .min_size(egui::vec2(0.0, 22.0)),
            )
            .on_hover_text("Open the recording in your text editor; saving reloads it");
        if script_btn.clicked() {
            out.open_text_script = true;
        }
    };

    let range_text = (total > 0).then(|| {
        let zoom = canvas_end as f32 / view.span().max(1) as f32;
        format!(
            "{} – {}  ({:.2}×)",
            format_game_time(view.start, timer_anchor),
            format_game_time(view.end.saturating_sub(1), timer_anchor),
            zoom
        )
    });

    let render_title = |ui: &mut egui::Ui| {
        ui.label(
            egui::RichText::new("Inputs")
                .strong()
                .size(13.5)
                .color(theme::TEXT_PRIMARY),
        );
        if total > 0 && !editable {
            theme::pill(ui, "Locked", theme::BG_WELL, theme::TEXT_SECONDARY, 10.0)
                .on_hover_text("Stop playback or recording (F11) to edit inputs");
        }
        if let Some(ref text) = range_text {
            ui.label(
                egui::RichText::new(text)
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
            );
        }
    };

    if ui.available_width() >= 520.0 {
        ui.horizontal(|ui| {
            render_title(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let script_btn = ui
                    .add_enabled(
                        total > 0,
                        egui::Button::new(egui::RichText::new("\u{2197} Text Script").size(11.5))
                            .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .on_hover_text("Open the recording in your text editor; saving reloads it");
                if script_btn.clicked() {
                    outcome.open_text_script = true;
                }
                if props.watching_script {
                    theme::pill(
                        ui,
                        "\u{25CF} watching",
                        theme::CHIP_GREEN_BG,
                        theme::CHIP_GREEN_FG,
                        10.5,
                    )
                    .on_hover_text("Watching the script file — saving it reloads this recording");
                }
                if total > 0 {
                    if ui
                        .add(egui::Button::new("+").min_size(egui::vec2(24.0, 22.0)))
                        .on_hover_text("Zoom in (+)")
                        .clicked()
                    {
                        view.zoom_center(0.72, Some(canvas_end));
                    }
                    if ui
                        .add(egui::Button::new("\u{2212}").min_size(egui::vec2(24.0, 22.0)))
                        .on_hover_text("Zoom out (-)")
                        .clicked()
                    {
                        view.zoom_center(1.35, Some(canvas_end));
                    }
                    if ui
                        .add(egui::Button::new("Fit").min_size(egui::vec2(30.0, 22.0)))
                        .on_hover_text("Show the entire recording")
                        .clicked()
                    {
                        view.fit(total);
                    }
                }
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            render_title(ui);
            render_actions(ui, view, outcome);
        });
    }
}

pub fn show(
    ui: &mut egui::Ui,
    state: &TasSharedState,
    take_level: Option<&str>,
    view: &mut TimelineView,
    continue_from: &mut u32,
    edit: &mut TimelineEdit,
    props: &TimelineProps,
) -> TimelineOutcome {
    let mut outcome = TimelineOutcome::default();
    let total = state.recorded_count;
    let editable = state.mode == TasMode::Off as u32;
    let frame = if props.compact {
        theme::compact_card_frame()
    } else {
        theme::card_frame()
    };

    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if total == 0 {
            render_toolbar(ui, 0, editable, 0, view, props, &mut outcome);
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 108.0),
                egui::Sense::hover(),
            );
            ui.painter().rect(
                rect,
                6.0,
                theme::BG_PANEL,
                egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No recording loaded · Press New (F9) or restore a take from History",
                egui::FontId::proportional(12.0),
                theme::TEXT_MUTED,
            );
            return;
        }

        view.clamp(total);
        let canvas_end = total.max(view.end);
        let timer_anchor = props
            .timer_anchor
            .unwrap_or_else(|| game_timer_anchor(state, take_level));

        let active_tick = active_timeline_tick(state, props.aligned_bases);
        if let Some((pos, _)) = active_tick {
            view.follow(pos as u32, canvas_end);
        }
        if !editable {
            edit.drag = None;
            edit.field = None;
        }

        let n = (total as usize).min(state.input_log.len());
        let cache_key = (total, crc32fast::hash(&state.input_log[..n]));
        let runs_changed = edit.cached_key != Some(cache_key);
        if runs_changed {
            edit.cached_runs = runs_from_log(&state.input_log, total);
            edit.cached_key = Some(cache_key);
        }
        if editable
            && edit.drag.is_none()
            && edit.field.is_none()
            && (runs_changed || edit.work != edit.cached_runs)
        {
            edit.work.clone_from(&edit.cached_runs);
        }

        render_toolbar(ui, total, editable, timer_anchor, view, props, &mut outcome);
        ui.add_space(6.0);

        let num_rows = ALL.len();
        let row_h = lane_height(props.compact);
        let total_height = RULER_HEIGHT + row_h * num_rows as f32 + 2.0;
        let width = ui.available_width().max(180.0);
        let narrow_gutter = props.compact || width < 480.0;
        let label_width = if narrow_gutter { 34.0 } else { 66.0 };

        let (response, painter) = ui.allocate_painter(
            egui::vec2(width, total_height),
            egui::Sense::click_and_drag(),
        );
        let rect = response.rect;
        painter.rect(
            rect,
            6.0,
            theme::BG_PANEL,
            egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );

        let bar_left = rect.left() + label_width;
        let bar_right = rect.right() - 6.0;
        let bar_width = (bar_right - bar_left).max(60.0);
        let rows_top = rect.top() + RULER_HEIGHT;
        let rows_bottom = rows_top + row_h * num_rows as f32;

        let visible_rect = rect.intersect(ui.clip_rect());
        if edit.drag.is_none() && ui.rect_contains_pointer(visible_rect) {
            outcome.hovered = true;
            if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                let (scroll, shift) = ui.input(|i| (i.raw_scroll_delta, i.modifiers.shift));
                let pan_px = if scroll.x.abs() > 0.0 {
                    scroll.x
                } else if shift && scroll.y.abs() > 0.0 {
                    scroll.y
                } else {
                    0.0
                };
                if pan_px.abs() > 0.0 {
                    outcome.wheel_used = true;
                    let dt = (-pan_px / bar_width * view.span().max(1) as f32).round() as i64;
                    if dt != 0 {
                        view.pan(dt, canvas_end);
                    }
                } else if scroll.y.abs() > 0.0 {
                    outcome.wheel_used = true;
                    let frac = ((p.x - bar_left) / bar_width).clamp(0.0, 1.0);
                    let cursor_tick = view.start as f32 + frac * view.span().max(1) as f32;
                    let steps = (scroll.y / 40.0).clamp(-3.0, 3.0);
                    let factor = 0.85_f32.powf(steps);
                    view.zoom_at(cursor_tick, factor, canvas_end);
                }
            }
            ui.ctx().input_mut(|i| {
                i.raw_scroll_delta = egui::Vec2::ZERO;
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            });
        }
        if edit.drag.is_none() {
            let middle_pan_dx = ui.input(|i| {
                let started_here = i
                    .pointer
                    .press_origin()
                    .is_some_and(|p| visible_rect.contains(p));
                if i.pointer.button_down(egui::PointerButton::Middle) && started_here {
                    i.pointer.delta().x
                } else {
                    0.0
                }
            });
            if middle_pan_dx.abs() > 0.0 {
                let dt = (-middle_pan_dx / bar_width * view.span().max(1) as f32).round() as i64;
                if dt != 0 {
                    view.pan(dt, canvas_end);
                }
            }
        }

        let vs = view.start;
        let ve = view.end;
        let span = ve.saturating_sub(vs).max(1);
        let span_f = span as f32;
        let to_px = move |t: u32| -> f32 {
            let p = bar_left + t.saturating_sub(vs) as f32 / span_f * bar_width;
            p.clamp(bar_left, bar_right)
        };

        let ruler_rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), rows_top));
        painter.rect_filled(
            ruler_rect,
            egui::Rounding {
                nw: 6.0,
                ne: 6.0,
                sw: 0.0,
                se: 0.0,
            },
            theme::BG_WELL,
        );
        painter.line_segment(
            [
                egui::pos2(rect.left(), rows_top),
                egui::pos2(rect.right(), rows_top),
            ],
            egui::Stroke::new(1.0_f32, theme::BORDER),
        );
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.top() + RULER_HEIGHT * 0.5),
            egui::Align2::LEFT_CENTER,
            if narrow_gutter { "KEY" } else { "INPUT" },
            egui::FontId::monospace(9.0),
            theme::TEXT_MUTED,
        );

        for row_idx in 0..num_rows {
            let y = rows_top + row_idx as f32 * row_h;
            let row_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, y),
                egui::pos2(rect.right() - 1.0, y + row_h),
            );
            if row_idx % 2 == 1 {
                painter.rect_filled(row_rect, 0.0, egui::Color32::from_rgb(20, 25, 35));
            }
            if row_idx > 0 {
                painter.line_segment(
                    [egui::pos2(bar_left, y), egui::pos2(rect.right() - 1.0, y)],
                    egui::Stroke::new(
                        1.0_f32,
                        egui::Color32::from_rgba_unmultiplied(42, 52, 69, 90),
                    ),
                );
            }
        }
        painter.line_segment(
            [
                egui::pos2(bar_left, rect.top()),
                egui::pos2(bar_left, rows_bottom),
            ],
            egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );

        let step = ruler_tick_step(span, bar_width);
        let first_offset = (vs as i64 - timer_anchor as i64).div_euclid(step as i64) * step as i64;
        let mut tick_i = timer_anchor as i64 + first_offset;
        if tick_i < vs as i64 {
            tick_i += step as i64;
        }
        let mut continue_tick = (*continue_from).min(total);
        let badge_for_tick = |tick: u32| -> Option<egui::Rect> {
            if tick >= vs && tick <= ve {
                let px = to_px(tick);
                let badge_w = 34.0;
                let bx0 = (px - badge_w * 0.5)
                    .clamp(bar_left + 1.0, (bar_right - badge_w).max(bar_left + 1.0));
                Some(egui::Rect::from_min_max(
                    egui::pos2(bx0, rect.top() + 3.0),
                    egui::pos2(bx0 + badge_w, rows_top - 3.0),
                ))
            } else {
                None
            }
        };
        let mut cont_badge_rect = badge_for_tick(continue_tick);

        let mut last_label_right = bar_left - 8.0;
        while tick_i < ve as i64 {
            let t = tick_i as u32;
            let px = to_px(t);
            let is_start_line = t == timer_anchor && timer_anchor > 0;
            let grid_color = if is_start_line {
                egui::Color32::from_rgba_unmultiplied(240, 180, 76, 70)
            } else {
                egui::Color32::from_rgba_unmultiplied(155, 166, 184, 20)
            };
            painter.line_segment(
                [egui::pos2(px, rows_top), egui::pos2(px, rows_bottom)],
                egui::Stroke::new(1.0_f32, grid_color),
            );
            painter.line_segment(
                [egui::pos2(px, rows_top - 4.0), egui::pos2(px, rows_top)],
                egui::Stroke::new(
                    1.0_f32,
                    if is_start_line {
                        theme::ACCENT_GOLD
                    } else {
                        theme::BORDER
                    },
                ),
            );
            let text = format_game_time(t, timer_anchor);
            let est_w = text.len() as f32 * 6.2 + 8.0;
            let lx0 = px - est_w * 0.5;
            let lx1 = lx0 + est_w;
            let in_bounds = lx0 >= bar_left + 1.0 && lx1 <= bar_right - 1.0;
            let collides_cont =
                cont_badge_rect.is_some_and(|r| lx1 > r.left() - 4.0 && lx0 < r.right() + 4.0);
            if in_bounds && lx0 >= last_label_right + 6.0 && !collides_cont {
                painter.text(
                    egui::pos2(px, rect.top() + RULER_HEIGHT * 0.48),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::monospace(9.5),
                    if is_start_line {
                        theme::ACCENT_GOLD
                    } else {
                        theme::TEXT_SECONDARY
                    },
                );
                last_label_right = lx1;
            }
            tick_i += step as i64;
        }

        if continue_tick > 0 && continue_tick < total && continue_tick < ve {
            let x0 = if continue_tick <= vs {
                bar_left
            } else {
                to_px(continue_tick)
            };
            let x1 = to_px(total.min(ve));
            if x1 > x0 {
                let post_rect =
                    egui::Rect::from_min_max(egui::pos2(x0, rows_top), egui::pos2(x1, rows_bottom));
                painter.rect_filled(
                    post_rect,
                    0.0,
                    egui::Color32::from_rgba_unmultiplied(76, 141, 246, 13),
                );
            }
        }
        if total < ve {
            let x_end = to_px(total);
            let unwritten = egui::Rect::from_min_max(
                egui::pos2(x_end, rows_top),
                egui::pos2(bar_right, rows_bottom),
            );
            painter.rect_filled(
                unwritten,
                0.0,
                egui::Color32::from_rgba_unmultiplied(8, 10, 15, 115),
            );
            painter.line_segment(
                [egui::pos2(x_end, rows_top), egui::pos2(x_end, rows_bottom)],
                egui::Stroke::new(1.0_f32, theme::BORDER),
            );
        }

        for (row_idx, (_, label, _)) in ALL.iter().enumerate() {
            let y = rows_top + row_idx as f32 * row_h;
            let cy = y + row_h * 0.5;
            let dot_color = ROW_COLORS[row_idx].1;
            painter.circle_filled(egui::pos2(rect.left() + 10.0, cy), 3.2, dot_color);
            let text = if narrow_gutter {
                *label
            } else {
                ROW_NAMES[row_idx]
            };
            painter.text(
                egui::pos2(rect.left() + 18.0, cy),
                egui::Align2::LEFT_CENTER,
                text,
                if narrow_gutter {
                    egui::FontId::monospace(10.0)
                } else {
                    egui::FontId::proportional(11.0)
                },
                theme::TEXT_PRIMARY,
            );
        }

        let mut block_rects: Vec<egui::Rect> = Vec::new();
        let mut drag_just_ended = false;
        if editable {
            let pxpt = bar_width / span_f;
            let work_len = edit.work.len();
            block_rects.reserve(work_len);
            let mut edited = false;
            for i in 0..work_len {
                let ev = edit.work[i];
                let Some(row_idx) = row_index(ev.bit) else {
                    continue;
                };
                if (ev.end <= view.start || ev.start >= view.end)
                    && !edit.drag.as_ref().is_some_and(|drag| drag.idx == i)
                {
                    continue;
                }
                let color = ROW_COLORS[row_idx].1;
                let y = rows_top + row_idx as f32 * row_h;
                let x0 = to_px(ev.start);
                let x1 = to_px(ev.end).max(x0 + 2.5);
                let block = egui::Rect::from_min_max(
                    egui::pos2(x0, y + BLOCK_INSET),
                    egui::pos2(x1, y + row_h - BLOCK_INSET),
                );
                painter.rect_filled(block, 2.5, color);
                block_rects.push(block);
                if edit.selected == Some(ev) {
                    painter.rect_stroke(
                        block,
                        2.5,
                        egui::Stroke::new(1.5_f32, egui::Color32::WHITE),
                    );
                }

                let id = ui.id().with(("blk", ev.bit, i));
                let hw = 4.0_f32.min(block.width() / 3.0);
                let lh = egui::Rect::from_min_max(
                    block.min,
                    egui::pos2(block.left() + hw, block.bottom()),
                );
                let rh = egui::Rect::from_min_max(
                    egui::pos2(block.right() - hw, block.top()),
                    block.max,
                );
                let body = egui::Rect::from_min_max(
                    egui::pos2(block.left() + hw, block.top()),
                    egui::pos2(block.right() - hw, block.bottom()),
                );
                let lr = ui
                    .interact(lh, id.with("l"), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                let rr = ui
                    .interact(rh, id.with("r"), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                let br = ui
                    .interact(body, id.with("b"), egui::Sense::click_and_drag())
                    .on_hover_cursor(egui::CursorIcon::Grab);
                crate::probe::tag_with(&br, || {
                    format!("timeline.block.{}.{}", ALL[row_idx].1, ev.start)
                });

                if lr.clicked() || rr.clicked() || br.clicked() {
                    edit.selected = Some(ev);
                }
                let started = [
                    (&lr, DragMode::Start, x0),
                    (&rr, DragMode::End, x1),
                    (&br, DragMode::Move, block.center().x),
                ]
                .into_iter()
                .find(|(r, ..)| r.drag_started_by(egui::PointerButton::Primary));
                if let Some((_, mode, x)) = started {
                    edit.drag = Some(BlockDrag {
                        idx: i,
                        mode,
                        orig: ev,
                        pointer_start_x: ui.input(|i| i.pointer.press_origin().map_or(x, |p| p.x)),
                    });
                    edit.selected = Some(ev);
                }

                if let Some(drag) = &edit.drag {
                    if drag.idx == i {
                        if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                            let e = dragged_event(drag, pointer.x, pxpt, total);
                            if e != edit.work[i] {
                                edit.work[i] = e;
                                edit.selected = Some(e);
                            }
                        }
                        if lr.drag_stopped_by(egui::PointerButton::Primary)
                            || rr.drag_stopped_by(egui::PointerButton::Primary)
                            || br.drag_stopped_by(egui::PointerButton::Primary)
                        {
                            drag_just_ended = true;
                            let final_ev = edit.work[i];
                            let orig_ev = drag.orig;
                            let drag_mode = drag.mode;
                            edit.drag = None;
                            if final_ev != orig_ev {
                                outcome.action_label =
                                    Some(edit_action_label(drag_mode, orig_ev, final_ev));
                                outcome.commit_undo = true;
                                edited = true;
                            }
                        }
                    }
                }
            }
            if edited {
                outcome.events = Some(edit.work.clone());
            }
        } else {
            for (row_idx, &(bit, color)) in ROW_COLORS.iter().enumerate() {
                let y = rows_top + row_idx as f32 * row_h;
                let lane = egui::Rect::from_min_size(
                    egui::pos2(bar_left, y + BLOCK_INSET),
                    egui::vec2(bar_width, row_h - 2.0 * BLOCK_INSET),
                );
                paint_runs(
                    &painter,
                    &edit.cached_runs,
                    bit,
                    color,
                    lane,
                    view.start,
                    view.end,
                );
            }
        }

        let lanes = egui::Rect::from_min_max(
            egui::pos2(bar_left, rows_top),
            egui::pos2(bar_right, rows_bottom),
        );
        let ruler_scrub_zone = egui::Rect::from_min_max(
            egui::pos2(bar_left, rect.top()),
            egui::pos2(bar_right, rows_top),
        );
        let ruler_resp = ui
            .interact(
                ruler_scrub_zone,
                ui.id().with("timeline_ruler_cont_scrub"),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Click or drag ruler to move the CONT start point");

        let block_gesture = edit.drag.is_some() || drag_just_ended || outcome.commit_undo;
        let ruler_scrubbed = ruler_resp.clicked()
            || ruler_resp.dragged_by(egui::PointerButton::Primary)
            || ruler_resp.drag_stopped_by(egui::PointerButton::Primary);
        if !block_gesture && ruler_scrubbed {
            let pos = ruler_resp
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.interact_pos()));
            if let Some(pos) = pos {
                let rel = ((pos.x - bar_left) / bar_width).clamp(0.0, 1.0);
                let frame = (view.start + (rel * span_f).round() as u32).min(total);
                if frame != *continue_from || ruler_resp.clicked() {
                    *continue_from = frame;
                    outcome.continue_changed = true;
                    continue_tick = frame.min(total);
                    cont_badge_rect = badge_for_tick(continue_tick);
                    ui.ctx().request_repaint();
                }
            }
        } else if !block_gesture
            && (response.clicked()
                || (response.dragged_by(egui::PointerButton::Primary) && !editable))
        {
            if let Some(pos) = response.interact_pointer_pos() {
                if open_lane_space(pos, lanes, &block_rects) {
                    if let Some(tick) = lane_tick(pos, lanes, view.start, span_f) {
                        let frame = tick.min(total);
                        if frame != *continue_from || response.clicked() {
                            *continue_from = frame;
                            outcome.continue_changed = true;
                            continue_tick = frame.min(total);
                            cont_badge_rect = badge_for_tick(continue_tick);
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        }

        let playhead_color = |mode: TasMode| theme::mode_color(mode, props.catchup_active);

        if let Some((tick, mode)) = active_tick {
            let tick = tick as u32;
            if tick >= view.start && tick < view.end {
                let px = to_px(tick);
                let color = playhead_color(mode);
                let hi = egui::Rect::from_min_max(
                    egui::pos2((px - 2.5).max(bar_left), rows_top),
                    egui::pos2((px + 2.5).min(bar_right), rows_bottom),
                );
                painter.rect_filled(hi, 1.0, color.gamma_multiply(0.28));
                painter.line_segment(
                    [egui::pos2(px, rows_top), egui::pos2(px, rows_bottom)],
                    egui::Stroke::new(2.0_f32, color),
                );
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(px - 5.0, rows_top - 7.0),
                        egui::pos2(px + 5.0, rows_top - 7.0),
                        egui::pos2(px, rows_top),
                    ],
                    color,
                    egui::Stroke::NONE,
                ));
            }
        }

        if let Some(badge) = cont_badge_rect {
            let px = to_px(continue_tick);
            painter.line_segment(
                [egui::pos2(px, rows_top), egui::pos2(px, rows_bottom)],
                egui::Stroke::new(1.5_f32, theme::ACCENT_CONT),
            );
            painter.rect_filled(badge, 3.0, theme::ACCENT_CONT);
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                "CONT",
                egui::FontId::monospace(8.5),
                theme::TEXT_ON_ACCENT,
            );
        }

        let visible_lanes = lanes.intersect(ui.clip_rect());
        if ui.rect_contains_pointer(visible_lanes) {
            if let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos()) {
                if let Some(hover_tick) = lane_tick(hover_pos, lanes, view.start, span_f) {
                    let hx = hover_pos.x.clamp(bar_left, bar_right);
                    painter.line_segment(
                        [egui::pos2(hx, rows_top), egui::pos2(hx, rows_bottom)],
                        egui::Stroke::new(
                            1.0_f32,
                            egui::Color32::from_rgba_unmultiplied(232, 237, 245, 50),
                        ),
                    );
                    let tip = format!(
                        "{} · {}t",
                        format_game_time(hover_tick, timer_anchor),
                        hover_tick
                    );
                    let tip_w = tip.len() as f32 * 5.8 + 10.0;
                    let tx0 = (hx - tip_w * 0.5)
                        .clamp(bar_left + 2.0, (bar_right - tip_w).max(bar_left + 2.0));
                    let tip_rect = egui::Rect::from_min_max(
                        egui::pos2(tx0, rect.top() + 2.0),
                        egui::pos2(tx0 + tip_w, rows_top - 2.0),
                    );
                    painter.rect(
                        tip_rect,
                        3.0,
                        theme::BG_CARD,
                        egui::Stroke::new(1.0_f32, theme::BORDER),
                    );
                    painter.text(
                        tip_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tip,
                        egui::FontId::monospace(9.5),
                        theme::TEXT_PRIMARY,
                    );
                }
            }
        }

        brush(
            ui,
            &edit.cached_runs,
            view,
            canvas_end,
            total,
            width,
            label_width,
            narrow_gutter,
            continue_tick,
            active_tick.map(|(t, m)| (t as u32, playhead_color(m))),
        );

        ui.add_space(6.0);
        if editable {
            edit_controls(ui, edit, total, timer_anchor, continue_from, &mut outcome);
        } else {
            ui.label(
                egui::RichText::new("Stop playback or recording (F11) to edit inputs.")
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
        }
    });

    outcome
}

fn open_lane_space(pos: egui::Pos2, lanes: egui::Rect, blocks: &[egui::Rect]) -> bool {
    lanes.contains(pos)
        && !blocks
            .iter()
            .any(|b| b.expand2(egui::vec2(GRAB_MARGIN, 0.0)).contains(pos))
}

fn lane_tick(pos: egui::Pos2, lanes: egui::Rect, view_start: u32, span: f32) -> Option<u32> {
    lanes.contains(pos).then(|| {
        let rel = ((pos.x - lanes.left()) / lanes.width()).clamp(0.0, 1.0);
        view_start + (rel * span) as u32
    })
}

fn edit_controls(
    ui: &mut egui::Ui,
    edit: &mut TimelineEdit,
    total: u32,
    timer_anchor: u32,
    continue_from: &mut u32,
    outcome: &mut TimelineOutcome,
) {
    let Some(sel) = edit.selected else {
        ui.label(
            egui::RichText::new(
                "Click or drag the top ruler (or open lane space) to move CONT · click a block to edit · scroll to zoom · middle-drag to pan",
            )
            .size(11.0)
            .color(theme::TEXT_MUTED),
        );
        return;
    };
    let Some(idx) = edit.work.iter().position(|e| *e == sel) else {
        edit.selected = None;
        return;
    };
    let pending = edit
        .field
        .filter(|(orig, _)| *orig == sel)
        .map(|(_, ev)| ev);
    let mut ev = pending.unwrap_or(edit.work[idx]);
    let row = row_index(ev.bit).unwrap_or(0);
    let mut changed = false;
    let mut dragging = false;
    let mut released = false;
    let mut delete = false;
    let mut field =
        |ui: &mut egui::Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, name: &str| {
            let r = ui
                .push_id((sel.bit, sel.start, sel.end, name), |ui| {
                    ui.add(
                        egui::DragValue::new(value)
                            .range(range)
                            .speed(1.0)
                            .update_while_editing(false),
                    )
                })
                .inner;
            crate::probe::tag(&r, name);
            changed |= r.changed();
            dragging |= r.dragged();
            released |= r.drag_stopped();
        };
    let start_max = ev
        .end
        .saturating_sub(MIN_LEN)
        .min(total.saturating_sub(MIN_LEN));
    let end_min = ev.start.saturating_add(MIN_LEN).min(total);

    theme::well_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            ui.colored_label(
                ROW_COLORS[row].1,
                egui::RichText::new(format!("{} ({})", ROW_NAMES[row], ALL[row].1)).strong(),
            );
            ui.label(egui::RichText::new("Start").color(theme::TEXT_SECONDARY));
            field(ui, &mut ev.start, 0..=start_max, "timeline.start");
            ui.label(
                egui::RichText::new(format!("t  {}", format_game_time(ev.start, timer_anchor)))
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
            );
            ui.label(egui::RichText::new("End").color(theme::TEXT_SECONDARY));
            field(ui, &mut ev.end, end_min..=total, "timeline.end");
            ui.label(
                egui::RichText::new(format!("t  {}", format_game_time(ev.end, timer_anchor)))
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
            );
            let length = ev.end.saturating_sub(ev.start);
            theme::pill(
                ui,
                format!("{}t · {}", length, format_recording_duration(length)),
                theme::BG_PANEL,
                theme::TEXT_SECONDARY,
                10.5,
            );
            let cont_here = ui
                .add(
                    egui::Button::new(egui::RichText::new("CONT here").color(theme::CHIP_BLUE_FG))
                        .fill(theme::CHIP_BLUE_BG)
                        .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_CONT)),
                )
                .on_hover_text(format!("Set CONT start frame to {}t", ev.start));
            if cont_here.clicked() {
                *continue_from = ev.start;
                outcome.continue_changed = true;
            }
            let delete_button = ui.add(
                egui::Button::new(egui::RichText::new("Delete").color(theme::CHIP_RED_FG))
                    .fill(theme::CHIP_RED_BG)
                    .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_ERR)),
            );
            crate::probe::tag(&delete_button, "timeline.delete");
            if delete_button.clicked() {
                delete = true;
            }
        });
    });

    if edit.drag.is_none() && !ui.ctx().wants_keyboard_input() {
        let (key_delete, key_escape) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if key_delete {
            delete = true;
        } else if key_escape {
            edit.field = None;
            edit.selected = None;
            return;
        }
    }

    if delete {
        edit.drag = None;
        edit.field = None;
        let label = format!("Deleted {} {}-{}t", ALL[row].1, sel.start, sel.end);
        edit.work.remove(idx);
        edit.selected = None;
        outcome.events = Some(edit.work.clone());
        outcome.commit_undo = true;
        outcome.action_label = Some(label);
        return;
    }
    if changed || released {
        ev.start = ev.start.min(total.saturating_sub(MIN_LEN));
        ev.end = ev.end.min(total);
        if ev.end <= ev.start {
            ev.end = (ev.start + MIN_LEN).min(total);
        }
    }
    if dragging && !released {
        edit.field = Some((sel, ev));
        return;
    }
    edit.field = None;
    if (changed || released) && ev != sel {
        edit.work[idx] = ev;
        edit.selected = Some(ev);
        outcome.events = Some(edit.work.clone());
        outcome.commit_undo = true;
        outcome.action_label = Some(format!("Set {} {}-{}t", ALL[row].1, ev.start, ev.end));
    }
}

#[allow(clippy::too_many_arguments)]
fn brush(
    ui: &mut egui::Ui,
    runs: &[InputEvent],
    view: &mut TimelineView,
    total: u32,
    recorded_end: u32,
    width: f32,
    inset: f32,
    narrow_gutter: bool,
    continue_tick: u32,
    playhead: Option<(u32, egui::Color32)>,
) {
    ui.add_space(5.0);
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::hover());
    ui.painter().text(
        egui::pos2(area.left() + 8.0, area.center().y),
        egui::Align2::LEFT_CENTER,
        if narrow_gutter { "All" } else { "Overview" },
        egui::FontId::proportional(10.0),
        theme::TEXT_MUTED,
    );

    let brush_rect = egui::Rect::from_min_size(
        egui::pos2(area.left() + inset, area.top()),
        egui::vec2((width - inset - 4.0).max(60.0), 28.0),
    );
    let painter = ui.painter_at(brush_rect);
    painter.rect(
        brush_rect,
        5.0,
        theme::BG_WINDOW,
        egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
    );

    for (i, &(bit, color)) in ROW_COLORS.iter().enumerate() {
        let y = brush_rect.top() + 3.5 + i as f32 * 3.5;
        let lane = egui::Rect::from_min_size(
            egui::pos2(brush_rect.left() + 3.0, y),
            egui::vec2((brush_rect.width() - 6.0).max(1.0), 2.5),
        );
        paint_runs(
            &painter,
            runs,
            bit,
            color.gamma_multiply(0.82),
            lane,
            0,
            total,
        );
    }

    let inner_left = brush_rect.left() + 3.0;
    let inner_w = (brush_rect.width() - 6.0).max(1.0);
    let inner_right = inner_left + inner_w;
    let ppt = inner_w / total as f32;

    if recorded_end < total {
        let rx = (inner_left + recorded_end as f32 * ppt).clamp(inner_left, inner_right);
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rx, brush_rect.top() + 1.0),
                egui::pos2(inner_right, brush_rect.bottom() - 1.0),
            ),
            0.0,
            egui::Color32::from_rgba_unmultiplied(8, 10, 15, 110),
        );
        painter.line_segment(
            [
                egui::pos2(rx, brush_rect.top() + 2.0),
                egui::pos2(rx, brush_rect.bottom() - 2.0),
            ],
            egui::Stroke::new(1.0_f32, theme::BORDER),
        );
    }

    if continue_tick <= total {
        let cx = (inner_left + continue_tick as f32 * ppt).clamp(inner_left, inner_right);
        painter.line_segment(
            [
                egui::pos2(cx, brush_rect.top() + 2.0),
                egui::pos2(cx, brush_rect.bottom() - 2.0),
            ],
            egui::Stroke::new(1.5_f32, theme::ACCENT_CONT),
        );
    }
    if let Some((pt, color)) = playhead {
        let px = inner_left + pt.min(total) as f32 * ppt;
        painter.line_segment(
            [
                egui::pos2(px, brush_rect.top() + 2.0),
                egui::pos2(px, brush_rect.bottom() - 2.0),
            ],
            egui::Stroke::new(1.5_f32, color),
        );
    }

    let wx0 = inner_left + view.start as f32 * ppt;
    let wx1 = inner_left + view.end as f32 * ppt;
    let min_thumb = 18.0_f32.min(inner_w);
    let (vx0, vx1) = if wx1 - wx0 < min_thumb {
        let mid = 0.5 * (wx0 + wx1);
        let half = 0.5 * min_thumb;
        let lo = (mid - half).clamp(inner_left, (inner_right - min_thumb).max(inner_left));
        (lo, (lo + min_thumb).min(inner_right))
    } else {
        (wx0, wx1)
    };
    let top = brush_rect.top() + 1.0;
    let bot = brush_rect.bottom() - 1.0;

    let win_rect = egui::Rect::from_min_max(egui::pos2(vx0, top), egui::pos2(vx1, bot));
    painter.rect(
        win_rect,
        3.0,
        theme::ACCENT_GOLD.gamma_multiply(0.14),
        egui::Stroke::new(1.0_f32, theme::ACCENT_GOLD),
    );

    let hw = 7.0_f32.min(((vx1 - vx0) / 3.0).max(2.0));
    let lh = egui::Rect::from_min_max(egui::pos2(vx0 - 1.0, top), egui::pos2(vx0 + hw, bot));
    let rh = egui::Rect::from_min_max(egui::pos2(vx1 - hw, top), egui::pos2(vx1 + 1.0, bot));
    painter.rect_filled(lh, 2.0, theme::ACCENT_GOLD);
    painter.rect_filled(rh, 2.0, theme::ACCENT_GOLD);

    let id = ui.id().with("timeline_brush");
    let body = egui::Rect::from_min_max(egui::pos2(vx0 + hw, top), egui::pos2(vx1 - hw, bot));
    let body_resp = ui
        .interact(body, id.with("body"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if body_resp.dragged() {
        let dt = (body_resp.drag_delta().x / ppt).round() as i64;
        if dt != 0 {
            view.pan(dt, total);
        }
    }
    let l_resp = ui
        .interact(lh, id.with("lh"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if l_resp.dragged() {
        if let Some(p) = l_resp.interact_pointer_pos() {
            let t = ((p.x - inner_left) / ppt).round() as i32;
            view.start = brush_start(t, view.end);
            view.chosen = true;
        }
    }
    let r_resp = ui
        .interact(rh, id.with("rh"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if r_resp.dragged() {
        if let Some(p) = r_resp.interact_pointer_pos() {
            let t = ((p.x - inner_left) / ppt).round() as i32;
            view.end = brush_end(t, view.start, total);
            view.chosen = true;
        }
    }
}

fn paint_runs(
    painter: &egui::Painter,
    runs: &[InputEvent],
    bit: u8,
    color: egui::Color32,
    lane: egui::Rect,
    win_start: u32,
    win_end: u32,
) {
    let span = (win_end.saturating_sub(win_start)).max(1) as f32;
    let x = |t: u32| lane.left() + (t - win_start) as f32 / span * lane.width();
    let mut pending: Option<(f32, f32)> = None;
    for run in runs.iter().filter(|r| r.bit == bit) {
        let (start, end) = (run.start.max(win_start), run.end.min(win_end));
        if start < end {
            let sx = x(start);
            let ex = sx + (x(end) - sx).max(1.5);
            match pending {
                Some((ps, pe)) if sx <= pe + 0.5 => {
                    pending = Some((ps, pe.max(ex)));
                }
                Some((ps, pe)) => {
                    painter.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(ps, lane.top()),
                            egui::pos2(pe, lane.bottom()),
                        ),
                        1.5,
                        color,
                    );
                    pending = Some((sx, ex));
                }
                None => pending = Some((sx, ex)),
            }
        }
    }
    if let Some((ps, pe)) = pending {
        painter.rect_filled(
            egui::Rect::from_min_max(egui::pos2(ps, lane.top()), egui::pos2(pe, lane.bottom())),
            1.5,
            color,
        );
    }
}

fn auto_scroll_position(
    pos: usize,
    current_scroll: usize,
    ticks_visible: usize,
    max_scroll: usize,
) -> usize {
    let scroll_end = current_scroll + ticks_visible;
    let margin = ticks_visible * 4 / 5;
    if pos >= scroll_end || pos < current_scroll || pos > current_scroll + margin {
        pos.saturating_sub(margin).min(max_scroll)
    } else {
        current_scroll
    }
}

fn active_timeline_tick(
    state: &TasSharedState,
    aligned_bases: Option<(u32, u32)>,
) -> Option<(usize, TasMode)> {
    let total = state.recorded_count as usize;
    if total == 0 {
        return None;
    }
    let mode = state.mode_enum();
    match mode {
        TasMode::Play => {
            let tick = crate::panels::status::recorded_playback_tick(state, aligned_bases) as usize;
            Some((tick.min(total - 1), mode))
        }
        TasMode::Rec => Some((total - 1, mode)),
        TasMode::Off => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tas_shared::{zeroed_boxed, TasMode};

    #[test]
    fn a_typed_start_applies_once_on_enter() {
        let ctx = egui::Context::default();
        let earlier = InputEvent {
            bit: 0x02,
            start: 100,
            end: 200,
        };
        let block = InputEvent {
            bit: 0x02,
            start: 11561,
            end: 11601,
        };
        let mut edit = TimelineEdit {
            selected: Some(block),
            work: vec![earlier, block],
            ..Default::default()
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut frame = |events: Vec<egui::Event>| {
            let mut outcome = TimelineOutcome::default();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut from = 0;
                    edit_controls(ui, &mut edit, 20_000, 0, &mut from, &mut outcome);
                });
            });
            outcome
        };
        frame(vec![]);
        let mut typing = vec![key(egui::Key::Tab)];
        typing.extend(std::iter::repeat_with(|| key(egui::Key::Backspace)).take(8));
        for c in ["1", "1", "5", "0", "0"] {
            typing.push(egui::Event::Text(c.into()));
        }
        for event in typing {
            let outcome = frame(vec![event]);
            assert!(outcome.events.is_none(), "applied before Enter");
        }
        let outcome = frame(vec![key(egui::Key::Enter)]);
        let moved = InputEvent {
            start: 11500,
            ..block
        };
        assert_eq!(outcome.events, Some(vec![earlier, moved]));
        assert!(outcome.commit_undo);
        assert_eq!(edit.selected, Some(moved));
    }

    #[test]
    fn brush_handles_survive_a_recording_shorter_than_the_min_window() {
        let total = 40;
        for t in [-10, 0, 20, 40, 100] {
            assert_eq!(brush_start(t, total), 0);
            assert_eq!(brush_end(t, 0, total), total);
        }
        assert_eq!(brush_start(500, 1000), 500);
        assert_eq!(brush_start(990, 1000), 940);
        assert_eq!(brush_end(10, 100, 1000), 160);
        assert_eq!(brush_end(2000, 100, 1000), 1000);
    }

    #[test]
    fn edit_labels_use_readable_text() {
        let orig = InputEvent {
            bit: 1,
            start: 20,
            end: 60,
        };
        let now = InputEvent {
            bit: 1,
            start: 25,
            end: 65,
        };
        assert_eq!(
            edit_action_label(DragMode::Move, orig, now),
            "Moved L 20 to 25t"
        );
        assert_eq!(
            edit_action_label(DragMode::Start, orig, now),
            "Set L start 20 to 25t"
        );
        assert_eq!(
            edit_action_label(DragMode::End, orig, now),
            "Set L end 60 to 65t"
        );
    }

    #[test]
    fn drag_reverses_without_sticking_after_clamping() {
        let drag = BlockDrag {
            idx: 0,
            mode: DragMode::Move,
            orig: InputEvent {
                bit: 1,
                start: 20,
                end: 60,
            },
            pointer_start_x: 100.0,
        };
        assert_eq!(dragged_event(&drag, -100.0, 1.0, 100).start, 0);
        assert_eq!(dragged_event(&drag, 100.0, 1.0, 100), drag.orig);
        assert_eq!(dragged_event(&drag, 300.0, 1.0, 100).end, 100);
    }

    struct Harness {
        ctx: egui::Context,
        state: Box<TasSharedState>,
        view: TimelineView,
        edit: TimelineEdit,
        from: u32,
    }

    impl Harness {
        fn new() -> Self {
            let mut state = zeroed_boxed();
            state.recorded_count = 100;
            state.input_log[20..60].fill(1);
            Self {
                ctx: egui::Context::default(),
                state,
                view: TimelineView::chosen(0, 100),
                edit: TimelineEdit::default(),
                from: 0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> (TimelineOutcome, egui::FullOutput) {
            let Self {
                ctx,
                state,
                view,
                edit,
                from,
            } = self;
            let mut result = TimelineOutcome::default();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = show(ui, state, None, view, from, edit, &TimelineProps::default());
                    });
                },
            );
            (result, output)
        }

        fn left_block(&mut self) -> egui::Rect {
            self.frame(vec![]);
            let (_, output) = self.frame(vec![]);
            let want_h = ROW_HEIGHT - 2.0 * BLOCK_INSET;
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Rect(r)
                        if r.fill == ROW_COLORS[0].1 && (r.rect.height() - want_h).abs() < 0.1 =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("rendered LEFT block")
        }

        fn click(&mut self, pos: egui::Pos2) -> (bool, u32) {
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            let (a, _) = self.frame(vec![button(pos, true)]);
            let (b, _) = self.frame(vec![button(pos, false)]);
            let from = self.from;
            self.frame(vec![]);
            (a.continue_changed || b.continue_changed, from)
        }
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn block_drag_tracks_total_pointer_motion_and_release() {
        for mode in [DragMode::Start, DragMode::End, DragMode::Move] {
            for steps in [1, 40] {
                let mut h = Harness::new();
                let block = h.left_block();
                let mut frame = |events| {
                    let (result, _) = h.frame(events);
                    if let Some(events) = &result.events {
                        super::super::input_script::apply_events_to_log(
                            &mut h.state.input_log,
                            100,
                            events,
                        );
                    }
                    result
                };
                let pxpt = block.width() / 40.0;
                let x = match mode {
                    DragMode::Start => block.left() + 2.0,
                    DragMode::End => block.right() - 2.0,
                    DragMode::Move => block.center().x,
                };
                let press = egui::pos2(x, block.center().y);
                frame(vec![egui::Event::PointerMoved(press)]);
                assert!(!frame(vec![button(press, true)]).continue_changed);
                for step in 1..=steps {
                    let pos = press + egui::vec2(20.0 * step as f32 / steps as f32, 0.0);
                    let moved = frame(vec![egui::Event::PointerMoved(pos)]);
                    assert!(!moved.commit_undo);
                    assert!(!moved.continue_changed, "a block edit must not move CONT");
                }
                let end = press + egui::vec2(25.0, 0.0);
                let result = frame(vec![egui::Event::PointerMoved(end), button(end, false)]);
                assert!(result.commit_undo, "release must commit exactly once");
                assert!(
                    !result.continue_changed,
                    "releasing a block edit must not move CONT"
                );
                let expected = dragged_event(
                    &BlockDrag {
                        idx: 0,
                        mode,
                        orig: InputEvent {
                            bit: 1,
                            start: 20,
                            end: 60,
                        },
                        pointer_start_x: x,
                    },
                    end.x,
                    pxpt,
                    100,
                );
                assert_eq!(result.events.unwrap(), vec![expected]);
                assert!(!frame(vec![]).commit_undo);
            }
        }
    }

    #[test]
    fn cont_line_moves_only_on_open_lane_space() {
        let mut h = Harness::new();
        let block = h.left_block();
        for pos in [
            block.center(),
            egui::pos2(block.left() + 1.0, block.center().y),
            egui::pos2(block.right() - 1.0, block.center().y),
            egui::pos2(block.right() + 2.0, block.center().y),
        ] {
            assert_eq!(
                h.click(pos),
                (false, 0),
                "click at {pos:?} on a block moved CONT"
            );
        }
        let grab = egui::pos2(block.right() + 2.0, block.center().y);
        h.frame(vec![egui::Event::PointerMoved(grab)]);
        let mut moved_cont = h.frame(vec![button(grab, true)]).0.continue_changed;
        for dx in [5.0, 10.0, 20.0] {
            moved_cont |= h
                .frame(vec![egui::Event::PointerMoved(grab + egui::vec2(dx, 0.0))])
                .0
                .continue_changed;
        }
        let release = grab + egui::vec2(20.0, 0.0);
        moved_cont |= h.frame(vec![button(release, false)]).0.continue_changed;
        assert!(
            !moved_cont,
            "a drag started at a block edge moved CONT to {}",
            h.from
        );
        h.frame(vec![]);
        let right_lane = egui::pos2(block.center().x, block.center().y + ROW_HEIGHT);
        let (changed, at) = h.click(right_lane);
        assert!(
            changed && at > 20 && at < 60,
            "open-space click must move CONT (got {at})"
        );
        let past_block = egui::pos2(block.right() + 60.0, block.center().y);
        let (changed, at) = h.click(past_block);
        assert!(
            changed && at > 60,
            "open-space click must move CONT (got {at})"
        );
    }

    #[test]
    fn game_timer_time_is_relative_to_start_line() {
        assert_eq!(format_game_time(250, 300), "-0:00.50");
        assert_eq!(format_game_time(300, 300), "0:00.00");
        assert_eq!(format_game_time(6_423, 300), "1:01.23");
    }

    #[test]
    fn game_timer_uses_the_take_track() {
        for live_level in [u32::MAX, 6] {
            let mut state = zeroed_boxed();
            state.level_id = live_level;
            state.recorded_count = 3;
            state.rec_coords[0] = [519.2, -1401.6, 53.6];
            state.rec_coords[1] = [519.2, -1401.1, 99.0];
            state.rec_coords[2] = [519.2, -1400.6, 100.0];

            assert_eq!(
                game_timer_anchor(&state, Some("FE")),
                2,
                "live {live_level}"
            );
        }
    }

    #[test]
    fn auto_scroll_follows_the_position() {
        for (pos, scroll, visible, max, want) in [
            (50, 0, 100, 1000, 0),
            (150, 0, 100, 1000, 70),
            (10, 200, 100, 1000, 0),
            (85, 0, 100, 1000, 5),
            (900, 0, 100, 50, 50),
        ] {
            assert_eq!(
                auto_scroll_position(pos, scroll, visible, max),
                want,
                "pos {pos} scroll {scroll}"
            );
        }
    }

    #[test]
    fn default_view_starts_at_one_minute_until_the_user_zooms() {
        let mut v = TimelineView::default();
        v.clamp(10);
        assert_eq!((v.start, v.end), (0, DEFAULT_WINDOW));
        v.clamp(3000);
        assert_eq!((v.start, v.end), (0, DEFAULT_WINDOW));
        v.clamp(10_000);
        assert_eq!((v.start, v.end), (0, DEFAULT_WINDOW));

        v.zoom_at(500.0, 0.5, 10_000);
        let zoomed = v;
        v.clamp(20_000);
        assert_eq!(v, zoomed, "a chosen zoom stays as the recording grows");

        v.clamp(20);
        assert_eq!(
            (v.start, v.end),
            (0, DEFAULT_WINDOW),
            "a new, shorter recording resets to the 1:00 default window"
        );
    }

    #[test]
    fn view_clamp_enforces_min_window() {
        let mut v = TimelineView::chosen(100, 110);
        v.clamp(1000);
        assert!(v.span() >= MIN_WINDOW);
    }

    #[test]
    fn view_zoom_at_keeps_cursor_and_clamps() {
        let mut v = TimelineView::chosen(0, 1000);
        v.zoom_at(500.0, 0.5, 1000);
        assert!(v.span() < 1000);
        assert!(v.start < 500 && v.end > 500);
        v.zoom_at(500.0, 100.0, 1000);
        assert_eq!(v, TimelineView::chosen(0, 1000));
    }

    #[test]
    fn view_zoom_center_shrinks_and_grows() {
        let mut v = TimelineView::chosen(100, 1100);
        v.zoom_center(0.8, None);
        assert!(v.span() < 1000);
        let mut v2 = TimelineView::chosen(100, 1100);
        v2.zoom_center(1.25, None);
        assert!(v2.span() > 1000);
        let mut v3 = TimelineView::chosen(100, 900);
        v3.zoom_center(2.0, Some(1000));
        assert_eq!(v3, TimelineView::chosen(0, 1000));
    }

    #[test]
    fn view_pan_preserves_span_and_clamps() {
        let mut v = TimelineView::chosen(100, 200);
        v.pan(-1000, 1000);
        assert_eq!(v, TimelineView::chosen(0, 100));
        v.pan(100000, 1000);
        assert_eq!(v, TimelineView::chosen(900, 1000));
    }

    #[test]
    fn active_tick_follows_the_mode() {
        for (mode, recorded, playback, want) in [
            (TasMode::Rec, 42, 0, Some((41, TasMode::Rec))),
            (TasMode::Play, 100, 37, Some((37, TasMode::Play))),
            (TasMode::Off, 20, 7, None),
        ] {
            let mut state = zeroed_boxed();
            state.mode = mode as u32;
            state.recorded_count = recorded;
            state.playback_pos = playback;
            assert_eq!(active_timeline_tick(&state, None), want, "{mode:?}");
        }
    }

    #[test]
    fn delete_and_escape_keys_act_on_selected_block() {
        let ctx = egui::Context::default();
        let block = InputEvent {
            bit: 0x01,
            start: 10,
            end: 30,
        };
        let key_ev = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };

        let mut edit = TimelineEdit {
            selected: Some(block),
            work: vec![block],
            ..Default::default()
        };
        let mut outcome = TimelineOutcome::default();
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_ev(egui::Key::Escape)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut from = 0;
                    edit_controls(ui, &mut edit, 100, 0, &mut from, &mut outcome);
                });
            },
        );
        assert_eq!(edit.selected, None);
        assert!(outcome.events.is_none());

        edit.selected = Some(block);
        let mut outcome = TimelineOutcome::default();
        let _ = ctx.run(
            egui::RawInput {
                events: vec![key_ev(egui::Key::Delete)],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut from = 0;
                    edit_controls(ui, &mut edit, 100, 0, &mut from, &mut outcome);
                });
            },
        );
        assert_eq!(edit.selected, None);
        assert_eq!(outcome.events, Some(vec![]));
        assert!(outcome.commit_undo);
    }

    #[test]
    fn middle_drag_pans_without_moving_blocks_or_cont() {
        let mut h = Harness::new();
        h.state.recorded_count = 1000;
        h.state.input_log[200..400].fill(1);
        h.view = TimelineView::chosen(100, 600);
        let block = h.left_block();
        let mid_button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let start = block.center();
        let end = start + egui::vec2(60.0, 0.0);
        h.frame(vec![egui::Event::PointerMoved(start)]);
        let (a, _) = h.frame(vec![mid_button(start, true)]);
        let (b, _) = h.frame(vec![egui::Event::PointerMoved(end)]);
        let (c, _) = h.frame(vec![mid_button(end, false)]);
        assert!(!a.continue_changed && !b.continue_changed && !c.continue_changed);
        assert!(a.events.is_none() && b.events.is_none() && c.events.is_none());
        assert_eq!(h.from, 0);
        assert!(h.view.start < 100, "middle drag should pan left");
    }

    #[test]
    fn wheel_zoom_consumes_scroll_and_respects_clip_rect() {
        let ctx = egui::Context::default();
        let mut state = zeroed_boxed();
        state.recorded_count = 1000;
        state.input_log[100..300].fill(1);
        let mut view = TimelineView::chosen(0, 1000);
        let mut edit = TimelineEdit::default();
        let mut from = 0;
        let mut run = |events: Vec<egui::Event>| -> (f32, u32) {
            let mut scroll_y = 0.0;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 260.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::bottom("bottom_panel")
                        .exact_height(140.0)
                        .show(ctx, |ui| {
                            ui.label("Log");
                        });
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let out =
                            egui::ScrollArea::vertical()
                                .id_salt("wrap_scroll")
                                .show(ui, |ui| {
                                    let _ = show(
                                        ui,
                                        &state,
                                        None,
                                        &mut view,
                                        &mut from,
                                        &mut edit,
                                        &TimelineProps::default(),
                                    );
                                    ui.add_space(400.0);
                                });
                        scroll_y = out.state.offset.y;
                    });
                },
            );
            (scroll_y, view.span())
        };
        run(vec![]);

        let over_bottom = egui::pos2(300.0, 200.0);
        let (_, span_bottom) = run(vec![
            egui::Event::PointerMoved(over_bottom),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 40.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert_eq!(
            span_bottom, 1000,
            "wheel over bottom Log panel must not zoom clipped timeline"
        );

        let over_timeline = egui::pos2(300.0, 80.0);
        let (offset_y, span_out) = run(vec![
            egui::Event::PointerMoved(over_timeline),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert!(offset_y.abs() < 0.01, "zooming must not scroll parent page");
        assert!(span_out <= 1000);
        let (offset_y, span_in) = run(vec![
            egui::Event::PointerMoved(over_timeline),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 40.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert!(span_in < 1000, "wheel over visible timeline must zoom");
        assert!(
            offset_y.abs() < 0.01,
            "zooming over timeline must not scroll wrapping ScrollArea (got {offset_y})"
        );
    }

    #[test]
    fn end_of_take_cont_marker_has_no_post_splice_shading() {
        let mut h = Harness::new();
        h.from = h.state.recorded_count;
        h.frame(vec![]);
        let (_, output) = h.frame(vec![]);
        let shade = egui::Color32::from_rgba_unmultiplied(76, 141, 246, 13);
        let shaded = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::epaint::Shape::Rect(r) if r.fill == shade));
        assert!(
            !shaded,
            "continue_from == recorded_count must not shade the last tick as post-splice"
        );
        let cont_badge = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::epaint::Shape::Text(t) if t.galley.text() == "CONT"));
        assert!(
            cont_badge,
            "continue_from == recorded_count must still show CONT badge"
        );
    }

    #[test]
    fn ruler_drag_scrubs_cont_even_over_dense_blocks() {
        let mut h = Harness::new();
        let block = h.left_block();
        let ruler_y = block.top() - BLOCK_INSET - RULER_HEIGHT * 0.5;
        let press = egui::pos2(block.center().x, ruler_y);
        let drag_to = egui::pos2(block.right() + 40.0, ruler_y);
        h.frame(vec![egui::Event::PointerMoved(press)]);
        let (a, _) = h.frame(vec![button(press, true)]);
        let (b, _) = h.frame(vec![egui::Event::PointerMoved(drag_to)]);
        let (c, _) = h.frame(vec![button(drag_to, false)]);
        assert!(
            a.continue_changed || b.continue_changed || c.continue_changed,
            "dragging the top ruler must update CONT"
        );
        assert!(
            h.from > 60,
            "dragging ruler past the block right edge must move CONT past 60 (got {})",
            h.from
        );
    }

    #[test]
    fn ruler_release_commits_final_position_and_same_frame_click_signals_sync() {
        let mut h = Harness::new();
        let block = h.left_block();
        let ruler_y = block.top() - BLOCK_INSET - RULER_HEIGHT * 0.5;
        let press = egui::pos2(block.center().x, ruler_y);
        let mid = egui::pos2(block.right() + 20.0, ruler_y);
        let release = egui::pos2(block.right() + 120.0, ruler_y);
        h.frame(vec![egui::Event::PointerMoved(press)]);
        h.frame(vec![button(press, true)]);
        h.frame(vec![egui::Event::PointerMoved(mid)]);
        let mid_from = h.from;
        let (rel_out, _) = h.frame(vec![
            egui::Event::PointerMoved(release),
            button(release, false),
        ]);
        assert!(rel_out.continue_changed);
        assert!(
            h.from > mid_from,
            "moving on release frame must advance CONT past {mid_from} (got {})",
            h.from
        );

        let before = h.from;
        let (changed, after) = h.click(release);
        assert!(
            changed && after == before,
            "clicking ruler at existing CONT frame must still signal continue_changed to clear invalid From text"
        );
    }

    #[test]
    fn active_tick_uses_gate_aligned_playback_position() {
        let mut state = zeroed_boxed();
        state.mode = TasMode::Play as u32;
        state.recorded_count = 1000;
        state.gate_align_rec = 300;
        state.gate_index = 330;
        state.playback_pos = 520;
        assert_eq!(
            active_timeline_tick(&state, None),
            Some((490, TasMode::Play))
        );
    }

    #[test]
    fn edit_work_resyncs_after_dropped_edit() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let before = h.edit.work.clone();
        assert!(!before.is_empty());
        h.edit.work.push(InputEvent {
            bit: input_bits::RIGHT,
            start: 10,
            end: 20,
        });
        assert_ne!(h.edit.work, before);
        h.frame(vec![]);
        assert_eq!(h.edit.work, before);
    }

    #[test]
    fn clamp_does_not_strand_viewport_past_end_of_shorter_take() {
        let mut view = TimelineView::chosen(4000, 4500);
        view.clamp(10_000);
        assert_eq!((view.start, view.end), (4000, 4500));
        view.clamp(1_000);
        assert!(
            view.start < 1_000,
            "viewport [{}, {}] stranded past shorter take length 1000",
            view.start,
            view.end
        );
    }

    #[test]
    fn stationary_ruler_drag_does_not_spin_repaint() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let block = h.left_block();
        let ruler_y = block.top() - RULER_HEIGHT * 0.5;
        let press = egui::pos2(block.center().x, ruler_y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let run_at = |h: &mut Harness, time: f64, events: Vec<egui::Event>| {
            let mut result = TimelineOutcome::default();
            let output = h.ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = show(
                            ui,
                            &h.state,
                            None,
                            &mut h.view,
                            &mut h.from,
                            &mut h.edit,
                            &TimelineProps::default(),
                        );
                    });
                },
            );
            (result, output)
        };
        run_at(
            &mut h,
            1.0,
            vec![egui::Event::PointerMoved(press), button(press, true)],
        );
        let (first_drag, _) = run_at(&mut h, 2.0, vec![]);
        assert!(first_drag.continue_changed && h.from > 0);
        for step in 3..=5 {
            let (out, _) = run_at(&mut h, step as f64, vec![]);
            assert!(
                !out.continue_changed,
                "stationary hold on ruler must not mark continue_changed every frame"
            );
        }
        let (hold_out, hold_full) = run_at(&mut h, 6.0, vec![]);
        assert!(
            !hold_out.continue_changed,
            "stationary hold on ruler must not mark continue_changed every frame"
        );
        let repaint_delay = hold_full
            .viewport_output
            .values()
            .next()
            .map(|v| v.repaint_delay)
            .unwrap_or(std::time::Duration::MAX);
        assert!(
            repaint_delay > std::time::Duration::ZERO,
            "stationary hold on ruler must not request an immediate repaint loop (got {repaint_delay:?})"
        );
    }
}

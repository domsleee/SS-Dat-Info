use eframe::egui;
use tas_shared::{TasMode, TasSharedState};

use crate::drift_scan::DriftTracker;
use crate::panels::timeline::TimelineView;
use crate::panels::{config, history, input_script, log_panel, status, timeline, transport};
use crate::theme;
use crate::ui_log::UiLog;
use crate::{editor, script_watch, TasApp};

struct TimerAnchorCache {
    count: u32,
    level: Option<String>,
    from_start_line: bool,
    prefix_len: usize,
    prefix_crc: u32,
    anchor: u32,
}

fn coords_prefix_crc(coords: &[[f32; 3]], len: usize) -> u32 {
    let n = len.min(coords.len());
    if n == 0 {
        return 0;
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(
            coords.as_ptr() as *const u8,
            n * std::mem::size_of::<[f32; 3]>(),
        )
    };
    crc32fast::hash(bytes)
}

pub(crate) struct View {
    pub(crate) timeline: TimelineView,
    pub(crate) continue_from_frame: u32,
    pub(crate) continue_from_text: String,
    pub(crate) drift: DriftView,
    pub(crate) prev_global_keys: [bool; 5],
    pub(crate) show_shortcuts: bool,
    pub(crate) timeline_hovered: bool,
    pub(crate) timeline_scroll_lock_until: f64,
    timer_anchor_cache: Option<TimerAnchorCache>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            timeline: TimelineView::default(),
            continue_from_frame: 0,
            continue_from_text: "0".to_string(),
            drift: DriftView::default(),
            prev_global_keys: [false; 5],
            show_shortcuts: false,
            timeline_hovered: false,
            timeline_scroll_lock_until: 0.0,
            timer_anchor_cache: None,
        }
    }
}

impl View {
    pub(crate) fn stage_continue_frame(&mut self, frame: u32) {
        self.continue_from_frame = frame;
        self.continue_from_text = frame.to_string();
    }
}

#[derive(Default)]
pub(crate) struct DriftView {
    pub(crate) tracker: DriftTracker,
    last_logged_level: u8,
    post_play_banner: Option<(u32, status::DriftBannerInfo)>,
    dismissed: Option<(u32, u8)>,
}

fn banner_severity(info: &status::DriftBannerInfo) -> u8 {
    if info.splice != 0 {
        3
    } else if info.dx.max(info.dz) >= 1.0 {
        2
    } else {
        1
    }
}

impl DriftView {
    pub(crate) fn latch_pre_adoption_splice(
        &mut self,
        state: &TasSharedState,
        splice: usize,
        log: &mut UiLog,
    ) {
        if self.tracker.latch_splice_verdict(state, splice) {
            log.push(format!(
                "CONT splice {splice}: X={:.9} Z={:.9}",
                self.tracker.splice_dx, self.tracker.splice_dz
            ));
        }
    }

    pub(crate) fn scan(&mut self, state: &TasSharedState, trajectory_limit: u32, log: &mut UiLog) {
        let previous = (
            self.tracker.max_dx,
            self.tracker.max_dz,
            self.tracker.splice_tick,
        );
        let (count, reset) = self.tracker.scan_up_to(state, trajectory_limit);
        if reset {
            self.last_logged_level = 0;
            if self
                .post_play_banner
                .as_ref()
                .is_some_and(|(gen, _)| *gen != state.arm_generation)
            {
                self.post_play_banner = None;
            }
            if self
                .dismissed
                .is_some_and(|(gen, _)| gen != state.arm_generation)
            {
                self.dismissed = None;
            }
        }

        let max_drift = self.tracker.max_drift();
        let new_level = if max_drift >= 5.0 {
            3
        } else if max_drift >= 1.0 {
            2
        } else if max_drift > 0.0 {
            1
        } else {
            0
        };
        let is_post_play_off = state.mode == TasMode::Off as u32
            && state.continue_from_frame == 0
            && self.tracker.seen_plain_play_for(state.arm_generation);
        if (state.mode == TasMode::Play as u32 || is_post_play_off)
            && new_level > self.last_logged_level
        {
            log.push(format!(
                "{} first at tick {}: max X={:.9} Z={:.9} (was X={:.9} Z={:.9})",
                if state.continue_from_frame != 0 {
                    "CONT prefix difference"
                } else {
                    "DRIFT"
                },
                self.tracker.first_drift_tick.unwrap_or(count),
                self.tracker.max_dx,
                self.tracker.max_dz,
                if reset { 0.0 } else { previous.0 },
                if reset { 0.0 } else { previous.1 },
            ));
            self.last_logged_level = new_level;
        }
        if (state.mode == TasMode::Play as u32 || state.mode == TasMode::Rec as u32)
            && (reset || previous.2.is_none())
        {
            if let Some(tick) = self.tracker.splice_tick {
                log.push(format!(
                    "CONT splice {tick}: X={:.9} Z={:.9}",
                    self.tracker.splice_dx, self.tracker.splice_dz
                ));
            }
        }
        let plain_play_drifted = (state.mode == TasMode::Play as u32
            && state.continue_from_frame == 0
            && self.tracker.banner_visible(state))
            || (is_post_play_off
                && self.tracker.first_drift_tick.is_some()
                && self.tracker.max_drift() > 0.0);
        if plain_play_drifted {
            self.post_play_banner = Some((
                state.arm_generation,
                status::DriftBannerInfo {
                    dx: self.tracker.max_dx,
                    dz: self.tracker.max_dz,
                    splice: 0,
                    first_tick: self.tracker.first_drift_tick,
                },
            ));
        }
    }

    pub(crate) fn banner_info(&self, state: &TasSharedState) -> Option<status::DriftBannerInfo> {
        let info = if self.tracker.banner_visible(state) {
            let (dx, dz, splice) = self.tracker.verdict(state);
            Some(status::DriftBannerInfo {
                dx,
                dz,
                splice,
                first_tick: self.tracker.first_drift_tick,
            })
        } else if state.mode == TasMode::Off as u32 {
            self.post_play_banner.as_ref().and_then(|(gen, info)| {
                (*gen == state.arm_generation).then_some(status::DriftBannerInfo {
                    dx: info.dx,
                    dz: info.dz,
                    splice: info.splice,
                    first_tick: info.first_tick,
                })
            })
        } else {
            None
        }?;
        if let Some((gen, dismissed_sev)) = self.dismissed {
            if gen == state.arm_generation && banner_severity(&info) <= dismissed_sev {
                return None;
            }
        }
        Some(info)
    }

    pub(crate) fn dismiss(&mut self, arm_generation: u32, info: &status::DriftBannerInfo) {
        let sev = banner_severity(info);
        self.dismissed = Some((arm_generation, sev));
        if info.splice == 0 {
            self.post_play_banner = None;
        }
    }
}

fn panel_frame(margin: egui::Margin) -> egui::Frame {
    egui::Frame::none()
        .fill(theme::BG_PANEL)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .inner_margin(margin)
}

impl TasApp {
    fn current_timeline_level(&self) -> Option<String> {
        self.take
            .level(self.conn.shared.as_ref().map(|s| s.state()))
            .or_else(|| {
                self.history
                    .list
                    .current_index()
                    .and_then(|i| self.history.list.entries().get(i))
                    .and_then(|entry| entry.level.clone())
            })
            .or_else(|| self.conn.last_resolved_level.clone())
    }

    pub(crate) fn current_timer_anchor(&self) -> u32 {
        let timeline_level = self.current_timeline_level();
        self.conn.shared.as_ref().map_or(0, |s| {
            timeline::game_timer_anchor(s.state(), timeline_level.as_deref())
        })
    }

    pub(crate) fn cached_timer_anchor(&mut self, timeline_level: Option<&str>) -> u32 {
        let Some(shared) = self.conn.shared.as_ref() else {
            return 0;
        };
        let state = shared.state();
        let count = state.recorded_count;
        if count == 0 {
            self.view.timer_anchor_cache = None;
            return 0;
        }
        let effective_level = timeline_level.or_else(|| crate::level::resolved_level_code(state));
        let n = (count as usize).min(state.rec_coords.len());
        if let Some(ref cached) = self.view.timer_anchor_cache {
            if cached.level.as_deref() == effective_level {
                let prefix_matches = if cached.from_start_line {
                    n >= cached.prefix_len
                        && coords_prefix_crc(&state.rec_coords, cached.prefix_len)
                            == cached.prefix_crc
                } else {
                    cached.count == count
                        && coords_prefix_crc(&state.rec_coords, cached.prefix_len)
                            == cached.prefix_crc
                };
                if prefix_matches {
                    return cached.anchor;
                }
            }
        }
        let (anchor, from_start_line, prefix_len) = if let Some(t) =
            crate::start_line::start_cross_tick(&state.rec_coords, count, effective_level)
        {
            (t, true, (t as usize + 1).min(n))
        } else {
            let a = tas_shared::align::detect_first_moving(&state.rec_coords, count).unwrap_or(0);
            (a, false, n)
        };
        self.view.timer_anchor_cache = Some(TimerAnchorCache {
            count,
            level: effective_level.map(str::to_owned),
            from_start_line,
            prefix_len,
            prefix_crc: coords_prefix_crc(&state.rec_coords, prefix_len),
            anchor,
        });
        anchor
    }

    fn is_compact_viewport(&self, ctx: &egui::Context) -> bool {
        self.settings.compact_layout || ctx.screen_rect().width() < 960.0
    }

    pub(crate) fn show_game_exit_banner(&mut self, ctx: &egui::Context) {
        let Some(banner) = self.conn.game_exit_banner.clone() else {
            return;
        };
        egui::TopBottomPanel::top("game_exit_banner")
            .frame(
                egui::Frame::none()
                    .fill(theme::CHIP_RED_BG)
                    .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_ERR))
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::CHIP_RED_FG, banner);
                    if ui.button("Dismiss").clicked() {
                        self.conn.game_exit_banner = None;
                    }
                });
            });
    }

    pub(crate) fn show_menu_bar(&mut self, ctx: &egui::Context) {
        let connected = self.conn.shared.is_some();
        let in_game = self.arming_allowed();
        let wide_enough = ctx.screen_rect().width() >= 760.0;
        let (level_text, live_physics, live_rider) = match self.conn.shared.as_ref() {
            Some(shared) => {
                let state = shared.state();
                let level = if !in_game {
                    if state.game_in_game != 0 {
                        Some(("Paused / Menu".to_string(), false))
                    } else {
                        Some(("In Menu".to_string(), false))
                    }
                } else if let Some(id) = tas_shared::resolved_level_id(state) {
                    status::level_name_from_id(id).map(|name| (name.to_string(), true))
                } else {
                    Some(("Resolving…".to_string(), false))
                };
                let live_physics =
                    tas_shared::physics_mode_label(state.renderer_id, state.fpu_control_word);
                let (rider_character, rider_stance) = tas_shared::rider_pair(state);
                let live_rider = tas_shared::rider_label(rider_character, rider_stance);
                (level, live_physics, live_rider)
            }
            None => (None, None, None),
        };
        let loaded_physics = self.take.identity.physics.clone();
        let loaded_rider = self.take.identity.rider.clone();

        egui::TopBottomPanel::top("menu_bar")
            .frame(panel_frame(egui::Margin::symmetric(10.0, 5.0)))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        let can_save = self
                            .conn
                            .shared
                            .as_ref()
                            .is_some_and(|s| s.recorded_count_volatile() > 0);
                        if ui
                            .add_enabled(can_save, egui::Button::new("Save Recording...  Ctrl+S"))
                            .clicked()
                        {
                            ui.close_menu();
                            self.save_recording_flow();
                        }
                        if ui
                            .add_enabled(connected, egui::Button::new("Load Recording...  Ctrl+O"))
                            .clicked()
                        {
                            ui.close_menu();
                            self.load_recording_flow();
                        }
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Settings")
                                .small()
                                .color(theme::TEXT_MUTED),
                        );
                        ui.horizontal(|ui| {
                            ui.label("CONT catch-up");
                            ui.add(
                                egui::DragValue::new(&mut self.settings.cont_catchup_speed)
                                    .range(1.0..=256.0)
                                    .prefix("\u{00D7}")
                                    .speed(2.0),
                            )
                            .on_hover_text(
                                "CONT catch-up replay speed (up to ×256; DLL runs up to \
                                 256 ticks per frame during fast-forward).",
                            );
                        });
                    });
                    ui.menu_button("View", |ui| {
                        ui.label(
                            egui::RichText::new("Panels")
                                .small()
                                .color(theme::TEXT_MUTED),
                        );
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.settings.show_history, "History");
                            ui.weak("Ctrl+H");
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.settings.show_log, "Log");
                            ui.weak("Ctrl+L");
                        });
                        ui.checkbox(&mut self.settings.compact_layout, "Compact Layout");
                        ui.separator();
                        ui.label(
                            egui::RichText::new("Debug")
                                .small()
                                .color(theme::TEXT_MUTED),
                        );
                        ui.checkbox(&mut self.settings.show_config, "Debug Config");
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("Keyboard Shortcuts").clicked() {
                            self.view.show_shortcuts = true;
                            ui.close_menu();
                        }
                    });

                    if connected {
                        ui.add_space(6.0);
                        if let Some((text, active_level)) = level_text {
                            let (bg, fg) = if active_level {
                                (theme::CHIP_BLUE_BG, theme::CHIP_BLUE_FG)
                            } else {
                                (theme::BG_WELL, theme::TEXT_SECONDARY)
                            };
                            theme::pill(ui, text, bg, fg, 11.0);
                        }
                        if let Some(ref p) = live_physics {
                            if wide_enough || loaded_physics.as_deref().is_some_and(|s| s != p) {
                                ui.add_space(4.0);
                                status::stamp_chip(
                                    ui,
                                    p,
                                    loaded_physics.as_deref(),
                                    "Renderer and x87 FPU precision control word",
                                    "Physics",
                                    wide_enough,
                                );
                            }
                        }
                        if let Some(ref r) = live_rider {
                            if wide_enough || loaded_rider.as_deref().is_some_and(|s| s != r) {
                                ui.add_space(4.0);
                                status::stamp_chip(
                                    ui,
                                    r,
                                    loaded_rider.as_deref(),
                                    "Selected character and board stance",
                                    "Rider",
                                    wide_enough,
                                );
                            }
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (label, dot, bg, fg) = if connected {
                            (
                                "Live",
                                theme::ACCENT_PLAY,
                                theme::CHIP_GREEN_BG,
                                theme::CHIP_GREEN_FG,
                            )
                        } else {
                            (
                                "Offline",
                                theme::ACCENT_REC,
                                theme::CHIP_RED_BG,
                                theme::CHIP_RED_FG,
                            )
                        };
                        theme::status_pill(ui, label, dot, bg, fg, 10.5);
                    });
                });
            });
        self.show_shortcuts_window(ctx);
    }

    fn show_shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.view.show_shortcuts {
            return;
        }
        let mut open = self.view.show_shortcuts;
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_grid")
                    .num_columns(2)
                    .spacing([18.0, 5.0])
                    .show(ui, |ui| {
                        for (keys, desc) in [
                            ("F8", "Mark current tick as From (also in-game)"),
                            ("F12", "Continue from staged frame (also in-game)"),
                            ("F10", "Play current take (also in-game)"),
                            ("F9", "Record fresh take (also in-game)"),
                            ("F11 / Space", "Stop (F11 also in-game)"),
                            ("F5", "Restart current level"),
                            ("Ctrl+S / Ctrl+O", "Save / Load recording"),
                            ("Ctrl+Z", "Undo recording or edit"),
                            ("Ctrl+Y / Ctrl+Shift+Z", "Redo recording or edit"),
                            ("Ctrl+H / Ctrl+L", "Toggle History / Log panel"),
                            ("F2", "Rename selected history entry"),
                            ("+ / - / Scroll", "Zoom timeline"),
                            ("Shift+Scroll / Middle-drag", "Pan timeline"),
                            ("Delete / Backspace", "Delete selected input block"),
                            ("Esc", "Deselect input block"),
                        ] {
                            ui.monospace(egui::RichText::new(keys).color(theme::CHIP_BLUE_FG));
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
            });
        self.view.show_shortcuts = open;
    }

    pub(crate) fn show_log_panel(&mut self, ctx: &egui::Context) {
        if self.settings.show_log {
            egui::TopBottomPanel::bottom("log_panel")
                .frame(panel_frame(egui::Margin::symmetric(10.0, 6.0)))
                .resizable(true)
                .default_height(132.0)
                .min_height(90.0)
                .show(ctx, |ui| {
                    log_panel::show(ui, &mut self.log_lines, &mut self.settings.log_show_dll);
                });
        } else {
            let last = self
                .log_lines
                .lines()
                .iter()
                .rev()
                .find(|line| !(line.contains("] [DLL]") || line.contains("] [DLL:DBG]")))
                .cloned();
            let mut open_log = false;
            egui::TopBottomPanel::bottom("last_log_line")
                .frame(panel_frame(egui::Margin::symmetric(10.0, 4.0)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Show Log")
                                            .size(10.5)
                                            .color(theme::TEXT_SECONDARY),
                                    )
                                    .min_size(egui::vec2(0.0, 20.0)),
                                )
                                .on_hover_text("Open Log panel (Ctrl+L)")
                                .clicked()
                            {
                                open_log = true;
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let (text, color, hover) = match last.as_deref() {
                                        Some(line) => (
                                            line,
                                            log_panel::line_color(line),
                                            format!("{line}\n\nClick to open Log (Ctrl+L)"),
                                        ),
                                        None => (
                                            "Ready",
                                            theme::TEXT_MUTED,
                                            "Click to open Log (Ctrl+L)".to_string(),
                                        ),
                                    };
                                    let resp = ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new(text)
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(color),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(hover);
                                    if resp.clicked() {
                                        open_log = true;
                                    }
                                },
                            );
                        });
                    });
                });
            if open_log {
                self.settings.show_log = true;
            }
        }
    }

    pub(crate) fn show_connection_error(&mut self, ctx: &egui::Context) -> bool {
        if self.conn.connect_error.is_some() && self.conn.reconnect_due(self.host.now()) {
            self.try_reconnect();
        }
        if self.conn.connect_error.is_some() {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(theme::BG_WINDOW))
                .show(ctx, |ui| {
                    let avail = ui.available_size();
                    let top_pad = ((avail.y - 240.0) * 0.36).max(28.0);
                    ui.add_space(top_pad);
                    ui.vertical_centered(|ui| {
                        let card_w = 430.0_f32.min(avail.x - 32.0).max(260.0);
                        ui.allocate_ui(egui::vec2(card_w, 0.0), |ui| {
                            egui::Frame::none()
                                .fill(theme::BG_CARD)
                                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                                .rounding(egui::Rounding::same(10.0))
                                .inner_margin(egui::Margin::same(22.0))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new("SSB Interface")
                                                .size(21.0)
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        ui.label(
                                            egui::RichText::new("Supreme Snowboarding TAS Studio")
                                                .size(12.0)
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.add_space(16.0);
                                        if let Some(ref err) = self.conn.connect_error {
                                            egui::Frame::none()
                                                .fill(theme::CHIP_RED_BG)
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    theme::ACCENT_ERR,
                                                ))
                                                .rounding(egui::Rounding::same(6.0))
                                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.label(
                                                        egui::RichText::new(err)
                                                            .size(12.0)
                                                            .color(theme::CHIP_RED_FG),
                                                    );
                                                });
                                        }
                                        ui.add_space(12.0);
                                        ui.label(
                                            egui::RichText::new(
                                                "Launch Supreme.exe with TAS_Helper.dll injected. \
                                                 Connection retries automatically every 2 seconds.",
                                            )
                                            .size(12.0)
                                            .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.add_space(16.0);
                                        let retry = ui.add(
                                            egui::Button::new(
                                                egui::RichText::new("Retry Connection")
                                                    .color(theme::TEXT_ON_ACCENT)
                                                    .strong()
                                                    .size(13.0),
                                            )
                                            .fill(theme::ACCENT_CONT)
                                            .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_CONT))
                                            .rounding(egui::Rounding::same(6.0))
                                            .min_size(egui::vec2(160.0, 32.0)),
                                        );
                                        if retry.clicked() {
                                            self.try_reconnect();
                                        }
                                    });
                                });
                        });
                    });
                });
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
            return true;
        }
        false
    }

    pub(crate) fn show_left_panel(&mut self, ctx: &egui::Context) {
        if self.settings.show_config {
            let max_left = (ctx.screen_rect().width() * 0.28).max(175.0);
            egui::SidePanel::left("config_panel")
                .frame(panel_frame(egui::Margin::symmetric(10.0, 8.0)))
                .resizable(true)
                .default_width(205.0)
                .min_width(175.0)
                .max_width(max_left)
                .show(ctx, |ui| {
                    if let Some(ref mut shared) = self.conn.shared {
                        egui::CollapsingHeader::new(egui::RichText::new("Debug Config").strong())
                            .default_open(true)
                            .show(ui, |ui| {
                                config::show(ui, shared.state());
                            });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                    }
                    egui::CollapsingHeader::new(egui::RichText::new("History Settings").strong())
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Undo cap:");
                                let draft_id = ui.id().with("history_cap_draft");
                                let mut cap = ui
                                    .data(|d| d.get_temp::<u32>(draft_id))
                                    .unwrap_or(self.settings.history_cap as u32);
                                let resp = ui
                                    .add(egui::DragValue::new(&mut cap).range(10..=2000).speed(2.0))
                                    .on_hover_text(
                                        "Max UNPINNED entries kept. Pinned + current \
                                         entries are always kept, so the total can exceed this.",
                                    );
                                if resp.dragged() || resp.has_focus() {
                                    ui.data_mut(|d| d.insert_temp(draft_id, cap));
                                } else {
                                    ui.data_mut(|d| d.remove::<u32>(draft_id));
                                }
                                let committed = resp.drag_stopped()
                                    || resp.lost_focus()
                                    || (resp.changed() && !resp.dragged() && !resp.has_focus());
                                if committed && cap.max(1) as usize != self.settings.history_cap {
                                    self.settings.history_cap = cap.max(1) as usize;
                                    self.history.list.set_capacity(self.settings.history_cap);
                                }
                            });
                            ui.label(
                                egui::RichText::new("pinned + current always kept")
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });
                });
        }
    }

    pub(crate) fn show_history_panel(
        &mut self,
        ctx: &egui::Context,
    ) -> Vec<history::HistoryAction> {
        let mut history_actions = Vec::new();
        let history_dir = self.history.dir.clone();
        let mut open_history_dir = false;
        let mut step_undo = false;
        let mut step_redo = false;
        let compact = self.is_compact_viewport(ctx);

        if self.settings.show_history {
            let in_menu = !self.arming_allowed();
            let game_flag = self
                .conn
                .shared
                .as_ref()
                .map(|s| s.state().game_in_game != 0)
                .unwrap_or(false);
            let hidden = history::rows_hidden(&self.history.list, in_menu, game_flag);

            let max_right = (ctx.screen_rect().width() * 0.36).max(210.0);
            egui::SidePanel::right("history_panel")
                .frame(panel_frame(egui::Margin::symmetric(10.0, 8.0)))
                .resizable(true)
                .default_width(if compact { 232.0 } else { 276.0 })
                .min_width(210.0)
                .max_width(max_right)
                .show(ctx, |ui| {
                    let total = self.history.list.len();
                    let visible = history::visible_count(&self.history.list, in_menu, game_flag);
                    let heading = if hidden {
                        "History".to_string()
                    } else if visible < total {
                        format!("History · {} / {}", visible, total)
                    } else {
                        format!("History · {}", total)
                    };
                    ui.horizontal(|ui| {
                        let title = ui.label(
                            egui::RichText::new(heading)
                                .strong()
                                .size(13.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        if let Some(dir) = history_dir.as_ref() {
                            title.on_hover_text(format!("Autosave: {}", dir.display()));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if history_dir.is_some()
                                && ui
                                    .add(
                                        egui::Button::new(egui::RichText::new("Open…").size(11.0))
                                            .min_size(egui::vec2(0.0, 22.0)),
                                    )
                                    .on_hover_text("Open the autosave folder in Explorer")
                                    .clicked()
                            {
                                open_history_dir = true;
                            }
                            let (undo_clicked, redo_clicked) =
                                transport::undo_redo_buttons(ui, &self.history.list, !hidden, 22.0);
                            step_undo = undo_clicked;
                            step_redo = redo_clicked;
                        });
                    });

                    ui.add_space(4.0);
                    history_actions = history::show(ui, &self.history.list, in_menu, game_flag);
                });
        }

        if step_undo {
            self.apply_transport_action(transport::Action::Undo);
        }
        if step_redo {
            self.apply_transport_action(transport::Action::Redo);
        }

        if open_history_dir {
            if let Some(dir) = history_dir.as_deref() {
                match self.host.open_folder(dir) {
                    Ok(()) => {
                        self.push_log(&format!("Opened history folder: {}", dir.display()));
                    }
                    Err(err) => {
                        self.push_log(&format!("Open history folder failed: {}", err));
                    }
                }
            }
        }
        history_actions
    }

    pub(crate) fn show_central_panel(&mut self, ctx: &egui::Context) {
        let compact = self.is_compact_viewport(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG_WINDOW).inner_margin(
                egui::Margin::symmetric(
                    if compact { 8.0 } else { 12.0 },
                    if compact { 8.0 } else { 10.0 },
                ),
            ))
            .show(ctx, |ui| {
                let max_w = ui.available_width();
                let now_secs = ctx.input(|i| i.time);
                let lock_scroll =
                    self.view.timeline_hovered || now_secs < self.view.timeline_scroll_lock_until;
                egui::ScrollArea::vertical()
                    .id_salt("central_scroll")
                    .auto_shrink([false, false])
                    .enable_scrolling(!lock_scroll)
                    .show(ui, |ui| {
                        ui.set_max_width(max_w);
                        let arming_allowed = self.arming_allowed();
                        let in_menu = !arming_allowed;
                        let game_flag = self
                            .conn
                            .shared
                            .as_ref()
                            .map(|s| s.state().game_in_game != 0)
                            .unwrap_or(false);
                        let allow_undo_step =
                            !history::rows_hidden(&self.history.list, in_menu, game_flag);

                        let timeline_level_pre = self.current_timeline_level();
                        let timer_anchor = self.cached_timer_anchor(timeline_level_pre.as_deref());
                        let cycle_running = self.transport.is_running();
                        let catchup_active = self.transport.resume_speed.is_some();

                        let aligned_bases = {
                            let (pb, rb) = self.view.drift.tracker.window.bases();
                            (rb > 0).then_some((pb as u32, rb as u32))
                        };

                        let cmds = if let Some(ref mut shared) = self.conn.shared {
                            let state = shared.state();
                            let mode = state.mode_enum();
                            let recorded = state.recorded_count;
                            let current_tick = match mode {
                                TasMode::Play => {
                                    status::recorded_playback_tick(state, aligned_bases)
                                }
                                TasMode::Rec | TasMode::Off => recorded,
                            };
                            let resume_speed = self.transport.resume_or_playback_speed();
                            let bar_frame = if compact {
                                theme::compact_card_frame()
                            } else {
                                theme::card_frame()
                            };
                            bar_frame
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    transport::show(
                                        ui,
                                        transport::TransportProps {
                                            mode,
                                            recorded,
                                            current_tick,
                                            timer_anchor,
                                            continue_from: &mut self.view.continue_from_frame,
                                            continue_from_text: &mut self.view.continue_from_text,
                                            playback_speed: &mut self.transport.playback_speed,
                                            cont_catchup_speed: self.settings.cont_catchup_speed,
                                            history: &self.history.list,
                                            catchup_active,
                                            cycle_running,
                                            resume_speed,
                                            arming_allowed,
                                            show_inline_undo: !self.settings.show_history,
                                            allow_undo_step,
                                            compact,
                                        },
                                    )
                                })
                                .inner
                        } else {
                            Vec::new()
                        };

                        let cmds_empty = cmds.is_empty();
                        for cmd in cmds {
                            self.apply_transport_action(cmd);
                        }

                        let (timeline_level, post_anchor) = if cmds_empty {
                            (timeline_level_pre, timer_anchor)
                        } else {
                            let lvl = self.current_timeline_level();
                            let anc = self.cached_timer_anchor(lvl.as_deref());
                            (lvl, anc)
                        };
                        self.view.timeline_hovered = false;
                        if let Some(ref shared) = self.conn.shared {
                            ui.add_space(if compact { 6.0 } else { 8.0 });

                            let state = shared.state();
                            let cycle_status = self.transport.status_label();
                            let catchup_now = self.transport.resume_speed.is_some();
                            status::status_card(
                                ui,
                                state,
                                &status::StatusProps {
                                    in_game: arming_allowed,
                                    catchup_active: catchup_now,
                                    cont_catchup_speed: self.settings.cont_catchup_speed,
                                    cycle_status,
                                    finished_at_tick: self.session.finish.at_tick,
                                    aligned_bases,
                                    compact,
                                },
                            );

                            ui.add_space(if compact { 6.0 } else { 8.0 });

                            let banner_info = self.view.drift.banner_info(state);
                            if banner_info.is_some() {
                                if status::drift_banner(ui, banner_info.as_ref()) {
                                    if let Some(info) = banner_info.as_ref() {
                                        self.view.drift.dismiss(state.arm_generation, info);
                                    }
                                }
                                ui.add_space(if compact { 6.0 } else { 8.0 });
                            }

                            let tl_outcome = timeline::show(
                                ui,
                                state,
                                timeline_level.as_deref(),
                                &mut self.view.timeline,
                                &mut self.view.continue_from_frame,
                                &mut self.editor.timeline,
                                &timeline::TimelineProps {
                                    watching_script: self.editor.script_watch.is_some(),
                                    compact,
                                    catchup_active: catchup_now,
                                    aligned_bases,
                                    timer_anchor: Some(post_anchor),
                                },
                            );
                            self.view.timeline_hovered = tl_outcome.hovered;
                            if tl_outcome.wheel_used {
                                self.view.timeline_scroll_lock_until = now_secs + 0.25;
                            }
                            if tl_outcome.continue_changed {
                                self.view.continue_from_text =
                                    self.view.continue_from_frame.to_string();
                            }
                            if let Some(events) = tl_outcome.events {
                                self.editor.queue(editor::Edit {
                                    events,
                                    commit: tl_outcome.commit_undo,
                                    label: tl_outcome.action_label.unwrap_or_default(),
                                });
                            }

                            if tl_outcome.open_text_script {
                                let total = state.recorded_count;
                                let events = input_script::runs_from_log(&state.input_log, total);
                                let timer =
                                    timeline::game_timer_anchor(state, timeline_level.as_deref());
                                let script = input_script::events_to_script(&events, timer);
                                let path = script_watch::ScriptWatch::fresh_path();
                                match std::fs::write(&path, &script) {
                                    Ok(()) => {
                                        self.host.open_file(&path);
                                        self.editor.watch_script(path.clone(), script);
                                        self.log_lines.push(format!(
                                            "[script] opened {} ({} inputs); edits reload on save",
                                            path.display(),
                                            events.len()
                                        ));
                                    }
                                    Err(e) => {
                                        self.log_lines.push(format!("[script] write failed: {e}"))
                                    }
                                }
                            }

                            if self.settings.show_config {
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                    "Recorded: {}  ·  Playback: {}  ·  BB3B10: {}  ·  Blocks: {}",
                                    state.recorded_count,
                                    state.playback_pos,
                                    state.bb3b10_call_count,
                                    state.handler_block_count
                                ))
                                        .monospace()
                                        .size(10.5)
                                        .color(theme::TEXT_MUTED),
                                    );
                                });
                            }
                        }
                    });
            });
    }

    pub(crate) fn schedule_repaint(&self, ctx: &egui::Context) {
        if self.transport.is_running() {
            ctx.request_repaint_after(self.transport.cycle_poll_delay(self.host.now()));
            return;
        }
        let mode_active = self
            .conn
            .shared
            .as_ref()
            .map(|s| s.mode_volatile() != TasMode::Off as u32)
            .unwrap_or(false);
        let cycle_ticking = self.conn.ticking_within(self.host.now(), 400);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let refresh_ms = if minimized {
            if self.conn.shared.is_none() {
                500
            } else if mode_active {
                100
            } else {
                250
            }
        } else if mode_active {
            33
        } else if cycle_ticking {
            100
        } else {
            250
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(refresh_ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_drift_banner_persists_after_play_ends_until_dismissed_or_rearmed() {
        let mut drift = DriftView::default();
        let mut log = UiLog::default();
        let mut state = tas_shared::zeroed_boxed();
        state.arm_generation = 3;
        state.mode = TasMode::Play as u32;
        state.recorded_count = 10;
        state.playback_pos = 10;
        state.play_coords[4][0] = 2.0;

        drift.scan(&state, u32::MAX, &mut log);
        let active = drift.banner_info(&state).expect("active play banner");
        assert_eq!(active.first_tick, Some(4));

        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        let post = drift
            .banner_info(&state)
            .expect("persisted post-play banner");
        assert_eq!(post.first_tick, Some(4));
        assert_eq!(post.dx, 2.0);

        drift.dismiss(state.arm_generation, &post);
        assert!(drift.banner_info(&state).is_none());

        state.arm_generation = 4;
        state.mode = TasMode::Play as u32;
        state.playback_pos = 5;
        state.play_coords[4][0] = 0.25;
        drift.scan(&state, u32::MAX, &mut log);
        let warn = drift.banner_info(&state).expect("warning banner");
        drift.dismiss(state.arm_generation, &warn);
        assert!(drift.banner_info(&state).is_none());

        state.play_coords[5][0] = 2.0;
        state.playback_pos = 10;
        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        let escalated = drift.banner_info(&state).expect("escalated red banner");
        assert_eq!(escalated.dx, 2.0);
    }

    #[test]
    fn post_play_banner_catches_drift_in_final_unpolled_ticks() {
        let mut drift = DriftView::default();
        let mut log = UiLog::default();
        let mut state = tas_shared::zeroed_boxed();
        state.arm_generation = 9;
        state.mode = TasMode::Play as u32;
        state.recorded_count = 10;
        state.playback_pos = 5;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());

        state.play_coords[8][0] = 1.5;
        state.playback_pos = 10;
        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        let banner = drift.banner_info(&state).expect("final unpolled drift");
        assert_eq!(banner.first_tick, Some(8));
        assert_eq!(banner.dx, 1.5);
    }

    #[test]
    fn gated_play_finishing_after_pre_gate_poll_aligns_without_false_drift() {
        let mut drift = DriftView::default();
        let mut log = UiLog::default();
        let mut state = tas_shared::zeroed_boxed();
        state.arm_generation = 11;
        state.mode = TasMode::Play as u32;
        state.recorded_count = 30;
        state.gate_align_rec = 10;
        for (t, slot) in state.rec_coords[..30].iter_mut().enumerate() {
            *slot = if t < 10 {
                [1.0, 2.0, 3.0]
            } else {
                [(t - 10) as f32 + 10.0, 2.0, 3.0]
            };
        }
        state.playback_pos = 5;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());

        state.gate_index = 14;
        for (k, slot) in state.play_coords[14..34].iter_mut().enumerate() {
            *slot = [k as f32 + 10.0, 2.0, 3.0];
        }
        state.playback_pos = 34;
        state.gate_align_rec = 0;
        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());
    }

    #[test]
    fn post_play_tail_still_scans_after_a_prior_cont_left_segment_start_frame() {
        let mut drift = DriftView::default();
        let mut log = UiLog::default();
        let mut state = tas_shared::zeroed_boxed();
        state.arm_generation = 12;
        state.mode = TasMode::Play as u32;
        state.recorded_count = 10;
        state.segment_start_frame = 4;
        state.playback_pos = 5;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());

        state.play_coords[8][0] = 2.0;
        state.playback_pos = 10;
        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        let banner = drift.banner_info(&state).expect("plain play tail drift");
        assert_eq!(banner.first_tick, Some(8));
        assert_eq!(banner.dx, 2.0);
    }

    #[test]
    fn stopped_cont_prefix_does_not_show_plain_play_drift_banner() {
        let mut drift = DriftView::default();
        let mut log = UiLog::default();
        let mut state = tas_shared::zeroed_boxed();
        state.arm_generation = 13;
        state.mode = TasMode::Play as u32;
        state.recorded_count = 20;
        state.continue_from_frame = 15;
        state.playback_pos = 8;
        state.play_coords[4][0] = 2.0;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());

        state.continue_from_frame = 0;
        state.mode = TasMode::Off as u32;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());
    }
}

use eframe::egui;
use tas_shared::{TasMode, TasSharedState};

use crate::drift_scan::DriftTracker;
use crate::panels::timeline::TimelineView;
use crate::panels::{config, history, input_script, log_panel, status, timeline, transport};
use crate::ui_log::UiLog;
use crate::{editor, script_watch, TasApp};

pub(crate) struct View {
    pub(crate) timeline: TimelineView,
    pub(crate) continue_from_frame: u32,
    pub(crate) continue_from_text: String,
    pub(crate) drift: DriftView,
    pub(crate) prev_global_keys: [bool; 4],
    pub(crate) show_shortcuts: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            timeline: TimelineView::default(),
            continue_from_frame: 0,
            continue_from_text: "0".to_string(),
            drift: DriftView::default(),
            prev_global_keys: [false; 4],
            show_shortcuts: false,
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

impl TasApp {
    pub(crate) fn show_game_exit_banner(&mut self, ctx: &egui::Context) {
        let Some(banner) = self.conn.game_exit_banner.clone() else {
            return;
        };
        egui::TopBottomPanel::top("game_exit_banner").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(egui::Color32::from_rgb(255, 100, 100), banner);
                if ui.button("Dismiss").clicked() {
                    self.conn.game_exit_banner = None;
                }
            });
        });
    }

    pub(crate) fn show_menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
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
                    let connected = self.conn.shared.is_some();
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
                            .color(egui::Color32::from_gray(140)),
                    );
                    ui.horizontal(|ui| {
                        ui.label("CONT catch-up");
                        ui.add(
                            egui::DragValue::new(&mut self.settings.cont_catchup_speed)
                                .range(1.0..=384.0)
                                .prefix("\u{00D7}")
                                .speed(1.0),
                        )
                        .on_hover_text(
                            "CONT catch-up replay speed. ~256× ≈ the game's physics \
                             ceiling (~80× effective); the F5 restart is separate and \
                             unaffected.",
                        );
                    });
                });
                ui.menu_button("View", |ui| {
                    ui.label(
                        egui::RichText::new("Panels")
                            .small()
                            .color(egui::Color32::from_gray(140)),
                    );
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.settings.show_history, "History");
                        ui.weak("Ctrl+H");
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.settings.show_log, "Log");
                        ui.weak("Ctrl+L");
                    });
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Debug")
                            .small()
                            .color(egui::Color32::from_gray(140)),
                    );
                    ui.checkbox(&mut self.settings.show_config, "Debug Config");
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard Shortcuts").clicked() {
                        self.view.show_shortcuts = true;
                        ui.close_menu();
                    }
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
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        for (keys, desc) in [
                            ("F9", "Record (also in-game)"),
                            ("F10", "Play (also in-game)"),
                            ("F11 / Space", "Stop (F11 also in-game)"),
                            ("F12", "Continue from frame (also in-game)"),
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
                            ui.monospace(keys);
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
                .resizable(true)
                .default_height(100.0)
                .show(ctx, |ui| {
                    log_panel::show(ui, &mut self.log_lines);
                });
        } else if let Some(last) = self
            .log_lines
            .lines()
            .iter()
            .rev()
            .find(|line| !(line.contains("] [DLL]") || line.contains("] [DLL:DBG]")))
            .cloned()
        {
            let mut open_log = false;
            egui::TopBottomPanel::bottom("last_log_line").show(ctx, |ui| {
                let mut rt = egui::RichText::new(&last).monospace();
                if last.contains("[DLL:ERR]")
                    || last.contains("aborted:")
                    || last.contains("refused:")
                    || last.contains("failed")
                    || last.contains("DRIFT")
                {
                    rt = rt.color(egui::Color32::from_rgb(255, 110, 110));
                } else if last.contains("[DLL:WARN]")
                    || last.contains("WARNING:")
                    || last.contains("ignored:")
                {
                    rt = rt.color(egui::Color32::from_rgb(235, 185, 80));
                } else {
                    rt = rt.weak();
                }
                let resp = ui
                    .add(egui::Label::new(rt).truncate().sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{last}\n\nClick to open Log (Ctrl+L)"));
                if resp.clicked() {
                    open_log = true;
                }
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
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.heading("SSB Interface");
                    ui.add_space(20.0);
                    if let Some(ref err) = self.conn.connect_error {
                        ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                    }
                    ui.add_space(10.0);
                    ui.label("Inject TAS_Helper.dll into Supreme.exe first.");
                    ui.add_space(10.0);
                    if ui.button("Retry Connection").clicked() {
                        self.try_reconnect();
                    }
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
            return true;
        }
        false
    }

    pub(crate) fn show_left_panel(&mut self, ctx: &egui::Context) {
        if self.settings.show_config {
            egui::SidePanel::left("config_panel")
                .resizable(true)
                .default_width(200.0)
                .show(ctx, |ui| {
                    if let Some(ref mut shared) = self.conn.shared {
                        egui::CollapsingHeader::new("Debug Config")
                            .default_open(false)
                            .show(ui, |ui| {
                                config::show(ui, shared.state());
                            });
                        ui.separator();
                    }
                    egui::CollapsingHeader::new("History")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Undo cap:");
                                let mut cap = self.settings.history_cap as u32;
                                if ui
                                    .add(egui::DragValue::new(&mut cap).range(10..=2000).speed(2.0))
                                    .on_hover_text(
                                        "Max UNPINNED entries kept. Pinned + current \
                                         entries are always kept, so the total can exceed this.",
                                    )
                                    .changed()
                                {
                                    self.settings.history_cap = cap.max(1) as usize;
                                    self.history.list.set_capacity(self.settings.history_cap);
                                }
                            });
                            ui.label(
                                egui::RichText::new("pinned + current always kept")
                                    .size(10.0)
                                    .weak(),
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
        if self.settings.show_history {
            egui::SidePanel::right("history_panel")
                .resizable(true)
                .default_width(280.0)
                .show(ctx, |ui| {
                    let total = self.history.list.len();
                    let visible = history::visible_count(&self.history.list);
                    let heading = if visible < total && !self.history.list.level_is_resolving() {
                        format!("History · {} / {}", visible, total)
                    } else {
                        format!("History · {}", total)
                    };
                    ui.horizontal(|ui| {
                        let title = ui.label(egui::RichText::new(heading).strong());
                        if let Some(dir) = history_dir.as_ref() {
                            title.on_hover_text(format!("Autosave: {}", dir.display()));
                        }
                        if history_dir.is_some() {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button("Open…")
                                        .on_hover_text("Open the autosave folder in Explorer")
                                        .clicked()
                                    {
                                        open_history_dir = true;
                                    }
                                },
                            );
                        }
                    });

                    let in_menu = !self.arming_allowed();
                    let game_flag = self
                        .conn
                        .shared
                        .as_ref()
                        .map(|s| s.state().game_in_game != 0)
                        .unwrap_or(false);
                    history_actions = history::show(ui, &self.history.list, in_menu, game_flag);
                });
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
        egui::CentralPanel::default().show(ctx, |ui| {
            let arming_allowed = self.arming_allowed();
            let take_level = self
                .take
                .level(self.conn.shared.as_ref().map(|s| s.state()));
            let timeline_level = take_level
                .as_deref()
                .or(self
                    .history
                    .list
                    .current_index()
                    .and_then(|i| self.history.list.entries().get(i))
                    .and_then(|entry| entry.level.as_deref()))
                .or(self.conn.last_resolved_level.as_deref());
            let timer_anchor = self.conn.shared.as_ref().map_or(0, |s| {
                timeline::game_timer_anchor(s.state(), timeline_level)
            });
            let cycle_running = self.transport.is_running();
            let cmds = if let Some(ref mut shared) = self.conn.shared {
                let mode = shared.state().mode_enum();
                let recorded = shared.state().recorded_count;
                let resume_speed = self.transport.resume_or_playback_speed();

                transport::show(
                    ui,
                    transport::TransportProps {
                        mode,
                        recorded,
                        timer_anchor,
                        continue_from: &mut self.view.continue_from_frame,
                        continue_from_text: &mut self.view.continue_from_text,
                        playback_speed: &mut self.transport.playback_speed,
                        cont_catchup_speed: self.settings.cont_catchup_speed,
                        history: &self.history.list,
                        catchup_active: self.transport.resume_speed.is_some(),
                        cycle_running,
                        resume_speed,
                        arming_allowed,
                    },
                )
            } else {
                Vec::new()
            };

            for cmd in cmds {
                self.apply_transport_action(cmd);
            }

            let take_level = self
                .take
                .level(self.conn.shared.as_ref().map(|s| s.state()));
            if let Some(ref shared) = self.conn.shared {
                ui.separator();

                let state = shared.state();
                let cycle_status = self.transport.status_label();
                status::status_card(
                    ui,
                    state,
                    &status::StatusProps {
                        in_game: arming_allowed,
                        cycle_status,
                        finished_at_tick: self.session.finish.at_tick,
                        loaded_physics: self.take.identity.physics.as_deref(),
                        loaded_rider: self.take.identity.rider.as_deref(),
                    },
                );

                ui.separator();

                let banner_info = self.view.drift.banner_info(state);
                if status::drift_banner(ui, banner_info.as_ref()) {
                    if let Some(info) = banner_info.as_ref() {
                        self.view.drift.dismiss(state.arm_generation, info);
                    }
                }

                let timeline_level = take_level
                    .as_deref()
                    .or(self
                        .history
                        .list
                        .current_index()
                        .and_then(|i| self.history.list.entries().get(i))
                        .and_then(|entry| entry.level.as_deref()))
                    .or(self.conn.last_resolved_level.as_deref());
                let open_text_script = status::timeline_header(
                    ui,
                    state,
                    timeline::game_timer_anchor(state, timeline_level),
                    self.editor.script_watch.is_some(),
                );
                let tl_outcome = timeline::show(
                    ui,
                    state,
                    timeline_level,
                    &mut self.view.timeline,
                    &mut self.view.continue_from_frame,
                    &mut self.editor.timeline,
                );
                if tl_outcome.continue_changed {
                    self.view.continue_from_text = self.view.continue_from_frame.to_string();
                }
                if let Some(events) = tl_outcome.events {
                    self.editor.queue(editor::Edit {
                        events,
                        commit: tl_outcome.commit_undo,
                        label: tl_outcome.action_label.unwrap_or_default(),
                    });
                }

                if open_text_script {
                    let total = state.recorded_count;
                    let events = input_script::runs_from_log(&state.input_log, total);
                    let timer = timeline::game_timer_anchor(state, timeline_level);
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
                        Err(e) => self.log_lines.push(format!("[script] write failed: {e}")),
                    }
                }

                if self.settings.show_config {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Recorded: {} | Playback: {} | BB3B10: {} | Blocks: {}",
                            state.recorded_count,
                            state.playback_pos,
                            state.bb3b10_call_count,
                            state.handler_block_count
                        ));
                    });
                }
            }
        });
    }

    pub(crate) fn schedule_repaint(&self, ctx: &egui::Context) {
        let mode_active = self
            .conn
            .shared
            .as_ref()
            .map(|s| s.mode_volatile() != TasMode::Off as u32)
            .unwrap_or(false);
        let cycle_ticking = self.conn.ticking_within(self.host.now(), 400);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let refresh_ms = if minimized {
            if self.conn.shared.is_some() {
                60
            } else {
                500
            }
        } else if mode_active || cycle_ticking {
            33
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
        for t in 0..30 {
            state.rec_coords[t] = if t < 10 {
                [1.0, 2.0, 3.0]
            } else {
                [(t - 10) as f32 + 10.0, 2.0, 3.0]
            };
        }
        state.playback_pos = 5;
        drift.scan(&state, u32::MAX, &mut log);
        assert!(drift.banner_info(&state).is_none());

        state.gate_index = 14;
        for k in 0..20 {
            state.play_coords[14 + k] = [k as f32 + 10.0, 2.0, 3.0];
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

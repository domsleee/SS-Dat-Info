use eframe::egui;
use tas_shared::{TasMode, TasSharedState};

use crate::theme;

pub struct StatusProps<'a> {
    pub in_game: bool,
    pub catchup_active: bool,
    pub cont_catchup_speed: f32,
    pub cycle_status: Option<&'a str>,
    pub finished_at_tick: Option<u32>,
    pub compact: bool,
}

pub struct DriftBannerInfo {
    pub dx: f32,
    pub dz: f32,
    pub splice: usize,
    pub first_tick: Option<usize>,
}

pub fn level_name_from_id(id: u32) -> Option<&'static str> {
    const NAMES: [&str; 10] = [
        "Forest Easy",
        "Forest Medium",
        "Forest Hard",
        "Alpine Easy",
        "Alpine Medium",
        "Alpine Hard",
        "Village Easy",
        "Village Medium",
        "Village Hard",
        "Practice",
    ];
    NAMES.get(id as usize).copied()
}

pub fn stamp_chip(ui: &mut egui::Ui, live: &str, loaded: Option<&str>, hover: &str, kind: &str) {
    ui.label(
        egui::RichText::new(live)
            .color(theme::TEXT_SECONDARY)
            .size(11.5),
    )
    .on_hover_text(hover);
    if loaded.is_some_and(|stamp| stamp != live) {
        theme::pill(
            ui,
            format!("\u{26A0} {kind}"),
            theme::CHIP_AMBER_BG,
            theme::CHIP_AMBER_FG,
            10.5,
        )
        .on_hover_text(format!(
            "{} mismatch\nLive: {}\nTake: {}",
            kind,
            live,
            loaded.unwrap_or("?")
        ));
    }
}

fn format_hud_clock(race_cs: u32) -> Option<String> {
    (race_cs != u32::MAX).then(|| {
        format!(
            "{:01}:{:02}.{:02}",
            race_cs / 6000,
            (race_cs % 6000) / 100,
            race_cs % 100
        )
    })
}

fn mode_badge_and_note<'a>(
    mode: TasMode,
    state: &TasSharedState,
    props: &'a StatusProps<'a>,
) -> (&'static str, egui::Color32, String) {
    if props.catchup_active {
        let target = state.continue_from_frame;
        let note = if let Some(phase) = props.cycle_status {
            phase.to_string()
        } else if target > 0 {
            format!(
                "Catching up to {}t at ×{}",
                target, props.cont_catchup_speed
            )
        } else {
            format!("Catching up at ×{}", props.cont_catchup_speed)
        };
        return ("CONT", theme::ACCENT_CONT, note);
    }
    match mode {
        TasMode::Play => (
            "PLAY",
            theme::ACCENT_PLAY,
            props.cycle_status.unwrap_or("Replaying take").to_string(),
        ),
        TasMode::Rec => (
            "REC",
            theme::ACCENT_REC,
            props
                .cycle_status
                .unwrap_or("Recording live keys")
                .to_string(),
        ),
        TasMode::Off => {
            let note = if let Some(phase) = props.cycle_status {
                phase.to_string()
            } else if !props.in_game {
                "Paused / in menu".to_string()
            } else if state.recorded_count > 0 {
                "Stopped · inputs editable".to_string()
            } else {
                "Ready · press New (F9) to record".to_string()
            };
            ("OFF", theme::ACCENT_OFF, note)
        }
    }
}

fn progress_fraction(mode: TasMode, state: &TasSharedState, catchup_active: bool) -> f32 {
    if catchup_active && state.continue_from_frame > 0 {
        return (state.playback_pos as f32 / state.continue_from_frame as f32).clamp(0.0, 1.0);
    }
    match mode {
        TasMode::Play if state.recorded_count > 0 => {
            (state.playback_pos as f32 / state.recorded_count as f32).clamp(0.0, 1.0)
        }
        TasMode::Rec => 1.0,
        _ => 0.0,
    }
}

fn tick_summary(mode: TasMode, state: &TasSharedState, catchup_active: bool) -> String {
    let play_pos = state.playback_pos;
    let rec_count = state.recorded_count;
    if catchup_active && state.continue_from_frame > 0 {
        return format!("{} / {}t", play_pos, state.continue_from_frame);
    }
    match mode {
        TasMode::Play if rec_count > 0 => {
            let pct = (play_pos as f64 / rec_count as f64 * 100.0).min(100.0);
            format!("{play_pos} / {rec_count} · {pct:.0}%")
        }
        TasMode::Rec => format!("{rec_count}t · rec"),
        _ if rec_count > 0 => format!("{rec_count} ticks"),
        _ => "empty take".to_string(),
    }
}

fn metric_tile(ui: &mut egui::Ui, label: &str, value: String, unit: Option<&str>, size: f32) {
    theme::well_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            egui::RichText::new(label)
                .size(10.0)
                .color(theme::TEXT_MUTED),
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                egui::RichText::new(value)
                    .monospace()
                    .strong()
                    .size(size)
                    .color(theme::TEXT_PRIMARY),
            );
            if let Some(u) = unit {
                ui.label(
                    egui::RichText::new(u)
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                );
            }
        });
    });
}

pub fn status_card(ui: &mut egui::Ui, state: &TasSharedState, props: &StatusProps) {
    let mode = state.mode_enum();
    let (mode_label, mode_color, mode_note) = mode_badge_and_note(mode, state, props);
    let vx = state.velocity_x as f64;
    let vy = state.velocity_y as f64;
    let vz = state.velocity_z as f64;
    let speed_kmh = (vx * vx + vy * vy + vz * vz).sqrt() * 360.0;
    let race_clock = tas_shared::race_clock::race_clock(state);
    let race_cs = tas_shared::race_clock::hud_time_cs(state).unwrap_or(u32::MAX);
    let hud_clock = format_hud_clock(race_cs);
    let clock_text = hud_clock.as_deref().unwrap_or("0:00.00");
    let clock_color = if props.finished_at_tick.is_some() {
        theme::ACCENT_GOLD
    } else if hud_clock.is_some() {
        theme::TEXT_PRIMARY
    } else {
        theme::TEXT_MUTED
    };
    let clock_hover = || {
        let suffix = race_clock
            .and_then(|c| tas_shared::race_clock::ticks(c.seconds, 70_000))
            .map_or(String::new(), |ticks| format!(" ({ticks} race ticks)"));
        format!("Race time from the game's own HUD clock{suffix}")
    };
    let frac = progress_fraction(mode, state, props.catchup_active);
    let ticks_text = tick_summary(mode, state, props.catchup_active);

    if props.compact || ui.available_width() < 700.0 {
        theme::compact_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                theme::pill(ui, mode_label, mode_color, theme::TEXT_ON_ACCENT, 10.5);
                ui.label(
                    egui::RichText::new(clock_text)
                        .monospace()
                        .strong()
                        .size(16.0)
                        .color(clock_color),
                )
                .on_hover_text(clock_hover());
                if let Some(t) = props.finished_at_tick {
                    ui.label(egui::RichText::new("\u{1F3C1}").size(14.0))
                        .on_hover_text(format!("Finished and auto-stopped at tick {t}"));
                }
                ui.label(
                    egui::RichText::new(&ticks_text)
                        .monospace()
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.label(
                    egui::RichText::new(format!("{:.1} km/h", speed_kmh))
                        .monospace()
                        .size(11.5)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "({:.1}, {:.1}, {:.1})",
                        state.player_x, state.player_y, state.player_z
                    ))
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
                );
            });
            if frac > 0.0 {
                ui.add_space(3.0);
                let (bar, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 3.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(bar, 1.5, theme::BG_WELL);
                let fill = egui::Rect::from_min_size(
                    bar.min,
                    egui::vec2(bar.width() * frac, bar.height()),
                );
                ui.painter().rect_filled(fill, 1.5, mode_color);
            }
        });
        return;
    }

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let avail = ui.available_width();
        let left_w = 272.0_f32.min(avail * 0.42);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.horizontal(|ui| {
                        theme::pill(ui, mode_label, mode_color, theme::TEXT_ON_ACCENT, 10.5);
                        if let Some(t) = props.finished_at_tick {
                            ui.label(egui::RichText::new("\u{1F3C1}").size(14.0))
                                .on_hover_text(format!(
                                "Recording crossed the finish line at tick {} and was auto-stopped",
                                t
                            ));
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&mode_note)
                                    .size(11.5)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(clock_text)
                                .monospace()
                                .strong()
                                .size(25.0)
                                .color(clock_color),
                        )
                        .on_hover_text(clock_hover());
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            ui.add_space(5.0);
                            ui.label(
                                egui::RichText::new(&ticks_text)
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });
                },
            );

            let right_w = (ui.available_width()).max(260.0);
            let gap = 6.0;
            let speed_w = 108.0_f32.min(right_w * 0.24);
            let rem = (right_w - speed_w - gap * 2.0).max(160.0);
            let pos_w = rem * 0.54;
            let vel_w = rem - pos_w;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::vec2(speed_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        metric_tile(ui, "SPEED", format!("{:.1}", speed_kmh), Some("km/h"), 15.5);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(pos_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        metric_tile(
                            ui,
                            "POSITION",
                            format!(
                                "{:.1}, {:.1}, {:.1}",
                                state.player_x, state.player_y, state.player_z
                            ),
                            None,
                            11.5,
                        );
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(vel_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        metric_tile(
                            ui,
                            "VELOCITY",
                            format!(
                                "{:.2}, {:.2}, {:.2}",
                                state.velocity_x, state.velocity_y, state.velocity_z
                            ),
                            None,
                            11.5,
                        );
                    },
                );
            });
        });
        ui.add_space(6.0);
        let (bar, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 3.5), egui::Sense::hover());
        ui.painter().rect_filled(bar, 2.0, theme::BG_WELL);
        if frac > 0.0 {
            let fill =
                egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * frac, bar.height()));
            ui.painter().rect_filled(fill, 2.0, mode_color);
        }
    });
}

pub fn drift_banner(ui: &mut egui::Ui, info: Option<&DriftBannerInfo>) -> bool {
    let Some(info) = info else {
        return false;
    };
    let max = info.dx.max(info.dz);
    let title = if info.splice != 0 {
        format!("CONT SPLICE MISMATCH @{}t", info.splice)
    } else if max >= 1.0 {
        match info.first_tick {
            Some(t) => format!("DRIFT DETECTED @{}t: TAS INVALID", t),
            None => "DRIFT DETECTED: TAS INVALID".to_string(),
        }
    } else {
        match info.first_tick {
            Some(t) => format!("DRIFT WARNING @{}t", t),
            None => "DRIFT WARNING".to_string(),
        }
    };
    let (bg, border, text, msg) = if max >= 1.0 || info.splice != 0 {
        (
            egui::Color32::from_rgb(168, 32, 36),
            egui::Color32::from_rgb(235, 92, 92),
            egui::Color32::WHITE,
            format!("{}   (X={:.6}  Z={:.6})", title, info.dx, info.dz),
        )
    } else {
        (
            egui::Color32::from_rgb(196, 150, 32),
            egui::Color32::from_rgb(245, 200, 82),
            theme::TEXT_ON_ACCENT,
            format!("{}   (X={:.9}  Z={:.9})", title, info.dx, info.dz),
        )
    };
    let mut dismissed = false;
    egui::Frame::none()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .rounding(6.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(msg).color(text).strong().size(13.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Dismiss").color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_black_alpha(70))
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_white_alpha(60),
                            )),
                        )
                        .clicked()
                    {
                        dismissed = true;
                    }
                });
            });
        });
    ui.add_space(4.0);
    dismissed
}

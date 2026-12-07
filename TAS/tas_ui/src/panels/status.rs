use eframe::egui;
use tas_shared::{TasMode, TasSharedState};

use crate::theme;

pub struct StatusProps<'a> {
    pub in_game: bool,
    pub catchup_active: bool,
    pub cont_catchup_speed: f32,
    pub cycle_status: Option<&'a str>,
    pub finished_at_tick: Option<u32>,
    pub aligned_bases: Option<(u32, u32)>,
    pub compact: bool,
}

pub fn recorded_playback_tick(state: &TasSharedState, aligned_bases: Option<(u32, u32)>) -> u32 {
    let pos = state.playback_pos;
    let total = state.recorded_count;
    let (live_gate, rec_gate) = if state.gate_align_rec > 0 {
        (state.gate_index, state.gate_align_rec)
    } else if let Some((pb, rb)) = aligned_bases.filter(|&(_, rb)| rb > 0) {
        (pb, rb)
    } else {
        (0, 0)
    };
    if rec_gate == 0 {
        return pos.min(total);
    }
    if live_gate == 0 {
        return pos.min(rec_gate).min(total);
    }
    (rec_gate as i64 + (pos as i64 - live_gate as i64)).clamp(0, total as i64) as u32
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

pub fn stamp_chip(
    ui: &mut egui::Ui,
    live: &str,
    loaded: Option<&str>,
    hover: &str,
    kind: &str,
    show_live_label: bool,
) {
    if show_live_label {
        ui.label(
            egui::RichText::new(live)
                .color(theme::TEXT_SECONDARY)
                .size(11.5),
        )
        .on_hover_text(hover);
    }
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

fn progress_fraction(
    mode: TasMode,
    state: &TasSharedState,
    catchup_active: bool,
    aligned_bases: Option<(u32, u32)>,
) -> f32 {
    let rec_tick = recorded_playback_tick(state, aligned_bases);
    if catchup_active && state.continue_from_frame > 0 {
        return (rec_tick as f32 / state.continue_from_frame as f32).clamp(0.0, 1.0);
    }
    match mode {
        TasMode::Play if state.recorded_count > 0 => {
            (rec_tick as f32 / state.recorded_count as f32).clamp(0.0, 1.0)
        }
        TasMode::Rec => 1.0,
        _ => 0.0,
    }
}

fn tick_summary(
    mode: TasMode,
    state: &TasSharedState,
    catchup_active: bool,
    aligned_bases: Option<(u32, u32)>,
) -> String {
    let rec_tick = recorded_playback_tick(state, aligned_bases);
    let rec_count = state.recorded_count;
    if catchup_active && state.continue_from_frame > 0 {
        return format!("{:>4} / {:<4}t", rec_tick, state.continue_from_frame);
    }
    match mode {
        TasMode::Play if rec_count > 0 => {
            let pct = (rec_tick as f64 / rec_count as f64 * 100.0).min(100.0);
            format!("{rec_tick:>4} / {rec_count:<4} · {pct:>3.0}%")
        }
        TasMode::Rec => format!("{rec_count:>4}t · rec"),
        _ if rec_count > 0 => format!("{rec_count:>4} ticks"),
        _ => "empty take".to_string(),
    }
}

fn mode_pill(ui: &mut egui::Ui, label: &str, color: egui::Color32) {
    egui::Frame::none()
        .fill(color)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(0.0, 2.0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(44.0, 14.0),
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.set_min_width(44.0);
                    ui.set_max_width(44.0);
                    ui.label(
                        egui::RichText::new(label)
                            .color(theme::TEXT_ON_ACCENT)
                            .strong()
                            .size(10.5),
                    );
                },
            );
        });
}

fn metric_tile(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    value: String,
    unit: Option<&str>,
    size: f32,
) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            theme::well_frame().show(ui, |ui| {
                let inner_w = (width - 18.0).max(40.0);
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.set_min_height(36.0);
                ui.label(
                    egui::RichText::new(label)
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
                if let Some(u) = unit {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            egui::RichText::new(value)
                                .monospace()
                                .strong()
                                .size(size)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            egui::RichText::new(u)
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                } else {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(value)
                                .monospace()
                                .strong()
                                .size(size)
                                .color(theme::TEXT_PRIMARY),
                        )
                        .truncate(),
                    );
                }
            });
        },
    );
}

pub fn status_card(ui: &mut egui::Ui, state: &TasSharedState, props: &StatusProps) {
    let mode = state.mode_enum();
    let (mode_label, mode_color, mode_note) = mode_badge_and_note(mode, state, props);
    let vx = state.velocity_x as f64;
    let vy = state.velocity_y as f64;
    let vz = state.velocity_z as f64;
    let speed_kmh = (vx * vx + vy * vy + vz * vz).sqrt() * 360.0;
    let race_clock = tas_shared::race_clock::race_clock(state);
    let fpu_cw = unsafe { std::ptr::read_volatile(&state.fpu_control_word) };
    let race_cs =
        tas_shared::race_clock::hud_time_cs_from_clock(race_clock, fpu_cw).unwrap_or(u32::MAX);
    let hud_clock = format_hud_clock(race_cs);
    let clock_text = hud_clock.as_deref().unwrap_or("--:--.--");
    let clock_color = if hud_clock.is_some() && props.finished_at_tick.is_some() {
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
    let frac = progress_fraction(mode, state, props.catchup_active, props.aligned_bases);
    let ticks_text = tick_summary(mode, state, props.catchup_active, props.aligned_bases);

    if props.compact || ui.available_width() < 760.0 {
        theme::compact_card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                mode_pill(ui, mode_label, mode_color);
                ui.allocate_ui_with_layout(
                    egui::vec2(82.0, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(82.0);
                        ui.set_max_width(82.0);
                        ui.label(
                            egui::RichText::new(clock_text)
                                .monospace()
                                .strong()
                                .size(15.5)
                                .color(clock_color),
                        )
                        .on_hover_ui(|ui| {
                            ui.label(clock_hover());
                        });
                    },
                );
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
                if props.cycle_status.is_some() || props.catchup_active {
                    let (bg, fg) = if props.catchup_active {
                        (theme::CHIP_BLUE_BG, theme::CHIP_BLUE_FG)
                    } else {
                        (theme::CHIP_AMBER_BG, theme::CHIP_AMBER_FG)
                    };
                    egui::Frame::none()
                        .fill(bg)
                        .rounding(egui::Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 1.5))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&mode_note)
                                        .color(fg)
                                        .strong()
                                        .size(10.5),
                                )
                                .truncate(),
                            );
                        });
                }
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(
                    egui::RichText::new("SPD")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.label(
                    egui::RichText::new(format!("{:>5.1} km/h", speed_kmh))
                        .monospace()
                        .size(11.0)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("POS")
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{:>6.1}, {:>7.1}, {:>6.1}",
                            state.player_x, state.player_y, state.player_z
                        ))
                        .monospace()
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                    )
                    .truncate(),
                );
            });
            ui.add_space(3.0);
            let (bar, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 3.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 1.5, theme::BG_WELL);
            if frac > 0.0 {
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
        let left_w = 276.0_f32.min(avail * 0.39);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_min_width(left_w);
                    ui.set_max_width(left_w);
                    ui.horizontal(|ui| {
                        mode_pill(ui, mode_label, mode_color);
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
                        ui.allocate_ui_with_layout(
                            egui::vec2(124.0, 30.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(124.0);
                                ui.set_max_width(124.0);
                                ui.label(
                                    egui::RichText::new(clock_text)
                                        .monospace()
                                        .strong()
                                        .size(25.0)
                                        .color(clock_color),
                                )
                                .on_hover_ui(|ui| {
                                    ui.label(clock_hover());
                                });
                            },
                        );
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&ticks_text)
                                        .monospace()
                                        .size(11.0)
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .truncate(),
                            );
                        });
                    });
                },
            );

            let right_w = (avail - left_w - 12.0).max(260.0);
            let gap = 6.0;
            let speed_w = 108.0_f32.min(right_w * 0.24);
            let rem = (right_w - speed_w - gap * 2.0).max(160.0);
            let pos_w = (rem * 0.54).floor();
            let vel_w = rem - pos_w;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                metric_tile(
                    ui,
                    speed_w,
                    "SPEED",
                    format!("{:>5.1}", speed_kmh),
                    Some("km/h"),
                    15.5,
                );
                metric_tile(
                    ui,
                    pos_w,
                    "POSITION",
                    format!(
                        "{:>6.1}, {:>7.1}, {:>6.1}",
                        state.player_x, state.player_y, state.player_z
                    ),
                    None,
                    11.5,
                );
                metric_tile(
                    ui,
                    vel_w,
                    "VELOCITY",
                    format!(
                        "{:>5.2}, {:>5.2}, {:>5.2}",
                        state.velocity_x, state.velocity_y, state.velocity_z
                    ),
                    None,
                    11.5,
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

#[cfg(test)]
mod tests {
    use super::*;
    use tas_shared::{zeroed_boxed, TasMode};

    #[test]
    fn gate_aligned_recorded_tick_drives_now_and_catchup_progress() {
        let mut state = zeroed_boxed();
        state.mode = TasMode::Play as u32;
        state.recorded_count = 1000;
        state.gate_align_rec = 300;
        state.gate_index = 330;
        state.continue_from_frame = 520;
        state.playback_pos = 520;

        assert_eq!(recorded_playback_tick(&state, None), 490);
        let frac = progress_fraction(TasMode::Play, &state, true, None);
        assert!(frac < 0.96, "expected 490/520, got {frac}");

        state.playback_pos = 550;
        assert_eq!(recorded_playback_tick(&state, None), 520);
        assert!((progress_fraction(TasMode::Play, &state, true, None) - 1.0).abs() < 0.001);

        state.gate_index = 0;
        state.playback_pos = 340;
        assert_eq!(recorded_playback_tick(&state, None), 300);
    }

    #[test]
    fn unavailable_hud_clock_never_renders_as_gold_finish_time() {
        let ctx = egui::Context::default();
        let mut state = zeroed_boxed();
        state.race_clock_bits = u32::MAX;
        let props = StatusProps {
            in_game: false,
            catchup_active: false,
            cont_catchup_speed: 256.0,
            cycle_status: Some("Restarting…"),
            finished_at_tick: Some(4600),
            aligned_bases: None,
            compact: true,
        };
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 200.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    status_card(ui, &state, &props);
                });
            },
        );
        let texts: Vec<(String, egui::Color32)> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::epaint::Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    t.override_text_color.unwrap_or_default(),
                )),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|(t, _)| t.contains("--:--.--")),
            "expected placeholder clock when HUD feed unavailable: {texts:?}"
        );
        assert!(
            !texts.iter().any(|(t, _)| t.contains("0:00.00")),
            "unavailable HUD clock must not show 0:00.00: {texts:?}"
        );
        assert!(
            texts.iter().any(|(t, _)| t.contains("Restarting")),
            "compact status must surface cycle_status: {texts:?}"
        );
    }

    #[test]
    fn status_card_positions_and_height_stay_steady_across_live_ticks_and_signs() {
        for (width, compact) in [
            (1100.0_f32, false),
            (780.0_f32, false),
            (720.0_f32, false),
            (848.0_f32, true),
        ] {
            let ctx = egui::Context::default();
            crate::theme::apply_visuals(&ctx);
            let cases = [
                (
                    TasMode::Off,
                    0u32,
                    false,
                    None,
                    [1.2f32, 10.5, 5.1],
                    [0.0f32, 0.0, 0.0],
                    u32::MAX,
                ),
                (
                    TasMode::Play,
                    9,
                    false,
                    None,
                    [1.2, 10.5, 5.1],
                    [0.02, 0.01, 0.01],
                    0.09f32.to_bits(),
                ),
                (
                    TasMode::Play,
                    99,
                    false,
                    None,
                    [-519.2, -1401.6, -53.6],
                    [-0.12, -0.25, -0.09],
                    0.99f32.to_bits(),
                ),
                (
                    TasMode::Play,
                    100,
                    false,
                    None,
                    [519.2, -1401.6, 53.6],
                    [-0.29, -0.15, -0.14],
                    10.45f32.to_bits(),
                ),
                (
                    TasMode::Play,
                    1000,
                    false,
                    None,
                    [-999.9, -1999.9, -999.9],
                    [-0.31, -0.20, -0.11],
                    65.45f32.to_bits(),
                ),
                (
                    TasMode::Play,
                    450,
                    true,
                    Some("Restarting…"),
                    [-12.3, -1200.4, 4.5],
                    [-0.10, -0.10, -0.10],
                    4.50f32.to_bits(),
                ),
                (
                    TasMode::Play,
                    460,
                    true,
                    Some("Watching replay…"),
                    [12.3, 1200.4, -4.5],
                    [0.10, 0.10, 0.10],
                    4.60f32.to_bits(),
                ),
            ];
            let mut baseline_height: Option<f32> = None;
            let mut baseline_speed_x: Option<f32> = None;
            let mut baseline_pos_x: Option<f32> = None;
            let mut baseline_vel_x: Option<f32> = None;
            let mut baseline_spd_y: Option<f32> = None;
            for (mode, tick, catchup, cycle_status, pos, vel, clock_bits) in cases {
                let mut state = zeroed_boxed();
                state.mode = mode as u32;
                state.recorded_count = 1000;
                state.playback_pos = tick;
                state.continue_from_frame = if catchup { 600 } else { 0 };
                state.player_x = pos[0];
                state.player_y = pos[1];
                state.player_z = pos[2];
                state.velocity_x = vel[0];
                state.velocity_y = vel[1];
                state.velocity_z = vel[2];
                state.race_clock_bits = clock_bits;
                let props = StatusProps {
                    in_game: true,
                    catchup_active: catchup,
                    cont_catchup_speed: 256.0,
                    cycle_status,
                    finished_at_tick: None,
                    aligned_bases: None,
                    compact,
                };
                let mut used_rect = egui::Rect::NOTHING;
                let mut avail_max_x = 0.0_f32;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::none())
                            .show(ctx, |ui| {
                                avail_max_x = ui.max_rect().right();
                                status_card(ui, &state, &props);
                                used_rect = ui.min_rect();
                            });
                    },
                );
                assert!(
                    used_rect.right() <= avail_max_x + 1.0,
                    "width {width} (compact={compact}) overflowed: {} > {}",
                    used_rect.right(),
                    avail_max_x
                );
                let h = used_rect.height();
                if let Some(base_h) = baseline_height {
                    assert!(
                        (h - base_h).abs() <= 0.5,
                        "width {width} (compact={compact}) height jumped from {base_h} to {h} at tick {tick} mode {mode:?}"
                    );
                } else {
                    baseline_height = Some(h);
                }
                let find_pos = |needle: &str| -> Option<egui::Pos2> {
                    output.shapes.iter().find_map(|s| match &s.shape {
                        egui::epaint::Shape::Text(t) if t.galley.text() == needle => Some(t.pos),
                        _ => None,
                    })
                };
                if !compact && width >= 760.0 {
                    let sx = find_pos("SPEED").expect("SPEED tile").x;
                    let px = find_pos("POSITION").expect("POSITION tile").x;
                    let vx = find_pos("VELOCITY").expect("VELOCITY tile").x;
                    if let Some(bsx) = baseline_speed_x {
                        assert!((sx - bsx).abs() <= 0.5, "SPEED x shifted {bsx} -> {sx}");
                        assert!(
                            (px - baseline_pos_x.unwrap()).abs() <= 0.5,
                            "POSITION x shifted"
                        );
                        assert!(
                            (vx - baseline_vel_x.unwrap()).abs() <= 0.5,
                            "VELOCITY x shifted"
                        );
                    } else {
                        baseline_speed_x = Some(sx);
                        baseline_pos_x = Some(px);
                        baseline_vel_x = Some(vx);
                    }
                } else {
                    let sy = find_pos("SPD").expect("SPD label").y;
                    if let Some(bsy) = baseline_spd_y {
                        assert!(
                            (sy - bsy).abs() <= 0.5,
                            "compact SPD y shifted {bsy} -> {sy}"
                        );
                    } else {
                        baseline_spd_y = Some(sy);
                    }
                }
            }
        }
    }
}

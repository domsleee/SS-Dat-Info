use eframe::egui;
use tas_shared::{TasCommand, TasMode};

use crate::panels::timeline::format_game_time;
use crate::recording::RecordingHistory;
use crate::theme;

pub enum Action {
    Send(TasCommand),
    RestartThen(TasCommand),
    Undo,
    Redo,
    SetContinueFrame(u32),
    SetResumeSpeed(f32),
    Log(String),
}

pub struct TransportProps<'a> {
    pub mode: TasMode,
    pub recorded: u32,
    pub current_tick: u32,
    pub timer_anchor: u32,
    pub continue_from: &'a mut u32,
    pub continue_from_text: &'a mut String,
    pub playback_speed: &'a mut f32,
    pub cont_catchup_speed: f32,
    pub history: &'a RecordingHistory,
    pub catchup_active: bool,
    pub cycle_running: bool,
    pub resume_speed: f32,
    pub arming_allowed: bool,
    pub show_inline_undo: bool,
    pub allow_undo_step: bool,
    pub compact: bool,
}

pub(crate) fn arm_refusal(
    command: TasCommand,
    mode: TasMode,
    recorded: u32,
    arming_allowed: bool,
) -> Option<&'static str> {
    match command {
        TasCommand::ArmRec | TasCommand::ArmPlay if mode != TasMode::Off => {
            Some("a recording or replay is running — STOP first")
        }
        TasCommand::ArmPlay if recorded == 0 => Some("nothing is recorded"),
        TasCommand::ArmRec | TasCommand::ArmPlay | TasCommand::ArmContinue if !arming_allowed => {
            Some("enter a level first")
        }
        _ => None,
    }
}

pub(crate) fn resolve_continue_frame(
    text: &mut String,
    continue_from: &mut u32,
    recorded: u32,
) -> Result<u32, String> {
    match parse_continue_frame(text, recorded) {
        Some(parsed) => {
            *continue_from = parsed;
            *text = parsed.to_string();
            Ok(parsed)
        }
        None => Err(format!(
            "From \"{}\" is not a frame number (0..={})",
            text.trim(),
            recorded
        )),
    }
}

fn vertical_rule(ui: &mut egui::Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::BORDER);
}

fn mode_button(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    active: bool,
    accent: egui::Color32,
    enabled: bool,
    compact: bool,
) -> egui::Response {
    let text = if compact {
        label.to_string()
    } else {
        format!("{label}  {shortcut}")
    };
    let fg = if active {
        if enabled {
            theme::TEXT_ON_ACCENT
        } else {
            egui::Color32::WHITE
        }
    } else if !enabled {
        theme::TEXT_MUTED
    } else {
        theme::TEXT_PRIMARY
    };
    let rt = if active {
        egui::RichText::new(text).color(fg).strong()
    } else {
        egui::RichText::new(text).color(fg)
    };
    let mut btn =
        egui::Button::new(rt).min_size(egui::vec2(0.0, if compact { 26.0 } else { 30.0 }));
    if active && enabled {
        btn = btn.fill(accent).stroke(egui::Stroke::new(1.0_f32, accent));
    } else if active {
        let tint = egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 80);
        btn = btn.fill(tint).stroke(egui::Stroke::new(1.5_f32, accent));
    } else {
        btn = btn
            .fill(theme::BG_WELL)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER));
    }
    if active && !enabled {
        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.weak_bg_fill =
                egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 80);
            ui.add_enabled(false, btn)
        })
        .inner
    } else {
        ui.add_enabled(enabled, btn)
    }
}

pub fn show(ui: &mut egui::Ui, props: TransportProps<'_>) -> Vec<Action> {
    let TransportProps {
        mode,
        recorded,
        current_tick,
        timer_anchor,
        continue_from,
        continue_from_text,
        playback_speed,
        cont_catchup_speed,
        history,
        catchup_active,
        cycle_running,
        resume_speed,
        arming_allowed,
        show_inline_undo,
        allow_undo_step,
        compact,
    } = props;
    let mut actions = Vec::new();
    let btn_h = if compact { 26.0 } else { 30.0 };
    let avail_w = ui.available_width();
    let show_nudges =
        !compact && !catchup_active && avail_w >= if show_inline_undo { 940.0 } else { 875.0 };
    let from_w = if recorded == 0 {
        0.0
    } else if show_nudges {
        290.0
    } else {
        176.0
    };
    let cont_w = if compact { 90.0 } else { 120.0 } + from_w;
    let mode_w = if compact { 208.0 } else { 260.0 } + if show_inline_undo { 78.0 } else { 0.0 };
    let short_catchup = catchup_active && avail_w < 385.0;
    let catchup_pill_w = if !catchup_active {
        0.0
    } else if short_catchup {
        112.0
    } else {
        180.0
    };
    let speed_w = 186.0 + catchup_pill_w;
    let multi_row = avail_w < cont_w + mode_w + speed_w + 42.0;
    let narrow_row = avail_w < mode_w + speed_w + 28.0;
    let is_off = mode == TasMode::Off;
    let is_rec = mode == TasMode::Rec;
    let is_play = mode == TasMode::Play;

    let mut render_cont_group = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
        let cont_refusal = arm_refusal(TasCommand::ArmContinue, mode, recorded, arming_allowed);
        let cont_enabled = cont_refusal.is_none();
        let cont_label = if compact {
            "\u{23ED} CONT"
        } else {
            "\u{23ED} Continue  F12"
        };
        let mut cont_btn = egui::Button::new(
            egui::RichText::new(cont_label)
                .color(if cont_enabled {
                    theme::TEXT_ON_ACCENT
                } else {
                    theme::TEXT_MUTED
                })
                .strong(),
        )
        .min_size(egui::vec2(0.0, btn_h))
        .rounding(egui::Rounding::same(6.0));
        if cont_enabled {
            cont_btn = cont_btn.fill(theme::ACCENT_CONT).stroke(egui::Stroke::new(
                if catchup_active { 2.0_f32 } else { 1.0_f32 },
                if catchup_active {
                    theme::CHIP_BLUE_FG
                } else {
                    theme::ACCENT_CONT
                },
            ));
        } else {
            cont_btn = cont_btn
                .fill(theme::BG_WELL)
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE));
        }
        let cont = ui
            .add_enabled(cont_enabled, cont_btn)
            .on_disabled_hover_text(cont_refusal.unwrap_or("Unavailable"))
            .on_hover_text(format!(
                "Continue from the staged frame · catch-up ×{}  (F12)",
                cont_catchup_speed
            ));
        crate::probe::tag(&cont, "transport.cont");
        if cont.clicked() {
            match resolve_continue_frame(continue_from_text, continue_from, recorded) {
                Ok(frame) => {
                    actions.push(Action::SetContinueFrame(frame));
                    actions.push(Action::Log(format!(
                        "Continue recording from frame {} ({}x catch-up)",
                        frame, cont_catchup_speed
                    )));
                    actions.push(Action::RestartThen(TasCommand::ArmContinue));
                }
                Err(reason) => actions.push(Action::Log(format!("CONT ignored: {reason}"))),
            }
        }

        if recorded > 0 {
            let text_valid = parse_continue_frame(continue_from_text, recorded).is_some();
            let stroke_color = if !text_valid {
                theme::ACCENT_ERR
            } else {
                theme::BORDER
            };
            egui::Frame::none()
                .fill(theme::BG_WELL)
                .stroke(egui::Stroke::new(1.0_f32, stroke_color))
                .rounding(egui::Rounding::same(6.0))
                .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            egui::RichText::new("From")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        let mut edit = egui::TextEdit::singleline(continue_from_text)
                            .hint_text("tick")
                            .frame(false);
                        if !text_valid {
                            edit = edit.text_color(theme::CHIP_RED_FG);
                        }
                        let response = ui
                            .add_sized([48.0, btn_h - 6.0], edit)
                            .on_hover_text(if catchup_active {
                                "Frame to continue from on the NEXT CONT (current splice stays fixed)"
                            } else {
                                "Frame tick to splice from (0..=recorded)"
                            });
                        crate::probe::tag(&response, "transport.from");
                        if response.changed() {
                            if let Some(parsed) = parse_continue_frame(continue_from_text, recorded)
                            {
                                *continue_from = parsed;
                            }
                        }
                        if response.lost_focus() {
                            let _ =
                                resolve_continue_frame(continue_from_text, continue_from, recorded);
                        }

                        let raw_val = continue_from_text.trim().parse::<u32>().ok();
                        let (sub_text, sub_color) = if !text_valid {
                            ("invalid".to_string(), theme::CHIP_RED_FG)
                        } else if raw_val.is_some_and(|v| v > recorded) {
                            (format!("\u{2192}{recorded}"), theme::ACCENT_WARN)
                        } else {
                            (
                                format_game_time(*continue_from, timer_anchor),
                                theme::TEXT_SECONDARY,
                            )
                        };
                        ui.label(
                            egui::RichText::new(sub_text)
                                .size(11.0)
                                .color(sub_color)
                                .monospace(),
                        );

                        if show_nudges {
                            for (label, delta) in [("-10", -10i32), ("-1", -1), ("+1", 1), ("+10", 10)]
                            {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(label)
                                                .size(10.0)
                                                .monospace()
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .fill(theme::BG_PANEL)
                                        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                        .min_size(egui::vec2(20.0, 20.0)),
                                    )
                                    .on_hover_text(format!("Shift From by {label} tick(s)"))
                                    .clicked()
                                {
                                    let next = (*continue_from as i64 + delta as i64)
                                        .clamp(0, recorded as i64)
                                        as u32;
                                    *continue_from = next;
                                    *continue_from_text = next.to_string();
                                }
                            }
                        }

                        let snap_target = current_tick.min(recorded);
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Now")
                                        .size(11.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .fill(theme::BG_PANEL)
                                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                                .min_size(egui::vec2(0.0, 20.0)),
                            )
                            .on_hover_text(format!("Set From to current tick ({snap_target})"))
                            .clicked()
                        {
                            *continue_from = snap_target;
                            *continue_from_text = snap_target.to_string();
                        }
                    });
                });
        }
    };

    let render_transport_buttons = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
        let play_refusal = arm_refusal(TasCommand::ArmPlay, mode, recorded, arming_allowed);
        let play = mode_button(
            ui,
            "\u{25B6} Play",
            "F10",
            is_play && !catchup_active,
            theme::ACCENT_PLAY,
            play_refusal.is_none(),
            compact,
        )
        .on_disabled_hover_text(play_refusal.unwrap_or("Unavailable"))
        .on_hover_text("Play the current take from the start (F10)");
        crate::probe::tag(&play, "transport.play");
        if play.clicked() {
            actions.push(Action::RestartThen(TasCommand::ArmPlay));
        }

        let rec_refusal = arm_refusal(TasCommand::ArmRec, mode, recorded, arming_allowed);
        let rec_enabled = rec_refusal.is_none();
        let rec_label = if compact {
            "\u{23FA} Rec"
        } else {
            "\u{23FA} New"
        };
        let rec = mode_button(
            ui,
            rec_label,
            "F9",
            is_rec,
            theme::ACCENT_REC,
            rec_enabled,
            compact,
        )
        .on_disabled_hover_text(rec_refusal.unwrap_or("Unavailable"))
        .on_hover_text("Record a fresh take from the start (F9)");
        crate::probe::tag(&rec, "transport.rec");
        if rec.clicked() {
            actions.push(Action::RestartThen(TasCommand::ArmRec));
        }

        let stop = mode_button(
            ui,
            "\u{23F9} Stop",
            "F11",
            false,
            theme::ACCENT_OFF,
            !is_off || cycle_running,
            compact,
        )
        .on_hover_text("Stop recording or playback (F11 / Space)");
        crate::probe::tag(&stop, "transport.stop");
        if stop.clicked() {
            actions.push(Action::Send(TasCommand::Stop));
        }

        if show_inline_undo {
            vertical_rule(ui, btn_h - 6.0);
            let (undo_clicked, redo_clicked) = undo_redo_buttons(
                ui,
                history,
                allow_undo_step,
                if compact { 26.0 } else { 30.0 },
            );
            if undo_clicked {
                actions.push(Action::Undo);
            }
            if redo_clicked {
                actions.push(Action::Redo);
            }
        }
    };

    let mut render_speed_group = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
        if catchup_active {
            let text = if short_catchup {
                format!("×{} resume:", cont_catchup_speed)
            } else {
                format!("×{} catch-up · resume:", cont_catchup_speed)
            };
            theme::pill(ui, text, theme::CHIP_AMBER_BG, theme::CHIP_AMBER_FG, 11.0);
        }

        let selected = if catchup_active {
            resume_speed
        } else {
            *playback_speed
        };
        egui::Frame::none()
            .fill(theme::BG_PANEL)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .rounding(egui::Rounding::same(6.0))
            .inner_margin(egui::Margin::same(2.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for &spd in &[0.25f32, 0.5, 1.0, 2.0] {
                        let is_sel = (selected - spd).abs() < 0.005;
                        let label = format!("{}×", spd);
                        let fg = if is_sel {
                            egui::Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        };
                        let mut btn = egui::Button::new(
                            egui::RichText::new(&label).monospace().size(11.5).color(fg),
                        )
                        .min_size(egui::vec2(0.0, btn_h - 6.0))
                        .rounding(egui::Rounding::same(4.0));
                        if is_sel {
                            btn = btn
                                .fill(theme::CHIP_BLUE_BG)
                                .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_CONT));
                        } else {
                            btn = btn
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE);
                        }
                        if ui.add(btn).clicked() {
                            if catchup_active {
                                actions.push(Action::SetResumeSpeed(spd));
                            } else {
                                *playback_speed = spd;
                                actions.push(Action::Log(format!("Playback speed: {}x", spd)));
                            }
                        }
                    }
                });
            });
    };

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = if narrow_row { 5.0 } else { 6.0 };
        if !multi_row {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_cont_group(ui, &mut actions);
                vertical_rule(ui, btn_h - 6.0);
                render_transport_buttons(ui, &mut actions);
                vertical_rule(ui, btn_h - 6.0);
                render_speed_group(ui, &mut actions);
            });
        } else if !narrow_row {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_cont_group(ui, &mut actions);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_transport_buttons(ui, &mut actions);
                vertical_rule(ui, btn_h - 6.0);
                render_speed_group(ui, &mut actions);
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                render_cont_group(ui, &mut actions);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                render_transport_buttons(ui, &mut actions);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                render_speed_group(ui, &mut actions);
            });
        }
    });

    actions
}

pub fn undo_redo_buttons(
    ui: &mut egui::Ui,
    history: &RecordingHistory,
    allow_step: bool,
    height: f32,
) -> (bool, bool) {
    let undo_count = if allow_step { history.undo_depth() } else { 0 };
    let redo_count = if allow_step { history.redo_depth() } else { 0 };
    let draw_undo = |ui: &mut egui::Ui| {
        let undo = ui
            .add_enabled(
                undo_count > 0,
                egui::Button::new("\u{21A9}").min_size(egui::vec2(26.0, height)),
            )
            .on_hover_text(if allow_step {
                format!("Undo · {} earlier state(s)  (Ctrl+Z)", undo_count)
            } else {
                "Enter a level to step history".to_string()
            });
        crate::probe::tag(&undo, "transport.undo");
        undo.clicked()
    };
    let draw_redo = |ui: &mut egui::Ui| {
        let redo = ui
            .add_enabled(
                redo_count > 0,
                egui::Button::new("\u{21AA}").min_size(egui::vec2(26.0, height)),
            )
            .on_hover_text(if allow_step {
                format!("Redo · {} later state(s)  (Ctrl+Y)", redo_count)
            } else {
                "Enter a level to step history".to_string()
            });
        crate::probe::tag(&redo, "transport.redo");
        redo.clicked()
    };

    if ui.layout().main_dir() == egui::Direction::RightToLeft {
        let redo_clicked = draw_redo(ui);
        let undo_clicked = draw_undo(ui);
        (undo_clicked, redo_clicked)
    } else {
        let undo_clicked = draw_undo(ui);
        let redo_clicked = draw_redo(ui);
        (undo_clicked, redo_clicked)
    }
}

pub(crate) fn parse_continue_frame(text: &str, recorded: u32) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .map(|v| if recorded > 0 { v.min(recorded) } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::resolve_continue_frame;

    #[test]
    fn arm_refusal_mirrors_button_enablement() {
        use super::arm_refusal;
        use tas_shared::{TasCommand, TasMode};

        for cmd in [
            TasCommand::ArmRec,
            TasCommand::ArmPlay,
            TasCommand::ArmContinue,
        ] {
            assert_eq!(arm_refusal(cmd, TasMode::Off, 100, true), None);
        }
        assert!(arm_refusal(TasCommand::ArmRec, TasMode::Rec, 100, true).is_some());
        assert!(arm_refusal(TasCommand::ArmPlay, TasMode::Play, 100, true).is_some());
        assert_eq!(
            arm_refusal(TasCommand::ArmContinue, TasMode::Rec, 100, true),
            None
        );
        assert!(arm_refusal(TasCommand::ArmPlay, TasMode::Off, 0, true).is_some());
        assert_eq!(
            arm_refusal(TasCommand::ArmContinue, TasMode::Off, 0, true),
            None
        );
        assert_eq!(arm_refusal(TasCommand::ArmRec, TasMode::Off, 0, true), None);
        for cmd in [
            TasCommand::ArmRec,
            TasCommand::ArmPlay,
            TasCommand::ArmContinue,
        ] {
            assert_eq!(
                arm_refusal(cmd, TasMode::Off, 100, false),
                Some("enter a level first")
            );
        }
    }

    #[test]
    fn resolve_continue_frame_refuses_text_and_clamps_numbers() {
        let mut text = "abc".to_string();
        let mut from = 100;
        let err = resolve_continue_frame(&mut text, &mut from, 4696).unwrap_err();
        assert!(err.contains("\"abc\""), "{err}");
        assert_eq!(
            (text.as_str(), from),
            ("abc", 100),
            "the typo stays visible"
        );

        text = " 9000 ".into();
        assert_eq!(resolve_continue_frame(&mut text, &mut from, 4696), Ok(4696));
        assert_eq!((text.as_str(), from), ("4696", 4696));
    }

    #[test]
    fn catchup_speed_controls_stay_within_width_at_supported_sizes() {
        use super::{show, TransportProps};
        use crate::recording::RecordingHistory;
        use eframe::egui;
        use tas_shared::TasMode;

        for (width, compact) in [
            (400.0_f32, true),
            (465.0_f32, true),
            (550.0_f32, true),
            (765.0_f32, false),
            (856.0_f32, false),
            (950.0_f32, false),
        ] {
            for catchup_active in [false, true] {
                for show_inline_undo in [false, true] {
                    let ctx = egui::Context::default();
                    crate::theme::apply_visuals(&ctx);
                    let history = RecordingHistory::new(8);
                    let mut from = 2200;
                    let mut from_text = "2200".to_string();
                    let mut speed = 1.0_f32;
                    let mut used_max_x = 0.0_f32;
                    let mut avail_max_x = 0.0_f32;
                    let _ = ctx.run(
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
                                    let _ = show(
                                        ui,
                                        TransportProps {
                                            mode: TasMode::Play,
                                            recorded: 4696,
                                            current_tick: 1200,
                                            timer_anchor: 300,
                                            continue_from: &mut from,
                                            continue_from_text: &mut from_text,
                                            playback_speed: &mut speed,
                                            cont_catchup_speed: 256.0,
                                            history: &history,
                                            catchup_active,
                                            cycle_running: catchup_active,
                                            resume_speed: 1.0,
                                            arming_allowed: true,
                                            show_inline_undo,
                                            allow_undo_step: true,
                                            compact,
                                        },
                                    );
                                    used_max_x = ui.min_rect().right();
                                });
                        },
                    );
                    assert!(
                        used_max_x <= avail_max_x + 1.0,
                        "width {width} (compact={compact}, catchup={catchup_active}, undo={show_inline_undo}) overflowed: used {used_max_x} > avail {avail_max_x}"
                    );
                }
            }
        }
    }

    #[test]
    fn undo_button_stays_left_of_redo_in_rtl_header() {
        use super::undo_redo_buttons;
        use crate::recording::RecordingHistory;
        use eframe::egui;

        let ctx = egui::Context::default();
        let history = RecordingHistory::new(4);
        crate::probe::clear();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300.0, 60.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let _ = undo_redo_buttons(ui, &history, true, 22.0);
                    });
                });
            },
        );
        let undo_x = crate::probe::rect("transport.undo").unwrap().center().x;
        let redo_x = crate::probe::rect("transport.redo").unwrap().center().x;
        assert!(
            undo_x < redo_x,
            "undo ({undo_x}) must appear left of redo ({redo_x}) even in RTL layout"
        );
    }
}

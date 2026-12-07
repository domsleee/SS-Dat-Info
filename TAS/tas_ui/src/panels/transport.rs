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
    timer_anchor: u32,
) -> Result<u32, String> {
    match parse_continue_frame(text, recorded, timer_anchor) {
        Some(parsed) => {
            *continue_from = parsed;
            *text = parsed.to_string();
            Ok(parsed)
        }
        None => Err(format!(
            "From \"{}\" is not a frame (0..={}) or time (m:ss.cc)",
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
    let show_nudges = !compact && avail_w >= 460.0;
    let show_speed_label = avail_w >= 256.0;
    let from_w = if recorded == 0 {
        0.0
    } else if show_nudges {
        336.0
    } else {
        214.0
    };
    let cont_btn_w = if compact { 82.0 } else { 126.0 };
    let cont_w = cont_btn_w + if recorded > 0 { 6.0 + from_w } else { 0.0 };
    let base_mode_w = if compact { 214.0 } else { 268.0 };
    let undo_w = if show_inline_undo { 82.0 } else { 0.0 };
    let mode_w = base_mode_w + undo_w;
    let speed_w = if show_speed_label { 242.0 } else { 190.0 };
    let multi_row = avail_w < cont_w + mode_w + speed_w + 36.0;
    let narrow_row = avail_w < mode_w + speed_w + 28.0;
    let split_cont_row = recorded > 0 && avail_w < cont_w + 4.0;
    let split_mode_undo = show_inline_undo && avail_w < mode_w + 4.0;
    let is_off = mode == TasMode::Off;
    let is_rec = mode == TasMode::Rec;
    let is_play = mode == TasMode::Play;

    let render_cont_button = |ui: &mut egui::Ui,
                              continue_from: &mut u32,
                              continue_from_text: &mut String,
                              actions: &mut Vec<Action>| {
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
            match resolve_continue_frame(continue_from_text, continue_from, recorded, timer_anchor)
            {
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
    };

    let render_from_pill = |ui: &mut egui::Ui,
                            continue_from: &mut u32,
                            continue_from_text: &mut String| {
        if recorded == 0 {
            return;
        }
        let parsed_now = parse_continue_frame(continue_from_text, recorded, timer_anchor);
        let text_valid = parsed_now.is_some();
        let typing_time = continue_from_text.contains(':') || continue_from_text.contains('.');
        let outer_stroke = if !text_valid {
            theme::ACCENT_ERR
        } else {
            theme::BORDER
        };
        let pill_inner_h = btn_h - 6.0;
        egui::Frame::none()
            .fill(theme::BG_WELL)
            .stroke(egui::Stroke::new(1.0_f32, outer_stroke))
            .rounding(egui::Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(7.0, 2.0))
            .show(ui, |ui| {
                ui.set_height(pill_inner_h);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(
                        egui::RichText::new("From")
                            .size(11.0)
                            .color(theme::TEXT_SECONDARY),
                    );

                    let field_id = ui.id().with("transport_from_input");
                    let focused = ui.memory(|m| m.has_focus(field_id));
                    let input_stroke = if !text_valid {
                        theme::ACCENT_ERR
                    } else if focused {
                        theme::ACCENT_CONT
                    } else {
                        theme::BORDER
                    };
                    let response = egui::Frame::none()
                        .fill(theme::BG_WINDOW)
                        .stroke(egui::Stroke::new(1.0_f32, input_stroke))
                        .rounding(egui::Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(5.0, 2.0))
                        .show(ui, |ui| {
                            let mut edit = egui::TextEdit::singleline(continue_from_text)
                                .id(field_id)
                                .hint_text("tick / 0:15.45")
                                .font(egui::FontId::monospace(12.0))
                                .horizontal_align(egui::Align::Center)
                                .desired_width(56.0)
                                .margin(egui::Margin::ZERO)
                                .frame(false);
                            if !text_valid {
                                edit = edit.text_color(theme::CHIP_RED_FG);
                            }
                            ui.add(edit)
                        })
                        .inner
                        .on_hover_text(if catchup_active {
                            "Frame or race time (e.g. 2200 or 0:15.45) for the NEXT CONT"
                        } else {
                            "Enter a frame (2200) or race time (0:15.45, 15.45, -0:01.50) · Up/Down to nudge (Shift ×10, Ctrl ×100)"
                        });
                    crate::probe::tag(&response, "transport.from");
                    if response.has_focus() {
                        let (enter, up, down, shift, ctrl) = ui.input(|i| {
                            (
                                i.key_pressed(egui::Key::Enter),
                                i.key_pressed(egui::Key::ArrowUp),
                                i.key_pressed(egui::Key::ArrowDown),
                                i.modifiers.shift,
                                i.modifiers.ctrl,
                            )
                        });
                        if enter {
                            let _ = resolve_continue_frame(
                                continue_from_text,
                                continue_from,
                                recorded,
                                timer_anchor,
                            );
                        }
                        let step = if ctrl {
                            100i64
                        } else if shift {
                            10i64
                        } else {
                            1i64
                        };
                        let delta = if up {
                            step
                        } else if down {
                            -step
                        } else {
                            0
                        };
                        if delta != 0 {
                            let base =
                                parse_continue_frame(continue_from_text, recorded, timer_anchor)
                                    .unwrap_or(*continue_from);
                            let next = (base as i64 + delta).clamp(0, recorded as i64) as u32;
                            *continue_from = next;
                            *continue_from_text = next.to_string();
                        }
                    }
                    if response.changed() {
                        if let Some(parsed) =
                            parse_continue_frame(continue_from_text, recorded, timer_anchor)
                        {
                            *continue_from = parsed;
                        }
                    }
                    if response.lost_focus() {
                        let _ = resolve_continue_frame(
                            continue_from_text,
                            continue_from,
                            recorded,
                            timer_anchor,
                        );
                    }

                    let raw_val = (!continue_from_text.trim().starts_with('+'))
                        .then(|| continue_from_text.trim().parse::<u32>().ok())
                        .flatten();
                    let (sub_text, sub_color) = if !text_valid {
                        ("invalid".to_string(), theme::CHIP_RED_FG)
                    } else if typing_time {
                        (
                            format!("{}t", parsed_now.unwrap_or(*continue_from)),
                            theme::CHIP_BLUE_FG,
                        )
                    } else if raw_val.is_some_and(|v| v > recorded) {
                        (format!("\u{2192}{recorded}"), theme::ACCENT_WARN)
                    } else {
                        (
                            format_game_time(*continue_from, timer_anchor),
                            theme::TEXT_SECONDARY,
                        )
                    };
                    let time_resp = ui
                        .allocate_ui_with_layout(
                            egui::vec2(54.0, pill_inner_h),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.set_min_width(54.0);
                                ui.set_max_width(54.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(sub_text)
                                            .size(11.0)
                                            .color(sub_color)
                                            .monospace(),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                            },
                        )
                        .inner
                        .on_hover_cursor(egui::CursorIcon::Text)
                        .on_hover_text("Click to type a race time (e.g. 0:15.45 or 15.45)");
                    if time_resp.clicked() {
                        let formatted = format_game_time(*continue_from, timer_anchor);
                        let char_len = formatted.chars().count();
                        *continue_from_text = formatted;
                        ui.memory_mut(|m| m.request_focus(field_id));
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), field_id) {
                            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(char_len),
                            )));
                            state.store(ui.ctx(), field_id);
                        }
                    }

                    if show_nudges {
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                            let shift_held = ui.input(|i| i.modifiers.shift);
                            for (label, delta) in
                                [("-10", -10i64), ("-1", -1), ("+1", 1), ("+10", 10)]
                            {
                                let step = if shift_held { delta * 10 } else { delta };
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
                                        .min_size(egui::vec2(18.0, 20.0)),
                                    )
                                    .on_hover_text(format!(
                                        "Shift From by {label} tick(s) (hold Shift for ×10)"
                                    ))
                                    .clicked()
                                {
                                    let next = (*continue_from as i64 + step)
                                        .clamp(0, recorded as i64)
                                        as u32;
                                    *continue_from = next;
                                    *continue_from_text = next.to_string();
                                }
                            }
                        });
                    }

                    let snap_target = current_tick.min(recorded);
                    let (snap_label, snap_hover) = if mode == TasMode::Off {
                        (
                            "End",
                            format!("Set From to end of recording ({snap_target}t)"),
                        )
                    } else {
                        (
                            "Now",
                            format!("Set From to current playback tick ({snap_target}t)  (F8)"),
                        )
                    };
                    ui.scope(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
                        let snap = ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(snap_label)
                                        .size(11.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .fill(theme::BG_PANEL)
                                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER))
                                .min_size(egui::vec2(34.0, 20.0)),
                            )
                            .on_hover_text(snap_hover);
                        crate::probe::tag(&snap, "transport.snap");
                        if snap.clicked() {
                            *continue_from = snap_target;
                            *continue_from_text = snap_target.to_string();
                        }
                    });
                });
            });
    };

    let render_undo_group = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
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
    };

    let render_transport_buttons =
        |ui: &mut egui::Ui, actions: &mut Vec<Action>, include_undo: bool| {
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

            if include_undo {
                vertical_rule(ui, btn_h - 6.0);
                render_undo_group(ui, actions);
            }
        };

    let mut render_speed_group = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
        if show_speed_label {
            let label_resp = ui.allocate_ui_with_layout(
                egui::vec2(48.0, btn_h - 6.0),
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.set_min_width(48.0);
                    ui.set_max_width(48.0);
                    if catchup_active {
                        egui::Frame::none()
                            .fill(theme::CHIP_AMBER_BG)
                            .rounding(egui::Rounding::same(4.0))
                            .inner_margin(egui::Margin::symmetric(0.0, 2.0))
                            .show(ui, |ui| {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        egui::RichText::new("Resume")
                                            .size(10.0)
                                            .strong()
                                            .color(theme::CHIP_AMBER_FG),
                                    );
                                });
                            })
                            .response
                    } else {
                        ui.label(
                            egui::RichText::new("Speed")
                                .size(10.5)
                                .color(theme::TEXT_MUTED),
                        )
                    }
                },
            );
            if catchup_active {
                label_resp.response.on_hover_text(format!(
                    "Catching up at ×{} — choose the speed to resume recording at",
                    cont_catchup_speed
                ));
            }
        }

        let selected = if catchup_active {
            resume_speed
        } else {
            *playback_speed
        };
        let speed_stroke = if catchup_active {
            theme::ACCENT_WARN
        } else {
            theme::BORDER_SUBTLE
        };
        egui::Frame::none()
            .fill(theme::BG_PANEL)
            .stroke(egui::Stroke::new(1.0_f32, speed_stroke))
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
                                .fill(if catchup_active {
                                    theme::CHIP_AMBER_BG
                                } else {
                                    theme::CHIP_BLUE_BG
                                })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if catchup_active {
                                        theme::ACCENT_WARN
                                    } else {
                                        theme::ACCENT_CONT
                                    },
                                ));
                        } else {
                            btn = btn
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE);
                        }
                        let resp = ui.add(btn).on_hover_text(if catchup_active {
                            format!(
                                "Resume recording at {spd}× after ×{} catch-up",
                                cont_catchup_speed
                            )
                        } else {
                            format!("Playback speed {spd}×")
                        });
                        if resp.clicked() {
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
                render_cont_button(ui, continue_from, continue_from_text, &mut actions);
                render_from_pill(ui, continue_from, continue_from_text);
                vertical_rule(ui, btn_h - 6.0);
                render_transport_buttons(ui, &mut actions, show_inline_undo);
                vertical_rule(ui, btn_h - 6.0);
                render_speed_group(ui, &mut actions);
            });
        } else if !narrow_row {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_cont_button(ui, continue_from, continue_from_text, &mut actions);
                render_from_pill(ui, continue_from, continue_from_text);
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_transport_buttons(ui, &mut actions, show_inline_undo);
                vertical_rule(ui, btn_h - 6.0);
                render_speed_group(ui, &mut actions);
            });
        } else {
            if split_cont_row {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    render_cont_button(ui, continue_from, continue_from_text, &mut actions);
                    if split_mode_undo {
                        vertical_rule(ui, btn_h - 6.0);
                        render_undo_group(ui, &mut actions);
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    render_from_pill(ui, continue_from, continue_from_text);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    render_cont_button(ui, continue_from, continue_from_text, &mut actions);
                    render_from_pill(ui, continue_from, continue_from_text);
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                render_transport_buttons(ui, &mut actions, show_inline_undo && !split_mode_undo);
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

fn parse_time_offset_ticks(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if !trimmed.contains(':') && !trimmed.contains('.') {
        return None;
    }
    let (neg, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    if body.is_empty() || body.starts_with('+') || body.starts_with('-') {
        return None;
    }
    let (minutes, sec_part): (i64, &str) = match body.split_once(':') {
        Some((m_str, s_str)) => {
            if m_str.is_empty() || s_str.is_empty() || s_str.contains(':') {
                return None;
            }
            if !m_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (m_str.parse::<i64>().ok()?, s_str)
        }
        None => (0, body),
    };
    let (secs, cs): (i64, i64) = match sec_part.split_once('.') {
        Some((s_str, frac_str)) => {
            if s_str.is_empty() || frac_str.is_empty() || frac_str.len() > 2 {
                return None;
            }
            if !s_str.bytes().all(|b| b.is_ascii_digit())
                || !frac_str.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let s = s_str.parse::<i64>().ok()?;
            let mut f = frac_str.parse::<i64>().ok()?;
            if frac_str.len() == 1 {
                f *= 10;
            }
            (s, f)
        }
        None => {
            if sec_part.is_empty() || !sec_part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (sec_part.parse::<i64>().ok()?, 0)
        }
    };
    if body.contains(':') && secs >= 60 {
        return None;
    }
    let ticks_per_sec = crate::recording::TAS_TICKS_PER_SECOND as i64;
    let total = minutes
        .checked_mul(60 * ticks_per_sec)?
        .checked_add(secs.checked_mul(ticks_per_sec)?)?
        .checked_add(cs)?;
    Some(if neg { -total } else { total })
}

pub(crate) fn parse_continue_frame(text: &str, recorded: u32, timer_anchor: u32) -> Option<u32> {
    let trimmed = text.trim();
    if !trimmed.starts_with('+') {
        if let Ok(v) = trimmed.parse::<u32>() {
            return Some(if recorded > 0 { v.min(recorded) } else { 0 });
        }
    }
    let offset = parse_time_offset_ticks(trimmed)?;
    let frame = (timer_anchor as i64).checked_add(offset)?;
    Some(if recorded > 0 {
        frame.clamp(0, recorded as i64) as u32
    } else {
        0
    })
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
        let err = resolve_continue_frame(&mut text, &mut from, 4696, 655).unwrap_err();
        assert!(err.contains("\"abc\""), "{err}");
        assert_eq!(
            (text.as_str(), from),
            ("abc", 100),
            "the typo stays visible"
        );

        text = " 9000 ".into();
        assert_eq!(
            resolve_continue_frame(&mut text, &mut from, 4696, 655),
            Ok(4696)
        );
        assert_eq!((text.as_str(), from), ("4696", 4696));
    }

    #[test]
    fn resolve_continue_frame_accepts_race_times_and_rejects_malformed_times() {
        let mut from = 0;
        for (input, want) in [
            ("0:15.45", 2200),
            ("15.45", 2200),
            ("15.4", 2195),
            ("0:15", 2155),
            ("0:00.00", 655),
            ("-0:01.50", 505),
            ("-1.50", 505),
            ("-9:00.00", 0),
            ("9:00.00", 4696),
        ] {
            let mut text = input.to_string();
            assert_eq!(
                resolve_continue_frame(&mut text, &mut from, 4696, 655),
                Ok(want),
                "input {input:?}"
            );
            assert_eq!(from, want);
        }
        for bad in [
            "", "+5", "-5", "+0:05", "0:60.00", "0:15.123", "1:2:3", "0:", ":15", "abc",
        ] {
            let mut text = bad.to_string();
            let prev = from;
            assert!(
                resolve_continue_frame(&mut text, &mut from, 4696, 655).is_err(),
                "input {bad:?} must be refused"
            );
            assert_eq!(from, prev);
        }
    }

    #[test]
    fn catchup_speed_controls_stay_within_width_at_supported_sizes() {
        use super::{show, TransportProps};
        use crate::recording::RecordingHistory;
        use eframe::egui;
        use tas_shared::TasMode;

        for (width, compact) in [
            (244.0_f32, true),
            (280.0_f32, true),
            (320.0_f32, true),
            (400.0_f32, true),
            (465.0_f32, true),
            (550.0_f32, true),
            (765.0_f32, false),
            (856.0_f32, false),
            (950.0_f32, false),
            (1020.0_f32, false),
            (1180.0_f32, false),
        ] {
            for use_theme in [false, true] {
                for catchup_active in [false, true] {
                    for show_inline_undo in [false, true] {
                        let ctx = egui::Context::default();
                        if use_theme {
                            crate::theme::apply_visuals(&ctx);
                        }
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
                            "width {width} (theme={use_theme}, compact={compact}, catchup={catchup_active}, undo={show_inline_undo}) overflowed: used {used_max_x} > avail {avail_max_x}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn toggling_catchup_never_shifts_transport_buttons() {
        use super::{show, TransportProps};
        use crate::recording::RecordingHistory;
        use eframe::egui;
        use tas_shared::TasMode;

        for (width, compact) in [
            (400.0_f32, true),
            (550.0_f32, true),
            (765.0_f32, false),
            (860.0_f32, false),
            (980.0_f32, false),
            (1180.0_f32, false),
        ] {
            for show_inline_undo in [false, true] {
                let measure = |catchup_active: bool| {
                    let ctx = egui::Context::default();
                    crate::theme::apply_visuals(&ctx);
                    let history = RecordingHistory::new(8);
                    let mut from = 2200;
                    let mut from_text = "2200".to_string();
                    let mut speed = 1.0_f32;
                    let mut total_h = 0.0_f32;
                    crate::probe::clear();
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
                                    total_h = ui.min_rect().height();
                                });
                        },
                    );
                    (
                        total_h,
                        crate::probe::rect("transport.cont").unwrap(),
                        crate::probe::rect("transport.play").unwrap(),
                        crate::probe::rect("transport.rec").unwrap(),
                        crate::probe::rect("transport.stop").unwrap(),
                    )
                };
                let (h0, c0, p0, r0, s0) = measure(false);
                let (h1, c1, p1, r1, s1) = measure(true);
                assert!(
                    (h0 - h1).abs() <= 0.5,
                    "width {width} (undo={show_inline_undo}) height shifted {h0} -> {h1}"
                );
                for (name, a, b) in [
                    ("cont", c0, c1),
                    ("play", p0, p1),
                    ("rec", r0, r1),
                    ("stop", s0, s1),
                ] {
                    assert!(
                        (a.min.x - b.min.x).abs() <= 0.5 && (a.min.y - b.min.y).abs() <= 0.5,
                        "width {width} (undo={show_inline_undo}) {name} moved from {:?} to {:?}",
                        a.min,
                        b.min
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

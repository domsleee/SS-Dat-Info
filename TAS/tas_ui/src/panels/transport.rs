use eframe::egui;
use tas_shared::{TasCommand, TasMode};

use crate::panels::timeline::format_game_time;
use crate::recording::RecordingHistory;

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

fn lit(text: &str, active: bool, color: egui::Color32) -> egui::RichText {
    let text = egui::RichText::new(text);
    if active {
        text.color(color).strong()
    } else {
        text
    }
}

pub fn show(ui: &mut egui::Ui, props: TransportProps<'_>) -> Vec<Action> {
    let TransportProps {
        mode,
        recorded,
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
    } = props;
    let mut actions = Vec::new();

    ui.horizontal(|ui| {
        let is_off = mode == TasMode::Off;
        let is_rec = mode == TasMode::Rec;
        let is_play = mode == TasMode::Play;

        let rec_refusal = arm_refusal(TasCommand::ArmRec, mode, recorded, arming_allowed);
        let rec_text = lit("\u{23FA} REC", is_rec, egui::Color32::from_rgb(255, 80, 80));
        let rec = ui
            .add_enabled(rec_refusal.is_none(), egui::Button::new(rec_text))
            .on_disabled_hover_text(rec_refusal.unwrap_or("Unavailable"))
            .on_hover_text("Record (F9)");
        crate::probe::tag(&rec, "transport.rec");
        if rec.clicked() {
            actions.push(Action::RestartThen(TasCommand::ArmRec));
        }

        let play_refusal = arm_refusal(TasCommand::ArmPlay, mode, recorded, arming_allowed);
        let play_text = lit(
            "\u{25B6} PLAY",
            is_play && !catchup_active,
            egui::Color32::from_rgb(80, 200, 80),
        );
        let play = ui
            .add_enabled(play_refusal.is_none(), egui::Button::new(play_text))
            .on_disabled_hover_text(play_refusal.unwrap_or("Unavailable"))
            .on_hover_text("Play (F10)");
        crate::probe::tag(&play, "transport.play");
        if play.clicked() {
            actions.push(Action::RestartThen(TasCommand::ArmPlay));
        }

        let stop = ui
            .add_enabled(!is_off || cycle_running, egui::Button::new("\u{23F9} STOP"))
            .on_hover_text("Stop (F11 / Space)");
        crate::probe::tag(&stop, "transport.stop");
        if stop.clicked() {
            actions.push(Action::Send(TasCommand::Stop));
        }

        ui.separator();

        let cont_refusal = arm_refusal(TasCommand::ArmContinue, mode, recorded, arming_allowed);
        let cont_text = lit(
            "\u{23ED} CONT",
            catchup_active,
            egui::Color32::from_rgb(80, 200, 80),
        );
        let cont = ui
            .add_enabled(cont_refusal.is_none(), egui::Button::new(cont_text))
            .on_disabled_hover_text(cont_refusal.unwrap_or("Unavailable"))
            .on_hover_text(format!(
                "Continue from a specific frame · catch-up ×{}  (F12)",
                cont_catchup_speed
            ));
        crate::probe::tag(&cont, "transport.cont");
        if cont.clicked() {
            match resolve_continue_frame(continue_from_text, continue_from, recorded) {
                Ok(frame) => {
                    actions.push(Action::Log(format!(
                        "Continue recording from frame {} ({}x catch-up)",
                        frame, cont_catchup_speed
                    )));
                    actions.push(Action::SetContinueFrame(frame));
                    actions.push(Action::RestartThen(TasCommand::ArmContinue));
                }
                Err(reason) => actions.push(Action::Log(format!("CONT ignored: {reason}"))),
            }
        }

        if recorded > 0 {
            ui.label("from:");
            ui.vertical(|ui| {
                let text_valid = parse_continue_frame(continue_from_text, recorded).is_some();
                let mut edit = egui::TextEdit::singleline(continue_from_text).hint_text("frame");
                if !text_valid {
                    edit = edit.text_color(egui::Color32::from_rgb(255, 110, 110));
                }
                let response = ui.add_sized([72.0, 22.0], edit);
                crate::probe::tag(&response, "transport.from");
                if response.changed() {
                    if let Some(parsed) = parse_continue_frame(continue_from_text, recorded) {
                        *continue_from = parsed;
                    }
                }
                if response.lost_focus() {
                    let _ = resolve_continue_frame(continue_from_text, continue_from, recorded);
                }
                let past_end = *continue_from > recorded;
                let (sub_text, color) = if !text_valid {
                    (
                        "invalid frame".to_string(),
                        egui::Color32::from_rgb(255, 100, 100),
                    )
                } else if past_end {
                    (
                        format!("past end · {}", recorded),
                        egui::Color32::from_rgb(217, 123, 92),
                    )
                } else {
                    (
                        format_game_time(*continue_from, timer_anchor),
                        egui::Color32::from_gray(140),
                    )
                };
                ui.label(
                    egui::RichText::new(sub_text)
                        .size(9.0)
                        .color(color)
                        .monospace(),
                );
            });
        }

        ui.separator();

        let undo_count = history.undo_depth();
        let undo = ui
            .add_enabled(undo_count > 0, egui::Button::new("\u{21A9}"))
            .on_hover_text(format!("Undo · {} earlier state(s)  (Ctrl+Z)", undo_count));
        crate::probe::tag(&undo, "transport.undo");
        if undo.clicked() {
            actions.push(Action::Undo);
        }
        let redo_count = history.redo_depth();
        let redo = ui
            .add_enabled(redo_count > 0, egui::Button::new("\u{21AA}"))
            .on_hover_text(format!("Redo · {} later state(s)  (Ctrl+Y)", redo_count));
        crate::probe::tag(&redo, "transport.redo");
        if redo.clicked() {
            actions.push(Action::Redo);
        }

        ui.separator();

        let selected = if catchup_active {
            resume_speed
        } else {
            *playback_speed
        };
        for &spd in &[0.25f32, 0.5, 1.0, 2.0] {
            let label = format!("{}x", spd);
            let btn = egui::Button::new(&label);
            let btn = if (selected - spd).abs() < 0.005 {
                btn.fill(egui::Color32::from_rgb(70, 70, 120))
            } else {
                btn
            };
            if ui.add(btn).clicked() {
                if catchup_active {
                    actions.push(Action::SetResumeSpeed(spd));
                } else {
                    *playback_speed = spd;
                    actions.push(Action::Log(format!("Playback speed: {}x", spd)));
                }
            }
        }
        if catchup_active {
            ui.label(
                egui::RichText::new(format!("catching up {}x…", cont_catchup_speed))
                    .color(egui::Color32::from_rgb(200, 160, 60)),
            );
        }
    });

    actions
}

fn parse_continue_frame(text: &str, recorded: u32) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .map(|v| if recorded > 0 { v.min(recorded) } else { 0 })
}

#[cfg(test)]
mod tests {
    use tas_shared::TasMode;

    #[test]
    fn arm_refusal_mirrors_button_enablement() {
        use super::arm_refusal;
        use tas_shared::TasCommand;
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
        use super::resolve_continue_frame;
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
}

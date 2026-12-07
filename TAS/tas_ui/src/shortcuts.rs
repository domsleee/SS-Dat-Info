use eframe::egui;
use tas_shared::TasCommand;

use crate::panels::{status, timeline, transport};
use crate::{win32, TasApp};

pub(crate) fn compute_global_key_edges<const N: usize>(
    now: [bool; N],
    prev: &mut [bool; N],
) -> [bool; N] {
    let mut edges = [false; N];
    for i in 0..N {
        edges[i] = now[i] && !prev[i];
        prev[i] = now[i];
    }
    edges
}

impl TasApp {
    pub(crate) fn mark_continue_frame(&mut self, source: &str) -> Vec<transport::Action> {
        let Some(shared) = self.conn.shared.as_ref() else {
            return vec![transport::Action::Log(format!(
                "{source} ignored: not connected to the game"
            ))];
        };
        let state = shared.state();
        let recorded = state.recorded_count;
        if recorded == 0 {
            return vec![transport::Action::Log(format!(
                "{source} ignored: nothing is recorded"
            ))];
        }
        let aligned_bases = {
            let (pb, rb) = self.view.drift.tracker.window.bases();
            (rb > 0).then_some((pb as u32, rb as u32))
        };
        let tick = match state.mode_enum() {
            tas_shared::TasMode::Play => status::recorded_playback_tick(state, aligned_bases),
            tas_shared::TasMode::Rec | tas_shared::TasMode::Off => recorded,
        }
        .min(recorded);
        let timer_anchor = self.current_timer_anchor();
        let time_str = timeline::format_game_time(tick, timer_anchor);
        vec![
            transport::Action::SetContinueFrame(tick),
            transport::Action::Log(format!("{source}: From = {tick}t ({time_str})")),
        ]
    }

    pub(crate) fn poll_global_shortcuts(&mut self) -> Vec<transport::Action> {
        let [f8, f9, f10, f11, f12] = if self.host.uses_latched_global_keys() {
            let latched = self.host.take_latched_global_keys();
            std::array::from_fn(|i| (latched & (1u8 << i)) != 0)
        } else {
            let now: [bool; 5] = [
                win32::VK_F8,
                win32::VK_F9,
                win32::VK_F10,
                win32::VK_F11,
                win32::VK_F12,
            ]
            .map(|vk| self.host.key_is_down(vk));
            compute_global_key_edges(now, &mut self.view.prev_global_keys)
        };
        if !(f8 || f9 || f10 || f11 || f12) {
            return Vec::new();
        }

        let Some(game_pid) = self.conn.game_pid_for_shortcuts(self.host.as_ref()) else {
            return Vec::new();
        };
        if self.host.foreground_pid() != Some(game_pid) {
            return Vec::new();
        }

        let mut actions = Vec::new();
        if f8 {
            actions.extend(self.mark_continue_frame("Global F8 (in-game)"));
        }
        if f9 {
            actions.extend(self.shortcut_arm("Global F9 (in-game): REC", TasCommand::ArmRec));
        }
        if f10 {
            actions.extend(self.shortcut_arm("Global F10 (in-game): PLAY", TasCommand::ArmPlay));
        }
        if f11 {
            actions.push(transport::Action::Send(TasCommand::Stop));
            actions.push(transport::Action::Log("Global F11 (in-game): STOP".into()));
        }
        if f12 {
            actions
                .extend(self.shortcut_arm("Global F12 (in-game): CONT", TasCommand::ArmContinue));
        }
        actions
    }

    pub(crate) fn shortcut_arm(
        &mut self,
        source: &str,
        command: TasCommand,
    ) -> Vec<transport::Action> {
        let (mode, recorded) = match self.conn.shared.as_ref() {
            Some(shared) => (shared.state().mode_enum(), shared.recorded_count_volatile()),
            None => {
                return vec![transport::Action::Log(format!(
                    "{source} ignored: not connected to the game"
                ))]
            }
        };
        if let Some(reason) = transport::arm_refusal(command, mode, recorded, self.arming_allowed())
        {
            return vec![transport::Action::Log(format!(
                "{source} ignored: {reason}"
            ))];
        }
        let mut actions = Vec::new();
        if command == TasCommand::ArmContinue {
            let timer_anchor = self.current_timer_anchor();
            match transport::resolve_continue_frame(
                &mut self.view.continue_from_text,
                &mut self.view.continue_from_frame,
                recorded,
                timer_anchor,
            ) {
                Ok(frame) => actions.push(transport::Action::SetContinueFrame(frame)),
                Err(reason) => {
                    return vec![transport::Action::Log(format!(
                        "{source} ignored: {reason}"
                    ))]
                }
            }
        }
        actions.push(transport::Action::Log(source.to_string()));
        actions.push(transport::Action::RestartThen(command));
        actions
    }

    #[cfg(test)]
    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) -> Vec<transport::Action> {
        self.handle_shortcuts_with_focus(ctx, false)
    }

    pub(crate) fn handle_shortcuts_with_focus(
        &mut self,
        ctx: &egui::Context,
        prior_keyboard_focus: bool,
    ) -> Vec<transport::Action> {
        let mut actions = Vec::new();

        let wants_keyboard = prior_keyboard_focus || ctx.wants_keyboard_input();

        let (zoom_in, zoom_out, save, open) = ctx.input(|input| {
            let ctrl = input.modifiers.ctrl || input.modifiers.mac_cmd;
            let save = ctrl && input.key_pressed(egui::Key::S);
            let open = ctrl && input.key_pressed(egui::Key::O);

            if input.key_pressed(egui::Key::F5) {
                if self.conn.shared.is_none() {
                    actions.push(transport::Action::Log(
                        "Shortcut: F5 ignored: not connected to the game".into(),
                    ));
                } else if !self.arming_allowed() {
                    actions.push(transport::Action::Log(
                        "Shortcut: F5 ignored: enter a level first".into(),
                    ));
                } else {
                    actions.push(transport::Action::Log("Shortcut: F5 restart".into()));
                    actions.push(transport::Action::Send(TasCommand::Restart));
                }
            }

            if input.key_pressed(egui::Key::F8) {
                actions.extend(self.mark_continue_frame("Shortcut: F8"));
            }

            if input.key_pressed(egui::Key::F9) {
                actions.extend(self.shortcut_arm("Shortcut: F9 REC", TasCommand::ArmRec));
            }

            if input.key_pressed(egui::Key::F10) {
                actions.extend(self.shortcut_arm("Shortcut: F10 PLAY", TasCommand::ArmPlay));
            }

            if input.key_pressed(egui::Key::F11) {
                actions.push(transport::Action::Send(TasCommand::Stop));
                actions.push(transport::Action::Log("Shortcut: F11 STOP".into()));
            }

            if input.key_pressed(egui::Key::F12) {
                actions.extend(self.shortcut_arm("Shortcut: F12 CONT", TasCommand::ArmContinue));
            }

            if wants_keyboard {
                return (false, false, save, open);
            }

            if input.key_pressed(egui::Key::Space) {
                actions.push(transport::Action::Send(TasCommand::Stop));
                actions.push(transport::Action::Log("Shortcut: Space STOP".into()));
            }

            let ctrl_z_raw = input.events.iter().any(|e| {
                matches!(e,
                    egui::Event::Key { key: egui::Key::Z, pressed: true, modifiers, .. }
                    if (modifiers.ctrl || modifiers.mac_cmd) && !modifiers.shift
                )
            });
            if ctrl_z_raw {
                actions.push(transport::Action::Undo);
                actions.push(transport::Action::Log("Shortcut: Ctrl+Z Undo".into()));
            }

            for ev in input.events.iter() {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = ev
                {
                    if !(modifiers.ctrl || modifiers.mac_cmd) {
                        continue;
                    }
                    match key {
                        egui::Key::H => self.settings.show_history = !self.settings.show_history,
                        egui::Key::L => self.settings.show_log = !self.settings.show_log,
                        _ => {}
                    }
                }
            }

            let ctrl_redo_raw = input.events.iter().any(|e| {
                matches!(e,
                    egui::Event::Key { key: egui::Key::Y, pressed: true, modifiers, .. }
                    if modifiers.ctrl || modifiers.mac_cmd
                )
            }) || input.events.iter().any(|e| {
                matches!(e,
                    egui::Event::Key { key: egui::Key::Z, pressed: true, modifiers, .. }
                    if (modifiers.ctrl || modifiers.mac_cmd) && modifiers.shift
                )
            });
            if ctrl_redo_raw {
                actions.push(transport::Action::Redo);
                actions.push(transport::Action::Log("Shortcut: Redo".into()));
            }

            if save {
                actions.push(transport::Action::Log("Shortcut: Ctrl+S Save".into()));
            }

            if open {
                actions.push(transport::Action::Log("Shortcut: Ctrl+O Open".into()));
            }

            (
                !ctrl
                    && (input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals)),
                !ctrl && input.key_pressed(egui::Key::Minus),
                save,
                open,
            )
        });

        let total = self
            .conn
            .shared
            .as_ref()
            .map(|s| s.recorded_count_volatile())
            .filter(|&n| n > 0);
        if zoom_in {
            self.view.timeline.zoom_center(0.8, total);
        }
        if zoom_out {
            self.view.timeline.zoom_center(1.25, total);
        }
        if save {
            self.save_recording_flow();
        }
        if open {
            self.load_recording_flow();
        }

        actions
    }
}

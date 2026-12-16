use eframe::egui;
use tas_shared::TasSharedState;

use crate::theme;

pub fn show(ui: &mut egui::Ui, state: &TasSharedState) {
    ui.label(
        egui::RichText::new("HOOKS")
            .size(10.0)
            .strong()
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(2.0);
    egui::Grid::new("hooks_grid")
        .num_columns(2)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            hook_row(ui, "cycle cave", state.cycle_cave_hooked);
            hook_row(ui, "key-handler cave", state.key_handler_cave_hooked);
            hook_row(ui, "observer cave", state.observer_cave_hooked);
            hook_row(ui, "tick cave", state.tick_cave_hooked);
            hook_row(ui, "replay capture", state.replay_capture_hooked);
        });

    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("POINTERS")
            .size(10.0)
            .strong()
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(format!("Replay  0x{:08X}", state.replay_ptr))
            .monospace()
            .size(11.0)
            .color(theme::TEXT_SECONDARY),
    );
    ui.label(
        egui::RichText::new(format!("Player  0x{:08X}", state.player_ptr))
            .monospace()
            .size(11.0)
            .color(theme::TEXT_SECONDARY),
    );
}

fn hook_row(ui: &mut egui::Ui, name: &str, hooked: u32) {
    let (icon, color) = if hooked == 1 {
        ("OK", theme::ACCENT_PLAY)
    } else {
        ("--", theme::ACCENT_REC)
    };
    ui.label(egui::RichText::new(icon).monospace().strong().color(color));
    ui.label(
        egui::RichText::new(name)
            .size(11.5)
            .color(theme::TEXT_PRIMARY),
    );
    ui.end_row();
}

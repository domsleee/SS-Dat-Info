use eframe::egui;

use crate::theme;
use crate::ui_log::UiLog;

fn is_dll_noise(line: &str) -> bool {
    (line.contains("] [DLL]") || line.contains("] [DLL:DBG]"))
        && !line.contains("[DLL:ERR]")
        && !line.contains("[DLL:WARN]")
}

pub fn line_color(line: &str) -> egui::Color32 {
    if line.contains("[DLL:ERR]")
        || line.contains("aborted:")
        || line.contains("refused:")
        || line.contains("failed")
        || line.contains("DRIFT")
        || line.contains("MISMATCH")
    {
        theme::CHIP_RED_FG
    } else if line.contains("[DLL:WARN]") || line.contains("WARNING:") || line.contains("ignored:")
    {
        theme::CHIP_AMBER_FG
    } else if is_dll_noise(line) {
        theme::TEXT_MUTED
    } else if line.contains("CONT splice")
        || line.contains("Finished")
        || line.contains("Saved")
        || line.contains("History restore:")
    {
        theme::CHIP_GREEN_FG
    } else {
        theme::TEXT_PRIMARY
    }
}

pub fn show(ui: &mut egui::Ui, log: &mut UiLog, show_dll: &mut bool) {
    let mut clear_clicked = false;
    let mut copy_clicked = false;
    let visible_count = log
        .lines()
        .iter()
        .filter(|line| *show_dll || !is_dll_noise(line))
        .count();

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Log")
                .strong()
                .size(12.5)
                .color(theme::TEXT_PRIMARY),
        );
        ui.add_space(4.0);

        egui::Frame::none()
            .fill(theme::BG_WINDOW)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
            .rounding(egui::Rounding::same(5.0))
            .inner_margin(egui::Margin::same(2.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (label, value) in [("Events", false), ("All (+DLL)", true)] {
                        let active = *show_dll == value;
                        let btn = egui::Button::new(egui::RichText::new(label).size(10.5).color(
                            if active {
                                egui::Color32::WHITE
                            } else {
                                theme::TEXT_SECONDARY
                            },
                        ))
                        .fill(if active {
                            theme::BG_WELL
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .stroke(if active {
                            egui::Stroke::new(1.0_f32, theme::BORDER)
                        } else {
                            egui::Stroke::NONE
                        })
                        .min_size(egui::vec2(0.0, 18.0));
                        if ui.add(btn).clicked() {
                            *show_dll = value;
                        }
                    }
                });
            });

        ui.label(
            egui::RichText::new(format!("{} lines", visible_count))
                .size(10.5)
                .color(theme::TEXT_MUTED),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(egui::Button::new("Clear").min_size(egui::vec2(0.0, 20.0)))
                .clicked()
            {
                clear_clicked = true;
            }
            if ui
                .add(egui::Button::new("Copy").min_size(egui::vec2(0.0, 20.0)))
                .on_hover_text("Copy visible log lines to clipboard")
                .clicked()
            {
                copy_clicked = true;
            }
        });
    });

    if copy_clicked {
        let text: Vec<&str> = log
            .lines()
            .iter()
            .filter(|line| *show_dll || !is_dll_noise(line))
            .map(String::as_str)
            .collect();
        ui.ctx().copy_text(text.join("\n"));
    }
    if clear_clicked {
        log.clear();
    }

    ui.add_space(4.0);

    egui::Frame::none()
        .fill(theme::BG_WINDOW)
        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
        .show(ui, |ui| {
            let visible: Vec<&str> = log
                .lines()
                .iter()
                .filter(|line| *show_dll || !is_dll_noise(line))
                .map(String::as_str)
                .collect();
            if visible.is_empty() {
                ui.label(
                    egui::RichText::new("No log entries yet.")
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                );
                return;
            }
            ui.spacing_mut().item_spacing.y = 2.0;
            let row_h = ui.fonts(|f| f.row_height(&egui::FontId::monospace(10.5)));
            egui::ScrollArea::vertical()
                .id_salt("log_scroll")
                .stick_to_bottom(true)
                .auto_shrink(false)
                .show_rows(ui, row_h, visible.len(), |ui, range| {
                    for &line in &visible[range] {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(line)
                                    .monospace()
                                    .size(10.5)
                                    .color(line_color(line)),
                            )
                            .truncate(),
                        );
                    }
                });
        });
}

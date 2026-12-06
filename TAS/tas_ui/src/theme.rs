use eframe::egui;
use tas_shared::TasMode;

pub const BG_WINDOW: egui::Color32 = egui::Color32::from_rgb(14, 17, 23);
pub const BG_PANEL: egui::Color32 = egui::Color32::from_rgb(18, 22, 30);
pub const BG_CARD: egui::Color32 = egui::Color32::from_rgb(23, 28, 39);
pub const BG_WELL: egui::Color32 = egui::Color32::from_rgb(29, 36, 49);
pub const BG_HOVER: egui::Color32 = egui::Color32::from_rgb(38, 47, 64);
pub const BG_ACTIVE: egui::Color32 = egui::Color32::from_rgb(46, 57, 77);

pub const BORDER: egui::Color32 = egui::Color32::from_rgb(42, 52, 69);
pub const BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(32, 40, 54);

pub const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(232, 237, 245);
pub const TEXT_SECONDARY: egui::Color32 = egui::Color32::from_rgb(155, 166, 184);
pub const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(108, 119, 138);
pub const TEXT_ON_ACCENT: egui::Color32 = egui::Color32::from_rgb(11, 16, 24);

pub const ACCENT_CONT: egui::Color32 = egui::Color32::from_rgb(76, 141, 246);
pub const ACCENT_PLAY: egui::Color32 = egui::Color32::from_rgb(63, 185, 112);
pub const ACCENT_REC: egui::Color32 = egui::Color32::from_rgb(229, 83, 75);
pub const ACCENT_OFF: egui::Color32 = egui::Color32::from_rgb(130, 142, 160);
pub const ACCENT_GOLD: egui::Color32 = egui::Color32::from_rgb(240, 180, 76);
pub const ACCENT_WARN: egui::Color32 = egui::Color32::from_rgb(235, 158, 62);
pub const ACCENT_ERR: egui::Color32 = egui::Color32::from_rgb(224, 68, 68);

pub const CHIP_GREEN_BG: egui::Color32 = egui::Color32::from_rgb(22, 50, 35);
pub const CHIP_GREEN_FG: egui::Color32 = egui::Color32::from_rgb(120, 220, 156);
pub const CHIP_AMBER_BG: egui::Color32 = egui::Color32::from_rgb(56, 42, 20);
pub const CHIP_AMBER_FG: egui::Color32 = egui::Color32::from_rgb(245, 188, 92);
pub const CHIP_RED_BG: egui::Color32 = egui::Color32::from_rgb(64, 24, 26);
pub const CHIP_RED_FG: egui::Color32 = egui::Color32::from_rgb(248, 134, 130);
pub const CHIP_BLUE_BG: egui::Color32 = egui::Color32::from_rgb(25, 47, 82);
pub const CHIP_BLUE_FG: egui::Color32 = egui::Color32::from_rgb(147, 191, 255);

pub const CLEAR_COLOR: [f32; 4] = [14.0 / 255.0, 17.0 / 255.0, 23.0 / 255.0, 1.0];

pub fn mode_color(mode: TasMode, catchup: bool) -> egui::Color32 {
    if catchup {
        ACCENT_CONT
    } else {
        match mode {
            TasMode::Off => ACCENT_OFF,
            TasMode::Rec => ACCENT_REC,
            TasMode::Play => ACCENT_PLAY,
        }
    }
}

fn load_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut prop_candidates = vec![
        std::path::PathBuf::from(r"C:\Windows\Fonts\Inter-Regular-slnt=0.ttf"),
        std::path::PathBuf::from(r"C:\Windows\Fonts\Inter-Regular.ttf"),
    ];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let user_fonts = std::path::PathBuf::from(local).join(r"Microsoft\Windows\Fonts");
        prop_candidates.push(user_fonts.join("Inter-Regular-slnt=0.ttf"));
        prop_candidates.push(user_fonts.join("Inter-Regular.ttf"));
    }
    prop_candidates.push(std::path::PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"));
    for path in prop_candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts
                .font_data
                .insert("ui_sans".to_owned(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.insert(0, "ui_sans".to_owned());
            }
            break;
        }
    }
    let mono_candidates = [r"C:\Windows\Fonts\consola.ttf"];
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("ui_mono".to_owned(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.insert(0, "ui_mono".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
}

pub fn apply_visuals(ctx: &egui::Context) {
    load_system_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.panel_fill = BG_WINDOW;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = egui::Color32::from_rgb(10, 13, 18);
    visuals.faint_bg_color = BG_PANEL;
    visuals.code_bg_color = BG_WELL;
    visuals.window_rounding = egui::Rounding::same(8.0);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, BORDER);
    visuals.menu_rounding = egui::Rounding::same(6.0);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 6.0),
        blur: 18.0,
        spread: 0.0,
        color: egui::Color32::from_black_alpha(130),
    };
    visuals.selection.bg_fill = egui::Color32::from_rgba_unmultiplied(76, 141, 246, 70);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, ACCENT_CONT);

    let r5 = egui::Rounding::same(5.0);
    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = r5;

    visuals.widgets.inactive.bg_fill = BG_WELL;
    visuals.widgets.inactive.weak_bg_fill = BG_WELL;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = r5;

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(76, 94, 124));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.widgets.hovered.rounding = r5;

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.weak_bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT_CONT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.widgets.active.rounding = r5;

    visuals.widgets.open.bg_fill = BG_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_HOVER;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT_CONT);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    visuals.widgets.open.rounding = r5;

    ctx.set_visuals_of(egui::Theme::Dark, visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(10.0);
    ctx.set_style(style);
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(egui::Rounding::same(8.0))
        .inner_margin(egui::Margin::symmetric(12.0, 9.0))
}

pub fn compact_card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(9.0, 6.0))
}

pub fn well_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(BG_WELL)
        .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(9.0, 6.0))
}

pub fn status_pill(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    dot_color: egui::Color32,
    bg: egui::Color32,
    fg: egui::Color32,
    size: f32,
) -> egui::Response {
    egui::Frame::none()
        .fill(bg)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dot_rect, _) =
                    ui.allocate_exact_size(egui::vec2(7.0, size), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.2, dot_color);
                ui.label(
                    egui::RichText::new(text.into())
                        .color(fg)
                        .strong()
                        .size(size),
                );
            });
        })
        .response
}

pub fn pill(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    bg: egui::Color32,
    fg: egui::Color32,
    size: f32,
) -> egui::Response {
    egui::Frame::none()
        .fill(bg)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text.into())
                    .color(fg)
                    .strong()
                    .size(size),
            )
        })
        .response
}

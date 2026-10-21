use crate::config::ThemeMode;
use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};

pub const ACCENT: Color32 = Color32::from_rgb(96, 165, 250);
pub const SUCCESS: Color32 = Color32::from_rgb(112, 188, 154);
pub const WARNING: Color32 = Color32::from_rgb(214, 164, 92);
pub const DANGER: Color32 = Color32::from_rgb(226, 112, 112);
pub const MUTED: Color32 = Color32::from_rgb(140, 150, 162);

pub fn apply(context: &egui::Context, mode: ThemeMode) {
    let theme = match mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    };
    context.set_theme(match mode {
        ThemeMode::Dark => egui::ThemePreference::Dark,
        ThemeMode::Light => egui::ThemePreference::Light,
    });
    let mut style = (*context.style_of(theme)).clone();
    style.visuals = match mode {
        ThemeMode::Dark => dark(),
        ThemeMode::Light => light(),
    };
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(9.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.indent = 16.0;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.5, FontFamily::Monospace),
    );
    context.set_style_of(theme, style);
}

fn dark() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(22, 26, 32);
    visuals.window_fill = Color32::from_rgb(28, 33, 40);
    visuals.extreme_bg_color = Color32::from_rgb(15, 18, 23);
    visuals.faint_bg_color = Color32::from_rgb(33, 39, 47);
    visuals.code_bg_color = Color32::from_rgb(19, 23, 29);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(96, 165, 250, 70);
    visuals.selection.stroke.color = ACCENT;
    visuals.hyperlink_color = ACCENT;
    visuals.window_stroke.color = Color32::from_rgb(52, 61, 72);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(28, 33, 40);
    visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(48, 56, 66);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(37, 43, 52);
    visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(52, 61, 72);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(45, 53, 64);
    visuals.widgets.hovered.bg_stroke.color = ACCENT;
    visuals.widgets.active.bg_fill = Color32::from_rgb(53, 63, 76);
    visuals.widgets.active.bg_stroke.color = ACCENT;
    visuals
}

fn light() -> egui::Visuals {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = Color32::from_rgb(246, 247, 249);
    visuals.window_fill = Color32::from_rgb(255, 255, 255);
    visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
    visuals.faint_bg_color = Color32::from_rgb(238, 241, 245);
    visuals.code_bg_color = Color32::from_rgb(242, 244, 247);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(37, 99, 235, 55);
    visuals.selection.stroke.color = Color32::from_rgb(37, 99, 235);
    visuals.hyperlink_color = Color32::from_rgb(37, 99, 235);
    visuals.window_stroke.color = Color32::from_rgb(210, 215, 222);
    visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(210, 215, 222);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(255, 255, 255);
    visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(204, 211, 220);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(240, 244, 250);
    visuals.widgets.hovered.bg_stroke.color = Color32::from_rgb(37, 99, 235);
    visuals.widgets.active.bg_fill = Color32::from_rgb(228, 237, 250);
    visuals.widgets.active.bg_stroke.color = Color32::from_rgb(37, 99, 235);
    visuals
}

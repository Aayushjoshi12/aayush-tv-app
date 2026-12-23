//! Dark theme: near-black background (#050508), red accent, soft cards.

use egui::{Color32, FontFamily, FontId, Rounding, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x05, 0x05, 0x08);
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(0x0A, 0x0A, 0x10);
pub const SURFACE: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x14);
pub const CARD: Color32 = Color32::from_rgb(0x14, 0x14, 0x1D);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x28);
pub const BORDER: Color32 = Color32::from_rgb(0x24, 0x24, 0x33);
pub const ACCENT: Color32 = Color32::from_rgb(0xE5, 0x09, 0x14);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0x2A, 0x2A);
pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF2, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0x9A, 0x9A, 0xAD);
pub const GOLD: Color32 = Color32::from_rgb(0xF5, 0xC5, 0x18);
pub const GREEN: Color32 = Color32::from_rgb(0x2E, 0xCC, 0x71);

pub const RADIUS: f32 = 12.0;
pub const SIDEBAR_WIDTH: f32 = 228.0;
pub const CARD_WIDTH: f32 = 172.0;
pub const POSTER_HEIGHT: f32 = 258.0; // 2:3 poster
pub const CARD_HEIGHT: f32 = POSTER_HEIGHT + 58.0;

pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(0x03, 0x03, 0x05);
    visuals.faint_bg_color = SURFACE;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = ACCENT_BRIGHT;
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.rounding = Rounding::same(9.0);
        w.expansion = 0.0;
    }
    visuals.window_rounding = Rounding::same(RADIUS);
    visuals.menu_rounding = Rounding::same(9.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(26.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
    ]
    .into_iter()
    .collect();
    ctx.set_style(style);
}

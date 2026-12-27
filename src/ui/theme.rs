//! Colours, sizes and fonts of the app. One unit is one pixel at normal text size.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Theme, Visuals, vec2,
};
use std::sync::Arc;

pub const BACKGROUND: Color32 = Color32::from_rgb(20, 18, 24);
/// Sidebar and queue.
pub const BACKGROUND_ALT: Color32 = Color32::from_rgb(15, 13, 19);
pub const FOREGROUND: Color32 = Color32::from_rgb(230, 224, 233);
pub const MUTED: Color32 = Color32::from_rgb(190, 183, 197);
pub const PRIMARY: Color32 = Color32::from_rgb(208, 188, 255);
/// Text on the primary colour.
pub const ON_PRIMARY: Color32 = Color32::from_rgb(56, 30, 114);
pub const SURFACE: Color32 = Color32::from_rgb(43, 41, 48);
/// Cards and groups of settings.
pub const CARD_FILL: Color32 = Color32::from_rgb(33, 31, 38);
pub const CARD_HOVER: Color32 = Color32::from_rgb(54, 52, 59);
/// Chosen items, and buttons under the pointer.
pub const SELECTED: Color32 = Color32::from_rgb(74, 68, 88);
pub const ON_SELECTED: Color32 = Color32::from_rgb(232, 222, 248);
pub const BORDER: Color32 = Color32::from_rgb(73, 69, 79);
/// Chosen part of a control, and borders of the controls that are off.
pub const SEGMENT: Color32 = Color32::from_rgb(64, 62, 69);
pub const OUTLINE: Color32 = Color32::from_rgb(147, 143, 153);
pub const ERROR: Color32 = Color32::from_rgb(242, 130, 122);
pub const SUCCESS: Color32 = Color32::from_rgb(125, 211, 145);
pub const WARNING: Color32 = Color32::from_rgb(255, 184, 107);
pub const LOGIN_ERROR: Color32 = Color32::from_rgb(255, 180, 171);
/// Stars given by the user.
pub const STAR: Color32 = Color32::from_rgb(255, 243, 191);
const SCROLL_BAR: Color32 = Color32::from_rgb(67, 60, 82);
const SCROLL_BAR_HOVER: Color32 = Color32::from_rgb(104, 94, 128);
pub const WHITE: Color32 = Color32::WHITE;

/// Sizes of the texts.
pub const SM: f32 = 13.0;
pub const MD: f32 = 14.0;
pub const LG: f32 = 16.0;
pub const XL: f32 = 18.0;
pub const XXL: f32 = 20.0;
pub const TITLE: f32 = 24.0;

/// Weights of the texts.
pub const NORMAL: f32 = 400.0;
pub const MEDIUM: f32 = 500.0;
pub const SEMIBOLD: f32 = 600.0;
pub const BOLD: f32 = 700.0;

/// Gives a colour an opacity from 0 to 1.
pub fn alpha(color: Color32, opacity: f32) -> Color32 {
    color.gamma_multiply(opacity)
}

/// Mixes two colours; 0 is the first one and 1 the second one.
pub fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    from.lerp_to_gamma(to, amount)
}

/// Lightens or darkens a colour, like the CSS filter `brightness`.
pub fn brightness(color: Color32, factor: f32) -> Color32 {
    let channel = |value: u8| (f32::from(value) * factor).min(255.0) as u8;
    Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
}

/// Applies the fonts and the style to the window.
pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let inter = FontData::from_static(include_bytes!("../../assets/Inter.ttf"));
    fonts.font_data.insert("Inter".into(), Arc::new(inter));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["Inter".into()]);
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.override_text_color = Some(FOREGROUND);
    visuals.selection.bg_fill = Color32::from_rgb(79, 55, 139);
    visuals.selection.stroke = Stroke::new(1.0, WHITE);
    visuals.text_cursor.stroke = Stroke::new(1.5, FOREGROUND);
    // Scroll bars are plain rectangles without a background.
    visuals.extreme_bg_color = Color32::TRANSPARENT;
    for (widget, color) in [
        (&mut visuals.widgets.inactive, SCROLL_BAR),
        (&mut visuals.widgets.hovered, SCROLL_BAR_HOVER),
        (&mut visuals.widgets.active, SCROLL_BAR_HOVER),
    ] {
        widget.bg_fill = color;
        widget.corner_radius = CornerRadius::ZERO;
    }
    ctx.set_visuals_of(Theme::Dark, visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(0.0, 0.0);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 12.0;
        style.spacing.scroll.bar_inner_margin = 0.0;
        style.spacing.scroll.bar_outer_margin = 0.0;
        style.spacing.scroll.handle_min_length = 32.0;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.4;
        style.animation_time = 0.15;
    });
}

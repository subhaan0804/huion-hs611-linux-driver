//! Colours, spacing and text sizes for both themes.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, Visuals,
};
use inkdeck_core::config;

pub const SPACING: f32 = 8.0;
pub const RADIUS: u8 = 8;

/// Colours for the drawings, which the toolkit's own styles do not cover.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Behind the cards.
    pub background: Color32,
    pub accent: Color32,
    /// For text on top of `accent`.
    pub on_accent: Color32,
    /// For large areas in the accent colour.
    pub accent_faint: Color32,
    pub body: Color32,
    pub surface: Color32,
    pub control: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub warning: Color32,
}

const DARK: Palette = Palette {
    background: Color32::from_rgb(0x12, 0x14, 0x18),
    accent: Color32::from_rgb(0x6f, 0xb1, 0xfc),
    on_accent: Color32::from_rgb(0x0b, 0x1a, 0x2b),
    accent_faint: Color32::from_rgb(0x24, 0x38, 0x50),
    body: Color32::from_rgb(0x2a, 0x2d, 0x34),
    surface: Color32::from_rgb(0x1e, 0x21, 0x27),
    control: Color32::from_rgb(0x3d, 0x42, 0x4c),
    outline: Color32::from_rgb(0x5d, 0x64, 0x72),
    text: Color32::from_rgb(0xe8, 0xea, 0xef),
    text_weak: Color32::from_rgb(0xa6, 0xad, 0xba),
    warning: Color32::from_rgb(0xf5, 0xc0, 0x6a),
};

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(0xe9, 0xec, 0xf1),
    accent: Color32::from_rgb(0x1f, 0x66, 0xc1),
    on_accent: Color32::WHITE,
    accent_faint: Color32::from_rgb(0xd6, 0xe6, 0xf9),
    body: Color32::from_rgb(0xdf, 0xe3, 0xea),
    surface: Color32::from_rgb(0xfb, 0xfc, 0xfd),
    control: Color32::from_rgb(0xff, 0xff, 0xff),
    outline: Color32::from_rgb(0x8d, 0x96, 0xa5),
    text: Color32::from_rgb(0x1b, 0x1f, 0x27),
    text_weak: Color32::from_rgb(0x56, 0x5e, 0x6c),
    warning: Color32::from_rgb(0x8f, 0x56, 0x00),
};

pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark(), &DARK));
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light(), &LIGHT));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(SPACING, SPACING);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.slider_width = 140.0;
        let sizes = [
            (TextStyle::Heading, 20.0),
            (TextStyle::Body, 14.5),
            (TextStyle::Button, 14.5),
            (TextStyle::Small, 12.5),
        ];
        for (text_style, size) in sizes {
            style
                .text_styles
                .insert(text_style, FontId::new(size, FontFamily::Proportional));
        }
    });
}

fn visuals(mut visuals: Visuals, palette: &Palette) -> Visuals {
    // Without binning every glyph sits on whole pixels, so each letter looks the same everywhere
    // and text is as crisp as in native apps. With it, the same letter is drawn at four
    // fractional offsets, which reads as uneven, slightly blurry text at this size.
    visuals.text_options.subpixel_binning = false;
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    // Text boxes, which would otherwise be invisible on the light cards.
    visuals.extreme_bg_color = palette.background;
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke = Stroke::new(1.0, palette.on_accent);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(palette.text_weak);
    let radius = CornerRadius::same(RADIUS - 2);
    let widgets = &mut visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = radius;
    }
    widgets.noninteractive.fg_stroke.color = palette.text;
    widgets.inactive.fg_stroke.color = palette.text;
    widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
    visuals
}

pub fn preference(theme: config::Theme) -> egui::ThemePreference {
    match theme {
        config::Theme::System => egui::ThemePreference::System,
        config::Theme::Dark => egui::ThemePreference::Dark,
        config::Theme::Light => egui::ThemePreference::Light,
    }
}

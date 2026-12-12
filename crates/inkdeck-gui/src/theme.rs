//! Colours, spacing and text sizes for both themes.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Theme, Visuals,
};
use eframe::epaint::text::{HintingTarget, SmoothHinting};
use inkdeck_core::config;

pub const SPACING: f32 = 8.0;
pub const RADIUS: u8 = 6;
/// The family of titles, one weight above the text.
pub const TITLE: &str = "title";

/// Colours for the drawings, which the toolkit's own styles do not cover.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Behind the cards.
    pub background: Color32,
    pub accent: Color32,
    /// Behind a chosen option, with `on_accent` on it.
    pub fill: Color32,
    /// For text on top of `fill`.
    pub on_accent: Color32,
    /// For large areas in the accent colour.
    pub accent_faint: Color32,
    pub body: Color32,
    pub surface: Color32,
    pub control: Color32,
    /// The edges of cards and the lines between rows.
    pub hairline: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub warning: Color32,
}

const DARK: Palette = Palette {
    background: Color32::from_rgb(0x17, 0x18, 0x1a),
    accent: Color32::from_rgb(0x6c, 0xa3, 0xd9),
    fill: Color32::from_rgb(0x2f, 0x5f, 0x91),
    on_accent: Color32::WHITE,
    accent_faint: Color32::from_rgb(0x25, 0x33, 0x43),
    body: Color32::from_rgb(0x27, 0x29, 0x2c),
    surface: Color32::from_rgb(0x1f, 0x20, 0x23),
    control: Color32::from_rgb(0x2e, 0x30, 0x34),
    hairline: Color32::from_rgb(0x33, 0x35, 0x39),
    outline: Color32::from_rgb(0x55, 0x58, 0x5e),
    text: Color32::from_rgb(0xe4, 0xe5, 0xe7),
    text_weak: Color32::from_rgb(0x9b, 0x9e, 0xa4),
    warning: Color32::from_rgb(0xe0, 0xb0, 0x66),
};

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(0xee, 0xef, 0xf0),
    accent: Color32::from_rgb(0x24, 0x5f, 0x9c),
    fill: Color32::from_rgb(0x2a, 0x66, 0xa3),
    on_accent: Color32::WHITE,
    accent_faint: Color32::from_rgb(0xdb, 0xe6, 0xf2),
    body: Color32::from_rgb(0xe2, 0xe4, 0xe7),
    surface: Color32::from_rgb(0xfb, 0xfb, 0xfc),
    control: Color32::from_rgb(0xff, 0xff, 0xff),
    hairline: Color32::from_rgb(0xd5, 0xd7, 0xdb),
    outline: Color32::from_rgb(0xa9, 0xad, 0xb4),
    text: Color32::from_rgb(0x1d, 0x1f, 0x22),
    text_weak: Color32::from_rgb(0x5a, 0x5e, 0x65),
    warning: Color32::from_rgb(0x8a, 0x55, 0x00),
};

pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark(), &DARK));
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light(), &LIGHT));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(SPACING, SPACING);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.slider_width = 150.0;
        style.spacing.slider_rail_height = 4.0;
        style.visuals.slider_trailing_fill = true;
        let sizes = [
            (TextStyle::Heading, 18.0),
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

/// Fira Sans, built in so that the app looks the same everywhere (`fonts/OFL.txt`). The
/// toolkit's own font stays behind it for symbols it does not have.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let faces: [(&str, &[u8]); 2] = [
        ("fira", include_bytes!("../fonts/FiraSans-Regular.ttf")),
        (
            "fira-medium",
            include_bytes!("../fonts/FiraSans-Medium.ttf"),
        ),
    ];
    for (name, bytes) in faces {
        let mut data = FontData::from_static(bytes);
        // Light hinting snaps only the horizontal strokes, so letter spacing stays as designed.
        data.tweak.hinting_target = HintingTarget::Smooth(SmoothHinting {
            light: true,
            ..SmoothHinting::default()
        });
        fonts.font_data.insert(name.into(), Arc::new(data));
    }
    let family = fonts.families.entry(FontFamily::Proportional).or_default();
    family.insert(0, "fira".into());
    let mut title = family.clone();
    title.insert(0, "fira-medium".into());
    fonts.families.insert(FontFamily::Name(TITLE.into()), title);
    fonts
}

fn visuals(mut visuals: Visuals, palette: &Palette) -> Visuals {
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    // Text boxes, which would otherwise be invisible on the light cards.
    visuals.extreme_bg_color = palette.background;
    visuals.selection.bg_fill = palette.fill;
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
    visuals.slider_trailing_fill = true;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.hairline);
    // Slider tracks and empty tick boxes, which have to show on a card.
    widgets.inactive.bg_fill = palette.outline.gamma_multiply(0.7);
    widgets.inactive.weak_bg_fill = palette.control;
    widgets.inactive.bg_stroke = Stroke::new(1.0, palette.hairline);
    widgets.hovered.bg_fill = palette.body;
    widgets.hovered.weak_bg_fill = palette.body;
    widgets.hovered.bg_stroke = Stroke::new(1.0, palette.outline);
    // Nothing grows when the pointer is over it.
    for widget in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
        widget.expansion = 0.0;
    }
    visuals
}

pub fn preference(theme: config::Theme) -> egui::ThemePreference {
    match theme {
        config::Theme::System => egui::ThemePreference::System,
        config::Theme::Dark => egui::ThemePreference::Dark,
        config::Theme::Light => egui::ThemePreference::Light,
    }
}

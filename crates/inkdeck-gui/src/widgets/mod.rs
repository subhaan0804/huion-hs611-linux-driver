//! Controls shared by the pages.

pub mod action_editor;
pub mod curve_editor;
pub mod rect_editor;

use eframe::egui::{
    self, Button, FontFamily, FontId, Frame, Margin, Response, RichText, Stroke, Ui,
};
use inkdeck_core::geometry::Rect;

use crate::theme::{self, RADIUS};

/// A titled box that fills the available width.
pub fn card<R>(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    panel(ui, |ui| {
        ui.label(heading(title));
        contents(ui)
    })
}

/// The box of a card, for one that lays out its own title row.
pub fn panel<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = theme::palette(ui);
    Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.hairline))
        .corner_radius(RADIUS)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui)
        })
        .inner
}

pub fn heading(title: &str) -> RichText {
    let family = FontFamily::Name(theme::TITLE.into());
    RichText::new(title).font(FontId::new(15.0, family))
}

/// Gap between the columns of a page.
pub const GUTTER: f32 = 12.0;

/// Centres a page in the window and stops it from stretching past `max_width`.
pub fn column<R>(ui: &mut Ui, max_width: f32, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let available = ui.available_width();
    let width = available.min(max_width);
    ui.horizontal_top(|ui| {
        ui.add_space((available - width) / 2.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            contents(ui)
        })
        .inner
    })
    .inner
}

/// A button that stays highlighted while `on`. Unlike a selectable label, it always looks like
/// something that can be clicked.
pub fn toggle(ui: &mut Ui, on: bool, label: &str) -> Response {
    ui.add(Button::new(label).selected(on))
}

/// Converts a rectangle in fractions of `outer` to screen coordinates.
pub fn place(outer: egui::Rect, r: Rect) -> egui::Rect {
    let size = outer.size();
    egui::Rect::from_min_size(
        outer.min + egui::vec2(r.x as f32 * size.x, r.y as f32 * size.y),
        egui::vec2(r.w as f32 * size.x, r.h as f32 * size.y),
    )
}

/// The largest rectangle with this ratio of width to height that fits, centred in `outer`.
pub fn fit_inside(outer: egui::Rect, ratio: f32) -> egui::Rect {
    let width = outer.width().min(outer.height() * ratio);
    egui::Rect::from_center_size(outer.center(), egui::vec2(width, width / ratio))
}

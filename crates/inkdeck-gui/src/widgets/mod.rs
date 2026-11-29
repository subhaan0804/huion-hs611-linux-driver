//! Controls shared by the pages.

pub mod action_editor;
pub mod curve_editor;
pub mod rect_editor;

use eframe::egui::{self, Button, Frame, Margin, Response, Ui};
use inkdeck_core::geometry::Rect;

use crate::theme::{self, RADIUS};

/// A titled box that fills the available width.
pub fn card<R>(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let palette = theme::palette(ui);
    Frame::new()
        .fill(palette.surface)
        .corner_radius(RADIUS)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(title);
            contents(ui)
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

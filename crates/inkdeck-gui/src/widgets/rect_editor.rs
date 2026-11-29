//! A rectangle that can be dragged and resized inside another one.

use eframe::egui::{self, CursorIcon, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};
use inkdeck_core::geometry::Rect;

use super::place;
use crate::area::{self, Corner};
use crate::theme;

const HANDLE_SIZE: f32 = 12.0;

/// Edits `r`, given in fractions of `outer`, keeping `ratio` if there is one. Draws only the
/// rectangle itself.
pub fn show(ui: &mut Ui, salt: &str, outer: egui::Rect, r: &mut Rect, ratio: Option<f64>) {
    let id = ui.scope_id().with(salt);
    let palette = theme::palette(ui);
    let to_local = |delta: Vec2| {
        (
            f64::from(delta.x / outer.width()),
            f64::from(delta.y / outer.height()),
        )
    };

    let body = ui.interact(place(outer, *r), id, Sense::drag());
    if body.dragged() {
        let (dx, dy) = to_local(body.drag_delta());
        *r = area::translate(*r, dx, dy);
    }
    body.on_hover_cursor(CursorIcon::Grab);

    // The handles come after the body, so that they win where the two overlap.
    let mut active = None;
    for corner in Corner::ALL {
        let handle = handle_rect(place(outer, *r), corner);
        let response = ui.interact(handle, id.with(corner), Sense::drag());
        if response.dragged() {
            let (dx, dy) = to_local(response.drag_delta());
            *r = area::resize(*r, corner, dx, dy, ratio);
        }
        if response.hovered() || response.dragged() {
            active = Some(corner);
        }
        response.on_hover_cursor(if corner.is_left() == corner.is_top() {
            CursorIcon::ResizeNwSe
        } else {
            CursorIcon::ResizeNeSw
        });
    }

    let rect = place(outer, *r);
    let painter = ui.painter();
    let stroke = Stroke::new(2.0, palette.accent);
    painter.rect(
        rect,
        4,
        palette.accent.gamma_multiply(0.22),
        stroke,
        StrokeKind::Inside,
    );
    for corner in Corner::ALL {
        let fill = if active == Some(corner) {
            palette.accent
        } else {
            palette.control
        };
        painter.rect(
            handle_rect(rect, corner),
            3,
            fill,
            stroke,
            StrokeKind::Inside,
        );
    }
}

fn handle_rect(rect: egui::Rect, corner: Corner) -> egui::Rect {
    let x = if corner.is_left() {
        rect.left()
    } else {
        rect.right()
    };
    let y = if corner.is_top() {
        rect.top()
    } else {
        rect.bottom()
    };
    egui::Rect::from_center_size(Pos2::new(x, y), Vec2::splat(HANDLE_SIZE))
}

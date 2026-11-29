//! Edits the pressure curve by dragging its two control points.

use eframe::egui::{Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use inkdeck_core::pipeline::curve::bezier;

use super::fit_inside;
use crate::theme::{self, RADIUS};

const HANDLE_RADIUS: f32 = 7.0;
const SEGMENTS: usize = 64;

/// `input` is the current pressure, shown as a dot on the curve.
pub fn show(ui: &mut Ui, curve: &mut [f64; 4], input: Option<f64>, size: f32) {
    let palette = theme::palette(ui);
    let (response, painter) = ui.allocate_painter(Vec2::splat(size), Sense::hover());
    // Some layouts give out more width than was asked for.
    let plot = fit_inside(response.rect.shrink(HANDLE_RADIUS + 2.0), 1.0);
    painter.rect(
        plot,
        RADIUS / 2,
        palette.body,
        Stroke::new(1.0, palette.outline),
        StrokeKind::Outside,
    );
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let grid = Stroke::new(1.0, palette.control);
        painter.hline(plot.x_range(), plot.top() + plot.height() * t, grid);
        painter.vline(plot.left() + plot.width() * t, plot.y_range(), grid);
    }

    for (i, anchor) in [(0, (0.0, 0.0)), (1, (1.0, 1.0))] {
        let (x, y) = (2 * i, 2 * i + 1);
        let handle = to_screen(plot, curve[x], curve[y]);
        let area = Rect::from_center_size(handle, Vec2::splat(HANDLE_RADIUS * 3.0));
        let drag = ui.interact(area, response.id.with(i), Sense::drag());
        if drag.dragged() {
            let delta = drag.drag_delta();
            curve[x] = (curve[x] + f64::from(delta.x / plot.width())).clamp(0.0, 1.0);
            curve[y] = (curve[y] - f64::from(delta.y / plot.height())).clamp(0.0, 1.0);
        }
        let handle = to_screen(plot, curve[x], curve[y]);
        let anchor = to_screen(plot, anchor.0, anchor.1);
        painter.extend(Shape::dashed_line(
            &[anchor, handle],
            Stroke::new(1.0, palette.text_weak),
            4.0,
            4.0,
        ));
        let active = drag.hovered() || drag.dragged();
        let radius = if active {
            HANDLE_RADIUS + 1.0
        } else {
            HANDLE_RADIUS
        };
        painter.circle(
            handle,
            radius,
            palette.control,
            Stroke::new(2.0, palette.accent),
        );
    }

    let line = (0..=SEGMENTS).map(|i| {
        let x = i as f64 / SEGMENTS as f64;
        to_screen(plot, x, bezier(*curve, x))
    });
    painter.line(line.collect(), Stroke::new(2.5, palette.accent));
    if let Some(input) = input {
        let dot = to_screen(plot, input, bezier(*curve, input));
        painter.circle(dot, 5.0, palette.warning, Stroke::new(1.0, palette.surface));
    }
    response.on_hover_text("Left to right: how hard you press. Bottom to top: the result.");
}

fn to_screen(plot: Rect, x: f64, y: f64) -> Pos2 {
    pos2(plot.left(), plot.bottom()) + vec2(x as f32 * plot.width(), -(y as f32) * plot.height())
}

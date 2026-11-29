//! What the tablet is sending, for finding problems and reporting them.

use std::fmt::Write;

use eframe::egui::{Grid, ScrollArea, Ui};

use crate::app::status_text;
use crate::model::Model;
use crate::widgets::card;

pub fn show(ui: &mut Ui, model: &mut Model) {
    card(ui, "Tablet", |ui| {
        Grid::new("diagnostics")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for (label, value) in fields(model) {
                    ui.weak(label);
                    ui.label(value);
                    ui.end_row();
                }
            });
    });
    card(ui, "Reports", |ui| {
        ui.horizontal(|ui| {
            let copy = ui.button("Copy everything");
            if copy
                .on_hover_text("Copies this page, for a bug report")
                .clicked()
            {
                ui.copy_text(report(model));
            }
            if ui.button("Clear").clicked() {
                model.live.raw.clear();
            }
        });
        if model.live.raw.is_empty() {
            ui.weak("Nothing yet. Use the pen or press a key.");
        }
        let height = (ui.available_height() - 20.0).max(120.0);
        ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, true])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in &model.live.raw {
                    ui.monospace(line);
                }
            });
    });
}

fn fields(model: &Model) -> Vec<(&'static str, String)> {
    let live = &model.live;
    let unknown = || "–".to_owned();
    let pressed: Vec<&str> = live.pressed.iter().map(String::as_str).collect();
    let pen = live.pen;
    vec![
        ("Status", status_text(model)),
        (
            "Description",
            if model.device.provisional {
                "not checked against hardware yet"
            } else {
                "checked"
            }
            .to_owned(),
        ),
        (
            "Report rate",
            live.rate
                .map_or_else(unknown, |rate| format!("{rate} per second")),
        ),
        (
            "Pressed",
            if pressed.is_empty() {
                unknown()
            } else {
                pressed.join(", ")
            },
        ),
        (
            "Strip",
            live.strip
                .map_or_else(unknown, |position| position.to_string()),
        ),
        (
            "Pen in range",
            pen.map_or_else(unknown, |pen| pen.in_range.to_string()),
        ),
        (
            "Pen position",
            pen.map_or_else(unknown, |pen| format!("{:.4}, {:.4}", pen.x, pen.y)),
        ),
        (
            "Pressure",
            pen.map_or_else(unknown, |p| {
                format!("{:.4} in, {:.4} out", p.raw_pressure, p.pressure)
            }),
        ),
        (
            "Tilt",
            pen.map_or_else(unknown, |pen| format!("{}°, {}°", pen.tilt_x, pen.tilt_y)),
        ),
    ]
}

fn report(model: &Model) -> String {
    let mut text = format!("Inkdeck {}\n", env!("CARGO_PKG_VERSION"));
    for (label, value) in fields(model) {
        let _ = writeln!(text, "{label}: {value}");
    }
    for line in &model.live.raw {
        let _ = writeln!(text, "{line}");
    }
    text
}

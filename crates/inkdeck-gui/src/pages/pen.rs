//! Pressure, movement and the pen's buttons, with a canvas to try them on.

use std::collections::VecDeque;

use eframe::egui::{
    self, Button, CursorIcon, Pos2, ScrollArea, Sense, Slider, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use inkdeck_core::config::{CURVE_FIRM, CURVE_LINEAR, CURVE_SOFT, PenConfig, PenMode};
use inkdeck_core::device::{PEN_LOWER, PEN_TIP, PEN_UPPER};

use crate::actions::Place;
use crate::model::{Live, Model};
use crate::theme::{self, RADIUS};
use crate::widgets::action_editor::{self, Choices};
use crate::widgets::{GUTTER, card, column, curve_editor, fit_inside, heading, panel, toggle};

const CURVE_HEIGHT: f32 = 220.0;
/// The width of the names beside the sliders, the same in every card.
const LABEL_WIDTH: f32 = 112.0;
const SETTINGS_WIDTH: f32 = 380.0;
/// Below this width the canvas and the settings are stacked.
const TWO_COLUMNS: f32 = 800.0;
const MIN_CANVAS_HEIGHT: f32 = 280.0;
const MAX_LINE_WIDTH: f64 = 14.0;
/// The oldest points of the canvas are dropped beyond this.
const MAX_INK_POINTS: usize = 20_000;
/// A mouse has no pressure, so it draws with this.
const MOUSE_PRESSURE: f64 = 0.3;

struct InkPoint {
    /// In fractions of the canvas, so that strokes keep their place when the window changes.
    at: Vec2,
    pressure: f64,
    /// True for the first point of a stroke.
    starts: bool,
}

pub struct PenPage {
    control: &'static str,
    /// Strokes on the test canvas.
    ink: VecDeque<InkPoint>,
}

impl Default for PenPage {
    fn default() -> Self {
        Self {
            control: PEN_LOWER,
            ink: VecDeque::new(),
        }
    }
}

impl PenPage {
    pub fn show(&mut self, ui: &mut Ui, model: &mut Model, choices: &Choices) {
        let Some(editor) = &mut model.editor else {
            return;
        };
        let pen = &mut editor.draft.pen;
        let [width, height] = model.device.active_mm;
        let ratio = (width / height) as f32;
        let (available, tall) = (ui.available_width(), ui.available_height());
        // The card around the canvas, its title and the line above it.
        let tallest = (tall - 90.0).max(MIN_CANVAS_HEIGHT);
        if available < TWO_COLUMNS {
            panel(ui, |ui| {
                self.canvas(ui, &model.live, ratio, tallest.min(360.0));
            });
            self.settings(ui, pen, &model.live, choices);
            return;
        }
        let widest = available - SETTINGS_WIDTH - GUTTER;
        let drawing = widest.min(tallest * ratio + 28.0);
        column(ui, drawing + GUTTER + SETTINGS_WIDTH, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GUTTER;
                ui.vertical(|ui| {
                    ui.set_width(drawing);
                    panel(ui, |ui| {
                        self.canvas(ui, &model.live, ratio, tallest);
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(SETTINGS_WIDTH);
                    // Scrolls by itself, so that the canvas stays in view while adjusting.
                    ScrollArea::vertical()
                        .id_salt("pen-settings")
                        .max_height(tall)
                        .show(ui, |ui| self.settings(ui, pen, &model.live, choices));
                });
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui, pen: &mut PenConfig, live: &Live, choices: &Choices) {
        card(ui, "Pressure", |ui| pressure(ui, pen, live));
        card(ui, "Buttons", |ui| self.buttons(ui, pen, live, choices));
        card(ui, "Movement", |ui| movement(ui, pen));
    }

    /// A scratch pad for feeling the pressure. It draws where the cursor is, like a drawing app:
    /// the pen's position on the tablet would be a second mark somewhere else.
    fn canvas(&mut self, ui: &mut Ui, live: &Live, ratio: f32, tallest: f32) {
        let palette = theme::palette(ui);
        ui.horizontal(|ui| {
            ui.label(heading("Try it out"));
            ui.weak("Draw here to feel the pressure.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear").clicked() {
                    self.ink.clear();
                }
            });
        });
        let width = ui.available_width();
        let size = vec2(width, (width / ratio).min(tallest));
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let canvas = fit_inside(area, ratio);
        let response = ui.interact(canvas, ui.scope_id().with("canvas"), Sense::drag());
        let painter = ui.painter().with_clip_rect(canvas);
        let outline = Stroke::new(1.0, palette.outline);
        painter.rect(
            canvas,
            RADIUS / 2,
            palette.body,
            outline,
            StrokeKind::Inside,
        );

        let pressure = live
            .pen
            .filter(|pen| pen.in_range)
            .map_or(MOUSE_PRESSURE, |pen| pen.pressure);
        if response.is_pointer_button_down_on() {
            // Every movement since the last frame, so that quick strokes stay round.
            let mut moves: Vec<Pos2> = ui.input(|input| {
                let moved = input.events.iter().filter_map(|event| match event {
                    egui::Event::PointerMoved(position) => Some(*position),
                    _ => None,
                });
                moved.collect()
            });
            let mut starts = ui.input(|input| input.pointer.any_pressed());
            if starts && moves.is_empty() {
                moves.extend(response.interact_pointer_pos());
            }
            for position in moves {
                if self.ink.len() == MAX_INK_POINTS {
                    self.ink.pop_front();
                }
                let at = (position - canvas.min) / canvas.size();
                self.ink.push_back(InkPoint {
                    at,
                    pressure,
                    starts,
                });
                starts = false;
            }
        }

        let mut previous = None;
        for point in &self.ink {
            let position = canvas.min + canvas.size() * point.at;
            let width = (point.pressure * MAX_LINE_WIDTH).max(0.75) as f32;
            if let Some(previous) = previous.filter(|_| !point.starts) {
                painter.line_segment([previous, position], Stroke::new(width, palette.text));
            }
            // Round joints hide the gaps between the segments.
            painter.circle_filled(position, width / 2.0, palette.text);
            previous = Some(position);
        }
        // The brush takes the cursor's place while it is over the canvas.
        if let Some(position) = response.hover_pos().or(response.interact_pointer_pos()) {
            ui.set_cursor_icon(CursorIcon::None);
            let radius = ((pressure * MAX_LINE_WIDTH) as f32 / 2.0).max(4.0);
            painter.circle_stroke(position, radius, Stroke::new(1.5, palette.accent));
        }
    }

    fn buttons(&mut self, ui: &mut Ui, pen: &mut PenConfig, live: &Live, choices: &Choices) {
        ui.horizontal(|ui| {
            for (id, label) in [
                (PEN_UPPER, "Upper button"),
                (PEN_LOWER, "Lower button"),
                (PEN_TIP, "Tip"),
            ] {
                let text = egui::RichText::new(label);
                let pressed = live.pressed.contains(id) && self.control != id;
                let text = if pressed {
                    text.color(theme::palette(ui).accent).strong()
                } else {
                    text
                };
                if ui
                    .add(Button::new(text).selected(self.control == id))
                    .clicked()
                {
                    self.control = id;
                }
            }
        });
        let (action, place) = match self.control {
            PEN_TIP => (&mut pen.tip, Place::PenTip),
            PEN_UPPER => (&mut pen.upper, Place::Button),
            _ => (&mut pen.lower, Place::Button),
        };
        action_editor::show(ui, self.control, action, place, choices);
    }
}

fn pressure(ui: &mut Ui, pen: &mut PenConfig, live: &Live) {
    let threshold = pen.tip_threshold;
    let input = live.pen.filter(|pen| pen.in_range && pen.touching);
    let input =
        input.map(|pen| ((pen.raw_pressure - threshold) / (1.0 - threshold)).clamp(0.0, 1.0));
    curve_editor::show(ui, &mut pen.curve, input, CURVE_HEIGHT);
    ui.horizontal(|ui| {
        for (label, curve) in [
            ("Soft", CURVE_SOFT),
            ("Linear", CURVE_LINEAR),
            ("Firm", CURVE_FIRM),
        ] {
            if toggle(ui, pen.curve == curve, label).clicked() {
                pen.curve = curve;
            }
        }
    });
    egui::Grid::new("pressure-range")
        .num_columns(2)
        .spacing(vec2(16.0, 8.0))
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            ui.label("Start drawing at");
            let threshold = Slider::new(&mut pen.tip_threshold, 0.0..=0.5);
            ui.add(threshold.custom_formatter(format_percent));
            ui.end_row();
            // Each slider moves the other one along, so that the range never becomes invalid.
            ui.label("Lightest output");
            let lightest = ui.add(percent(&mut pen.pressure_min)).on_hover_text(
                "The pressure that apps get for the lightest touch. Raise it if an app does \
                 not draw until you press a little harder.",
            );
            if lightest.changed() {
                pen.pressure_min = pen.pressure_min.min(0.95);
                pen.pressure_max = pen.pressure_max.max(pen.pressure_min + 0.05);
            }
            ui.end_row();
            ui.label("Hardest output");
            if ui.add(percent(&mut pen.pressure_max)).changed() {
                pen.pressure_max = pen.pressure_max.max(0.05);
                pen.pressure_min = pen.pressure_min.min(pen.pressure_max - 0.05);
            }
            ui.end_row();
        });
    if let Some(pen) = live.pen.filter(|pen| pen.in_range) {
        ui.weak(format!(
            "Now: {:.0}% in, {:.0}% out",
            pen.raw_pressure * 100.0,
            pen.pressure * 100.0
        ));
    }
}

fn percent(value: &mut f64) -> Slider<'_> {
    Slider::new(value, 0.0..=1.0).custom_formatter(format_percent)
}

fn format_percent(value: f64, _: std::ops::RangeInclusive<usize>) -> String {
    format!("{:.0}%", value * 100.0)
}

fn movement(ui: &mut Ui, pen: &mut PenConfig) {
    ui.horizontal(|ui| {
        ui.radio_value(&mut pen.mode, PenMode::Absolute, "Pen");
        ui.radio_value(&mut pen.mode, PenMode::Relative, "Mouse");
    });
    match pen.mode {
        PenMode::Absolute => {
            egui::Grid::new("movement")
                .spacing(vec2(16.0, 8.0))
                .min_col_width(LABEL_WIDTH)
                .show(ui, |ui| {
                    ui.label("Smoothing");
                    ui.add(percent(&mut pen.smoothing));
                });
            ui.checkbox(&mut pen.tilt, "Report tilt");
        }
        PenMode::Relative => {
            ui.add(Slider::new(&mut pen.sensitivity, 1.0..=60.0).text("counts per mm"));
        }
    }
}

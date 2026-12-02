//! Pressure, movement and the pen's buttons, with a canvas to try them on.

use eframe::egui::{self, Sense, Slider, Stroke, StrokeKind, Ui, vec2};
use inkdeck_core::config::{CURVE_FIRM, CURVE_LINEAR, CURVE_SOFT, PenConfig, PenMode};
use inkdeck_core::device::{PEN_LOWER, PEN_TIP, PEN_UPPER};

use crate::actions::Place;
use crate::model::{Live, Model};
use crate::theme::{self, RADIUS};
use crate::widgets::action_editor::{self, Choices};
use crate::widgets::{card, curve_editor, fit_inside, toggle};

const CURVE_SIZE: f32 = 220.0;
const CANVAS_HEIGHT: f32 = 260.0;
const MAX_LINE_WIDTH: f64 = 14.0;

pub struct PenPage {
    control: &'static str,
}

impl Default for PenPage {
    fn default() -> Self {
        Self { control: PEN_LOWER }
    }
}

impl PenPage {
    pub fn show(&mut self, ui: &mut Ui, model: &mut Model, choices: &Choices) {
        let Some(editor) = &mut model.editor else {
            return;
        };
        let pen = &mut editor.draft.pen;
        ui.columns(2, |columns| {
            let [left, right] = columns else { return };
            card(left, "Pressure", |ui| pressure(ui, pen, &model.live));
            card(right, "Movement", |ui| movement(ui, pen));
            card(right, "Buttons", |ui| {
                self.buttons(ui, pen, &model.live, choices)
            });
        });
        let [width, height] = model.device.active_mm;
        card(ui, "Try it out", |ui| {
            canvas(ui, &mut model.live, (width / height) as f32)
        });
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
                ui.selectable_value(&mut self.control, id, text);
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
    curve_editor::show(ui, &mut pen.curve, input, CURVE_SIZE);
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
    let threshold = Slider::new(&mut pen.tip_threshold, 0.0..=0.5);
    ui.add(
        threshold
            .custom_formatter(format_percent)
            .text("to start drawing"),
    );
    // Each slider moves the other one along, so that the range never becomes invalid.
    let lightest = ui.add(percent(&mut pen.pressure_min).text("lightest output"));
    let lightest = lightest.on_hover_text(
        "The pressure that apps get for the lightest touch. Raise it if an app does not draw \
         until you press a little harder.",
    );
    if lightest.changed() {
        pen.pressure_min = pen.pressure_min.min(0.95);
        pen.pressure_max = pen.pressure_max.max(pen.pressure_min + 0.05);
    }
    if ui
        .add(percent(&mut pen.pressure_max).text("hardest output"))
        .changed()
    {
        pen.pressure_max = pen.pressure_max.max(0.05);
        pen.pressure_min = pen.pressure_min.min(pen.pressure_max - 0.05);
    }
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
            ui.add(Slider::new(&mut pen.smoothing, 0.0..=1.0).text("smoothing"));
            ui.checkbox(&mut pen.tilt, "Report tilt");
        }
        PenMode::Relative => {
            ui.add(Slider::new(&mut pen.sensitivity, 1.0..=60.0).text("counts per mm"));
        }
    }
}

fn canvas(ui: &mut Ui, live: &mut Live, ratio: f32) {
    let palette = theme::palette(ui);
    ui.horizontal(|ui| {
        ui.weak("Draw on the tablet. The canvas is the tablet's whole surface.");
        if ui.button("Clear").clicked() {
            live.ink.clear();
        }
    });
    let size = vec2(ui.available_width(), CANVAS_HEIGHT);
    let (response, painter) = ui.allocate_painter(size, Sense::hover());
    let canvas = fit_inside(response.rect, ratio);
    let outline = Stroke::new(1.0, palette.outline);
    painter.rect(
        canvas,
        RADIUS / 2,
        palette.body,
        outline,
        StrokeKind::Inside,
    );
    let painter = painter.with_clip_rect(canvas);
    let to_screen = |x: f64, y: f64| canvas.min + canvas.size() * vec2(x as f32, y as f32);

    let mut previous = None;
    for point in &live.ink {
        let position = to_screen(point.x, point.y);
        let width = (point.pressure * MAX_LINE_WIDTH).max(0.75) as f32;
        if let Some(previous) = previous.filter(|_| !point.starts) {
            painter.line_segment([previous, position], Stroke::new(width, palette.text));
        }
        // Round joints hide the gaps between the segments.
        painter.circle_filled(position, width / 2.0, palette.text);
        previous = Some(position);
    }
    if let Some(pen) = live.pen.filter(|pen| pen.in_range) {
        let position = to_screen(pen.x, pen.y);
        painter.circle_stroke(position, 6.0, Stroke::new(1.5, palette.accent));
    }
}

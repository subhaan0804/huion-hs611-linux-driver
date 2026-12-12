//! Which part of the tablet covers which part of the desktop.

use eframe::egui::{self, Align2, DragValue, FontId, Sense, Stroke, StrokeKind, Ui, vec2};
use inkdeck_core::config::{AreaConfig, Mapping, OutsideArea, Profile};
use inkdeck_core::geometry::{Rect, Rotation};
use inkdeck_ipc::OutputInfo;

use crate::area;
use crate::model::Model;
use crate::theme::{self, RADIUS};
use crate::widgets::{card, fit_inside, place, rect_editor, toggle};

const SCREENS_HEIGHT: f32 = 190.0;
const TABLET_HEIGHT: f32 = 250.0;

pub fn show(ui: &mut Ui, model: &mut Model) {
    let outputs = model
        .snapshot()
        .map(|s| s.outputs.clone())
        .unwrap_or_default();
    let Some(editor) = &mut model.editor else {
        return;
    };
    let profile = &mut editor.draft;
    let surface = (model.device.active_mm[0], model.device.active_mm[1]);

    let before = (
        profile.mapping.clone(),
        profile.area.rotation,
        profile.area.lock_aspect,
    );
    if ui.available_width() >= 1200.0 {
        let height = (ui.available_height() - 210.0).clamp(TABLET_HEIGHT, 460.0);
        ui.columns(2, |columns| {
            let [left, right] = columns else { return };
            // The other card has more rows of controls; this makes the two end level.
            card(left, "Screen", |ui| {
                screens(ui, profile, &outputs, height + 133.0)
            });
            card(right, "Tablet area", |ui| {
                tablet_area(ui, profile, surface, &outputs, height);
            });
        });
    } else {
        card(ui, "Screen", |ui| {
            screens(ui, profile, &outputs, SCREENS_HEIGHT);
        });
        card(ui, "Tablet area", |ui| {
            tablet_area(ui, profile, surface, &outputs, TABLET_HEIGHT);
        });
    }
    let after = (
        profile.mapping.clone(),
        profile.area.rotation,
        profile.area.lock_aspect,
    );
    if profile.area.lock_aspect
        && before != after
        && let Some(ratio) = screen_ratio(profile, surface, &outputs)
    {
        profile.area.set_rect(area::fit(ratio));
    }
}

/// Size of the mapping's target in logical pixels, if it is known.
fn target_size(mapping: &Mapping, outputs: &[OutputInfo]) -> Option<(f64, f64)> {
    let find = |name: &str| outputs.iter().find(|output| output.name == name);
    let size = match mapping {
        Mapping::All => {
            let desktop = bounds(outputs)?;
            (desktop.w, desktop.h)
        }
        Mapping::Monitor { monitor } => {
            let monitor = find(monitor)?.rect;
            (monitor.w, monitor.h)
        }
        Mapping::Region { monitor, region } => {
            let monitor = find(monitor)?.rect;
            (monitor.w * region.w, monitor.h * region.h)
        }
    };
    (size.0 > 0.0 && size.1 > 0.0).then_some(size)
}

/// The ratio of the area at which a circle stays a circle.
fn screen_ratio(profile: &Profile, surface: (f64, f64), outputs: &[OutputInfo]) -> Option<f64> {
    let surface = profile.area.rotation.size(surface.0, surface.1);
    Some(area::matching_ratio(
        surface,
        target_size(&profile.mapping, outputs)?,
    ))
}

fn bounds(outputs: &[OutputInfo]) -> Option<Rect> {
    outputs.iter().map(|output| output.rect).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let (right, bottom) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
        Rect::new(x, y, right - x, bottom - y)
    })
}

fn screens(ui: &mut Ui, profile: &mut Profile, outputs: &[OutputInfo], height: f32) {
    let Some(desktop) = bounds(outputs).filter(|r| r.w > 0.0 && r.h > 0.0) else {
        ui.weak(
            "Inkdeck cannot list the monitors here, so the tablet covers the whole desktop. \
             Your desktop's own settings may let you choose a monitor.",
        );
        return;
    };
    let current = match &profile.mapping {
        Mapping::All => None,
        Mapping::Monitor { monitor } | Mapping::Region { monitor, .. } => Some(monitor.clone()),
    };
    ui.horizontal(|ui| {
        if toggle(ui, current.is_none(), "All monitors").clicked() {
            profile.mapping = Mapping::All;
        }
        let mut region = matches!(profile.mapping, Mapping::Region { .. });
        let toggle = egui::Checkbox::new(&mut region, "Only part of the monitor");
        if let Some(monitor) = current.clone()
            && ui.add_enabled(true, toggle).changed()
        {
            profile.mapping = if region {
                Mapping::Region {
                    monitor,
                    region: Rect::new(0.25, 0.25, 0.5, 0.5),
                }
            } else {
                Mapping::Monitor { monitor }
            };
        }
    });
    if let Some(missing) = current
        .as_ref()
        .filter(|m| outputs.iter().all(|o| o.name != **m))
    {
        let text = format!("{missing} is not connected, so the whole desktop is used for now.");
        ui.colored_label(theme::palette(ui).warning, text);
    }

    let palette = theme::palette(ui);
    let size = vec2(ui.available_width(), height);
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let canvas = fit_inside(outer.shrink(4.0), (desktop.w / desktop.h) as f32);
    for output in outputs {
        let local = Rect::new(
            (output.rect.x - desktop.x) / desktop.w,
            (output.rect.y - desktop.y) / desktop.h,
            output.rect.w / desktop.w,
            output.rect.h / desktop.h,
        );
        let rect = place(canvas, local).shrink(2.0);
        let is_current = current.as_ref() == Some(&output.name);
        let response = ui.interact(rect, ui.scope_id().with(&output.name), Sense::click());
        if response.clicked() && !is_current {
            profile.mapping = Mapping::Monitor {
                monitor: output.name.clone(),
            };
        }
        let region = match &mut profile.mapping {
            Mapping::Region { monitor, region } if *monitor == output.name => Some(region),
            _ => None,
        };
        let covered = region.is_none() && (is_current || current.is_none());
        let fill = if covered {
            palette.accent_faint
        } else {
            palette.body
        };
        let stroke = if is_current || response.hovered() {
            Stroke::new(2.0, palette.accent)
        } else {
            Stroke::new(1.0, palette.outline)
        };
        ui.painter()
            .rect(rect, RADIUS / 2, fill, stroke, StrokeKind::Inside);
        if let Some(region) = region {
            rect_editor::show(ui, "region", rect, region, None);
        }
        // Last, so that the region does not cover it.
        let label = format!(
            "{}\n{:.0} × {:.0}",
            output.name, output.rect.w, output.rect.h
        );
        let font = FontId::proportional(13.0);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            palette.text,
        );
    }
}

fn tablet_area(
    ui: &mut Ui,
    profile: &mut Profile,
    surface: (f64, f64),
    outputs: &[OutputInfo],
    tall: f32,
) {
    let ratio = screen_ratio(profile, surface, outputs);
    let config = &mut profile.area;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Full area").clicked() {
            config.lock_aspect = false;
            config.set_rect(Rect::UNIT);
        }
        let fit = ui.add_enabled(ratio.is_some(), egui::Button::new("Match screen shape"));
        if let Some(ratio) = ratio
            && fit.clicked()
        {
            config.set_rect(area::fit(ratio));
        }
        let lock = egui::Checkbox::new(&mut config.lock_aspect, "Keep screen shape");
        ui.add_enabled(ratio.is_some(), lock)
            .on_hover_text("With this on, a circle on the tablet is a circle on the screen.");
    });
    ui.horizontal(|ui| {
        ui.label("Rotation");
        for rotation in Rotation::ALL {
            let label = format!("{}°", u16::from(rotation));
            if toggle(ui, config.rotation == rotation, &label).clicked() {
                config.rotation = rotation;
            }
        }
    });

    let (width, height) = config.rotation.size(surface.0, surface.1);
    let palette = theme::palette(ui);
    let size = vec2(ui.available_width(), tall);
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let canvas = fit_inside(outer.shrink(8.0), (width / height) as f32);
    let outline = Stroke::new(1.0, palette.outline);
    ui.painter().rect(
        canvas,
        RADIUS / 2,
        palette.body,
        outline,
        StrokeKind::Inside,
    );
    let mut rect = config.rect();
    let locked = ratio.filter(|_| config.lock_aspect);
    rect_editor::show(ui, "area", canvas, &mut rect, locked);
    config.set_rect(rect);

    ui.horizontal_wrapped(|ui| {
        millimetres(ui, config, (width, height), locked);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Outside the area:");
        ui.radio_value(&mut config.outside, OutsideArea::Clamp, "Stay at the edge");
        ui.radio_value(&mut config.outside, OutsideArea::Ignore, "Ignore the pen");
    });
    ui.weak("For left-handed use, turn the tablet around and choose 180°.");
}

fn millimetres(
    ui: &mut Ui,
    config: &mut AreaConfig,
    (width, height): (f64, f64),
    ratio: Option<f64>,
) {
    let mut r = config.rect();
    let field = |ui: &mut Ui, label: &str, value: &mut f64, scale: f64| {
        ui.label(label);
        let mut mm = *value * scale;
        let field = DragValue::new(&mut mm)
            .suffix(" mm")
            .speed(0.5)
            .max_decimals(1);
        let changed = ui.add(field).changed();
        if changed {
            *value = mm / scale;
        }
        changed
    };
    let mut changed = field(ui, "Left", &mut r.x, width);
    changed |= field(ui, "Top", &mut r.y, height);
    let mut resized = field(ui, "Width", &mut r.w, width);
    if let (Some(ratio), true) = (ratio, resized) {
        r.h = r.w / ratio;
    }
    if field(ui, "Height", &mut r.h, height) {
        resized = true;
        if let Some(ratio) = ratio {
            r.w = r.h * ratio;
        }
    }
    if changed || resized {
        config.set_rect(area::constrain(r, ratio));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ratio_follows_the_target_and_the_rotation() {
        let output = |name: &str, x: f64| OutputInfo {
            name: name.into(),
            rect: Rect::new(x, 0.0, 1000.0, 500.0),
        };
        let outputs = [output("A", 0.0), output("B", 1000.0)];
        let surface = (200.0, 100.0);
        let mut profile = Profile::new("Test");
        let ratio = |profile: &Profile| screen_ratio(profile, surface, &outputs);

        assert_eq!(ratio(&profile), Some(2.0));
        profile.mapping = Mapping::Monitor {
            monitor: "B".into(),
        };
        assert_eq!(ratio(&profile), Some(1.0));
        profile.area.rotation = Rotation::R90;
        assert_eq!(ratio(&profile), Some(4.0));
        profile.mapping = Mapping::Monitor {
            monitor: "C".into(),
        };
        assert_eq!(ratio(&profile), None);
    }
}

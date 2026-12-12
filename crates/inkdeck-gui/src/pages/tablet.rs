//! A drawing of the tablet, on which each control can be clicked to change what it does.

use eframe::egui::{self, Align2, FontId, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use inkdeck_core::actions::Action;
use inkdeck_core::config::{MAX_STRIP_MODES, Profile, StripMode};
use inkdeck_core::device::{ControlSource, ControlSpec, DeviceDescription};

use crate::actions::{Place, describe};
use crate::model::{Live, Model};
use crate::theme::{self, Palette, RADIUS};
use crate::widgets::action_editor::{self, Choices};
use crate::widgets::{GUTTER, card, column, fit_inside, heading, panel, place};

const STRIP: &str = "strip";
const EDITOR_WIDTH: f32 = 360.0;
/// The drawing stops growing here, so that it stays next to its editor on a wide screen.
const MAX_DRAWING_HEIGHT: f32 = 560.0;
/// Room kept under the drawing for the top keys and the strip.
const BELOW_DRAWING: f32 = 200.0;

pub struct TabletPage {
    /// The ID of a control, or [`STRIP`].
    pub selected: String,
    /// The layer being edited, or `None` for the normal actions.
    layer: Option<String>,
    new_layer: String,
}

impl Default for TabletPage {
    fn default() -> Self {
        Self {
            selected: "key1".into(),
            layer: None,
            new_layer: String::new(),
        }
    }
}

impl TabletPage {
    pub fn show(&mut self, ui: &mut Ui, model: &mut Model, choices: &Choices) {
        let Some(editor) = &mut model.editor else {
            return;
        };
        let profile = &mut editor.draft;
        if self
            .layer
            .as_ref()
            .is_some_and(|layer| !profile.layers.contains_key(layer))
        {
            self.layer = None;
        }
        let [width, height] = model.device.body_mm;
        let tallest = (ui.available_height() - BELOW_DRAWING).clamp(320.0, MAX_DRAWING_HEIGHT);
        let beside = ui.available_width() - EDITOR_WIDTH - GUTTER;
        let drawing = beside.min(tallest * (width / height) as f32).max(420.0);
        column(ui, drawing + GUTTER + EDITOR_WIDTH, |ui| {
            // Layers are an advanced feature, but existing ones stay reachable.
            if choices.advanced || !profile.layers.is_empty() {
                self.layer_bar(ui, profile);
            } else {
                self.layer = None;
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GUTTER;
                ui.vertical(|ui| {
                    ui.set_width(drawing);
                    self.drawing(ui, &model.device, profile, &model.live);
                    self.overview(ui, &model.device, profile);
                });
                ui.vertical(|ui| {
                    ui.set_width(EDITOR_WIDTH);
                    if self.selected == STRIP {
                        strip_editor(ui, profile, choices);
                    } else {
                        self.control_editor(ui, &model.device, profile, choices);
                    }
                });
            });
        });
    }

    fn layer_bar(&mut self, ui: &mut Ui, profile: &mut Profile) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Actions:");
            ui.selectable_value(&mut self.layer, None, "Normal");
            for name in profile.layers.keys() {
                ui.selectable_value(&mut self.layer, Some(name.clone()), name);
            }
            ui.separator();
            ui.add(
                TextEdit::singleline(&mut self.new_layer)
                    .hint_text("New layer name")
                    .desired_width(150.0),
            );
            let name = self.new_layer.trim().to_owned();
            let valid = !name.is_empty() && !profile.layers.contains_key(&name);
            let add = ui.add_enabled(valid, egui::Button::new("Add layer"));
            let add = add.on_hover_text(
                "A layer is a second set of actions. Bind a key to “Layer” to switch to it.",
            );
            if add.clicked() {
                profile.layers.insert(name.clone(), Default::default());
                self.layer = Some(name);
                self.new_layer.clear();
            }
            if let Some(layer) = self.layer.clone()
                && ui.button("Delete layer").clicked()
            {
                profile.layers.remove(&layer);
                self.layer = None;
            }
        });
    }

    fn drawing(&mut self, ui: &mut Ui, device: &DeviceDescription, profile: &Profile, live: &Live) {
        let palette = theme::palette(ui);
        let [width, height] = device.body_mm;
        let ratio = (width / height) as f32;
        let available = ui.available_width();
        let size = vec2(available, available / ratio);
        let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
        let body = fit_inside(outer, ratio);
        ui.painter().rect(
            body,
            RADIUS * 2,
            palette.body,
            Stroke::new(1.0, palette.outline),
            StrokeKind::Inside,
        );
        let active = place(body, device.active_rect);
        ui.painter()
            .rect_filled(active, RADIUS / 2, palette.surface);

        let controls = device
            .controls
            .iter()
            .filter_map(|c| Some((c, place(body, c.rect?))));
        let mut summaries = Vec::new();
        for (control, rect) in controls {
            let action = self.action(profile, &control.id);
            let text = action.map_or_else(|| "Do nothing".to_owned(), describe);
            let pressed = live.pressed.contains(&control.id);
            let unmapped = control.source == ControlSource::Unmapped;
            let hover = if unmapped {
                format!("{}: {text}\nNot detected yet", control.label)
            } else {
                format!("{}: {text}", control.label)
            };
            // A key at the side is picked by its description too, not only by its small shape.
            let side = rect.left() < active.left();
            let row = side.then(|| rect.with_max_x(active.right()));
            let left = active.left();
            self.hotspot(ui, &control.id, rect, row, left, pressed, unmapped, &hover);
            if side {
                summaries.push((
                    rect,
                    control.label.clone(),
                    text,
                    control.id == self.selected,
                ));
            }
        }
        let strip = place(body, device.strip.rect);
        let pressed = live.strip.is_some();
        self.hotspot(ui, STRIP, strip, None, 0.0, pressed, false, "Touch strip");
        if let Some(position) = live.strip {
            finger(ui, palette, strip, position, device);
        }

        // The area next to the side keys is empty, so it has room for what they do.
        let painter = ui.painter().with_clip_rect(active);
        for (rect, label, text, selected) in summaries {
            let y = rect.center().y;
            painter.text(
                egui::pos2(active.left() + 12.0, y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.5),
                palette.text_weak,
            );
            let color = if selected {
                palette.accent
            } else {
                palette.text
            };
            painter.text(
                egui::pos2(active.left() + 72.0, y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(14.0),
                color,
            );
        }
    }

    /// The drawing has no room to label the top keys and the strip, so they are listed here.
    fn overview(&mut self, ui: &mut Ui, device: &DeviceDescription, profile: &Profile) {
        let top: Vec<(String, String)> = device
            .controls
            .iter()
            .filter(|control| control.id.starts_with("media"))
            .map(|control| {
                let text = self
                    .action(profile, &control.id)
                    .map_or_else(|| "Do nothing".to_owned(), describe);
                (control.id.clone(), format!("{} – {text}", control.label))
            })
            .collect();
        let modes: Vec<&str> = profile
            .strip
            .modes
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        let strip = if modes.is_empty() {
            "Touch strip – Do nothing".to_owned()
        } else {
            format!("Touch strip – {}", modes.join(", "))
        };
        panel(ui, |ui| {
            // In line with the text of the rows below.
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().button_padding.x);
                ui.label(heading("Top keys and touch strip"));
            });
            let count = if ui.available_width() >= 720.0 { 4 } else { 2 };
            let gap = 16.0;
            let width = (ui.available_width() - gap * (count - 1) as f32) / count as f32;
            // Read down each column, as the keys are numbered.
            let rows = top.len().div_ceil(count);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for column in top.chunks(rows) {
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (id, text) in column {
                            if list_row(ui, width, self.selected == *id, text).clicked() {
                                self.selected = id.clone();
                            }
                        }
                    });
                }
            });
            ui.separator();
            let width = ui.available_width();
            if list_row(ui, width, self.selected == STRIP, &strip).clicked() {
                self.selected = STRIP.to_owned();
            }
        });
        ui.weak("Click a control to change it. Controls light up when you use them.");
    }

    #[allow(clippy::too_many_arguments, reason = "one drawing call, two callers")]
    fn hotspot(
        &mut self,
        ui: &mut Ui,
        id: &str,
        rect: egui::Rect,
        row: Option<egui::Rect>,
        active_left: f32,
        pressed: bool,
        faded: bool,
        hover: &str,
    ) {
        let palette = theme::palette(ui);
        // Small shapes get a larger area to click.
        let area = row
            .map_or(rect, |row| row.with_min_x(rect.left()))
            .expand(3.0);
        let response = ui.interact(area, ui.scope_id().with(id), Sense::click());
        response.widget_info(|| {
            let enabled = ui.is_enabled();
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, hover)
        });
        if response.clicked() {
            self.selected = id.to_owned();
        }
        let selected = self.selected == id;
        let fill = if pressed {
            palette.accent
        } else if selected {
            palette.accent_faint
        } else {
            palette.control
        };
        let stroke = if selected || response.hovered() || response.has_focus() {
            Stroke::new(2.0, palette.accent)
        } else {
            Stroke::new(1.0, palette.outline)
        };
        let fill = if faded && !pressed {
            fill.gamma_multiply(0.5)
        } else {
            fill
        };
        if let Some(row) = row.filter(|_| selected || response.hovered()) {
            let shade = if selected {
                palette.accent_faint
            } else {
                palette.body
            };
            let row = row.expand2(vec2(0.0, 3.0)).with_min_x(active_left);
            ui.painter().rect_filled(row, 0, shade);
        }
        ui.painter()
            .rect(rect, rect.height() / 3.0, fill, stroke, StrokeKind::Inside);
        response.on_hover_text(hover);
    }

    /// What a control does in the layer being edited.
    fn action<'a>(&self, profile: &'a Profile, control: &str) -> Option<&'a Action> {
        let layer = self
            .layer
            .as_ref()
            .and_then(|layer| profile.layers.get(layer));
        layer
            .and_then(|bindings| bindings.get(control))
            .or_else(|| profile.binding(control))
    }

    fn control_editor(
        &self,
        ui: &mut Ui,
        device: &DeviceDescription,
        profile: &mut Profile,
        choices: &Choices,
    ) {
        let Some(index) = device.control(&self.selected) else {
            return;
        };
        let control = &device.controls[index.0];
        let title = match &self.layer {
            Some(layer) => format!("{} in layer {layer}", control.label),
            None => control.label.clone(),
        };
        card(ui, &title, |ui| {
            if let Some(factory) = &control.factory {
                ui.weak(format!("Without Inkdeck: {factory}"));
            }
            if control.source == ControlSource::Unmapped {
                unmapped_note(ui);
            }
            let salt = format!("{:?}/{}", self.layer, control.id);
            let normal = profile.binding(&control.id).cloned().unwrap_or_default();
            match self
                .layer
                .as_ref()
                .and_then(|layer| profile.layers.get_mut(layer))
            {
                Some(bindings) => {
                    let mut inherited = !bindings.contains_key(&control.id);
                    if ui.checkbox(&mut inherited, "Same as normal").changed() {
                        if inherited {
                            bindings.remove(&control.id);
                        } else {
                            bindings.insert(control.id.clone(), normal.clone());
                        }
                    }
                    match bindings.get_mut(&control.id) {
                        Some(action) => {
                            action_editor::show(ui, &salt, action, Place::Button, choices);
                        }
                        None => {
                            ui.weak(describe(&normal));
                        }
                    }
                }
                None => edit_binding(ui, &salt, profile, control, &normal, choices),
            }
        });
    }
}

/// A full-width entry of a list, with its text on the left.
fn list_row(ui: &mut Ui, width: f32, selected: bool, text: &str) -> egui::Response {
    let button = egui::Button::new(text)
        .selected(selected)
        .frame_when_inactive(selected)
        .truncate()
        .right_text("");
    ui.add_sized([width, 28.0], button)
}

/// Changes the profile only if the action did. Otherwise, just looking at a control without
/// an action would count as a change to the profile.
fn edit_binding(
    ui: &mut Ui,
    salt: &str,
    profile: &mut Profile,
    control: &ControlSpec,
    current: &Action,
    choices: &Choices,
) {
    let mut action = current.clone();
    action_editor::show(ui, salt, &mut action, Place::Button, choices);
    if action != *current {
        profile.set_binding(&control.id, action);
    }
}

fn unmapped_note(ui: &mut Ui) {
    ui.colored_label(
        theme::palette(ui).warning,
        "Inkdeck does not know yet how this key reports. You can set it up now, but it will \
         not work until the key has been captured.",
    );
}

/// Shows where the finger is on the strip.
fn finger(ui: &Ui, palette: &Palette, strip: egui::Rect, position: u8, device: &DeviceDescription) {
    let range = f32::from(device.strip.max - device.strip.min);
    let offset = f32::from(position.saturating_sub(device.strip.min));
    let x = egui::lerp(strip.x_range(), (offset / range).clamp(0.0, 1.0));
    let center = egui::pos2(x, strip.center().y);
    ui.painter()
        .circle_filled(center, strip.height() / 2.5, palette.on_accent);
}

fn strip_editor(ui: &mut Ui, profile: &mut Profile, choices: &Choices) {
    card(ui, "Touch strip", |ui| {
        ui.weak(
            "The strip can have several functions. Bind a key to “Next strip function” to \
             switch between them.",
        );
        let mut removed = None;
        for (i, mode) in profile.strip.modes.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut mode.name).desired_width(180.0));
                    if ui.small_button("Remove").clicked() {
                        removed = Some(i);
                    }
                });
                for (title, action) in
                    [("One way", &mut mode.up), ("The other way", &mut mode.down)]
                {
                    ui.label(title);
                    action_editor::show(ui, title, action, Place::Strip, choices);
                }
                let steps = egui::Slider::new(&mut mode.steps_per_unit, 0.1..=5.0);
                ui.add(steps.text("sensitivity"));
            });
        }
        if let Some(i) = removed {
            profile.strip.modes.remove(i);
        }
        ui.separator();
        let count = profile.strip.modes.len();
        let add = egui::Button::new("Add function");
        if ui.add_enabled(count < MAX_STRIP_MODES, add).clicked() {
            profile.strip.modes.push(StripMode {
                name: format!("Function {}", count + 1),
                up: Action::Disabled,
                down: Action::Disabled,
                steps_per_unit: 1.0,
            });
        }
    });
}

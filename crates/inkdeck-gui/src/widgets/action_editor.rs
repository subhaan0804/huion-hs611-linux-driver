//! Edits one action. Every page uses this for every control.

use eframe::egui::{self, ComboBox, DragValue, Id, Slider, TextEdit, Ui};
use inkdeck_core::actions::{
    Action, Direction, Gesture, MacroStep, MediaKey, MouseButton, PenButton,
};
use inkdeck_core::keys::{self, KEYS, KeyCombo};

use super::toggle;
use crate::actions::{self, Kind, Place};
use crate::theme;

/// What an action can refer to.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    pub layers: Vec<String>,
    /// IDs and names.
    pub profiles: Vec<(String, String)>,
    /// Offer every kind of action, not only the common ones.
    pub advanced: bool,
}

/// `salt` must be unique for each action that is visible at the same time.
pub fn show(ui: &mut Ui, salt: &str, action: &mut Action, place: Place, choices: &Choices) {
    ui.push_id(salt, |ui| {
        let current = Kind::of(action);
        let mut kind = current;
        ComboBox::from_id_salt("kind")
            .width(220.0)
            .selected_text(kind.label())
            .show_ui(ui, |ui| {
                for option in Kind::ALL {
                    // The current kind stays listed, so that it can still be seen.
                    let offered = choices.advanced || !option.is_advanced() || option == current;
                    if offered && option.is_available(place, !choices.layers.is_empty()) {
                        ui.selectable_value(&mut kind, option, option.label());
                    }
                }
            });
        if kind != current {
            *action = kind.create(place, choices.layers.first().map(String::as_str));
        }
        ui.weak(kind.help());
        parameters(ui, action, place, choices);
    });
}

fn parameters(ui: &mut Ui, action: &mut Action, place: Place, choices: &Choices) {
    let can_hold = place != Place::Strip;
    match action {
        Action::Disabled
        | Action::PenTip
        | Action::NextMonitor
        | Action::CycleStripMode
        | Action::OpenSettings => {}
        Action::Key { combo, tap } => {
            combo_editor(ui, combo);
            if can_hold {
                let mut held = !*tap;
                ui.checkbox(&mut held, "Keep pressed while held");
                *tap = !held;
            }
        }
        Action::Mouse { button, double } => {
            pick(ui, "button", button, MouseButton::ALL, MouseButton::label);
            ui.checkbox(double, "Double click");
        }
        Action::Scroll { direction, amount } => {
            pick(ui, "direction", direction, Direction::ALL, Direction::label);
            ui.add(Slider::new(amount, 0.1..=10.0).text("wheel notches"));
        }
        Action::Media { key } => pick(ui, "media", key, MediaKey::ALL, MediaKey::label),
        Action::Macro { steps } => macro_editor(ui, steps),
        Action::Run { argv } => run_editor(ui, argv),
        Action::PanScroll { speed } => {
            ui.add(Slider::new(speed, 0.1..=10.0).text("notches per cm"));
        }
        Action::PenButton { button } => {
            pick(ui, "pen-button", button, PenButton::ALL, PenButton::label);
        }
        Action::Precision { factor, hold } => {
            ui.add(Slider::new(factor, 1.5..=10.0).text("times slower"));
            hold_or_toggle(ui, hold, can_hold);
        }
        Action::Eraser { hold } | Action::Relative { hold } => {
            hold_or_toggle(ui, hold, can_hold);
        }
        Action::SwitchProfile { to } => {
            let steps = [("next", "Next profile"), ("previous", "Previous profile")];
            let steps = steps.map(|(id, name)| (id.to_owned(), name.to_owned()));
            let options: Vec<_> = steps.into_iter().chain(choices.profiles.clone()).collect();
            pick_id(ui, "profile", to, &options);
        }
        Action::Layer { name, hold } => {
            let layers: Vec<_> = choices
                .layers
                .iter()
                .map(|l| (l.clone(), l.clone()))
                .collect();
            pick_id(ui, "layer", name, &layers);
            hold_or_toggle(ui, hold, can_hold);
        }
        Action::Gesture(gesture) => gesture_editor(ui, gesture, choices),
    }
}

fn hold_or_toggle(ui: &mut Ui, hold: &mut bool, can_hold: bool) {
    if can_hold {
        ui.horizontal(|ui| {
            ui.radio_value(hold, true, "While held");
            ui.radio_value(hold, false, "Switch on and off");
        });
    }
}

fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: &str,
    value: &mut T,
    options: &[T],
    label: fn(T) -> &'static str,
) {
    ComboBox::from_id_salt(salt)
        .width(160.0)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, *option, label(*option));
            }
        });
}

/// Chooses from pairs of an ID and a name. An ID that no longer exists is shown as it is.
pub fn pick_id(ui: &mut Ui, salt: &str, value: &mut String, options: &[(String, String)]) {
    let name = options
        .iter()
        .find(|(id, _)| id == value)
        .map_or(value.as_str(), |(_, n)| n);
    ComboBox::from_id_salt(salt)
        .width(160.0)
        .selected_text(name.to_owned())
        .show_ui(ui, |ui| {
            for (id, name) in options {
                ui.selectable_value(value, id.clone(), name);
            }
        });
}

fn gesture_editor(ui: &mut Ui, gesture: &mut Gesture, choices: &Choices) {
    for (title, action) in [
        ("Tap", &mut gesture.tap),
        ("Hold", &mut gesture.hold),
        ("Double tap", &mut gesture.double_tap),
    ] {
        ui.separator();
        ui.strong(title);
        show(ui, title, action, Place::Gesture, choices);
    }
    ui.separator();
    ui.add(
        Slider::new(&mut gesture.hold_ms, 100..=1000)
            .suffix(" ms")
            .text("to count as held"),
    );
    let gap = Slider::new(&mut gesture.double_tap_ms, 100..=600).suffix(" ms");
    ui.add(gap.text("between taps"));
    if gesture.double_tap != Action::Disabled {
        ui.weak("A single tap waits this long, in case a second one follows.");
    }
}

fn run_editor(ui: &mut Ui, argv: &mut Vec<String>) {
    // One argument per line needs no quoting rules, so there are none to get wrong.
    let mut text = argv.join("\n");
    if ui
        .add(
            TextEdit::multiline(&mut text)
                .desired_rows(3)
                .desired_width(260.0),
        )
        .changed()
    {
        *argv = text.split('\n').map(str::to_owned).collect();
    }
}

fn macro_editor(ui: &mut Ui, steps: &mut Vec<MacroStep>) {
    let mut removed = None;
    let mut moved_up = None;
    for (i, step) in steps.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(format!("{}.", i + 1));
                step_kind(ui, step);
                if ui
                    .add_enabled(i > 0, egui::Button::new("Up").small())
                    .clicked()
                {
                    moved_up = Some(i);
                }
                if ui.small_button("Remove").clicked() {
                    removed = Some(i);
                }
            });
            match step {
                MacroStep::Press(combo) | MacroStep::Release(combo) | MacroStep::Tap(combo) => {
                    combo_editor(ui, combo);
                }
                MacroStep::WaitMs(ms) => {
                    ui.add(DragValue::new(ms).range(1..=60_000).suffix(" ms"));
                }
            }
        });
    }
    if let Some(i) = moved_up {
        steps.swap(i, i - 1);
    }
    if let Some(i) = removed {
        steps.remove(i);
    }
    ui.separator();
    if ui.button("Add step").clicked() {
        steps.push(MacroStep::Tap(default_combo()));
    }
}

fn step_kind(ui: &mut Ui, step: &mut MacroStep) {
    let combo = match step {
        MacroStep::Press(combo) | MacroStep::Release(combo) | MacroStep::Tap(combo) => {
            combo.clone()
        }
        MacroStep::WaitMs(_) => default_combo(),
    };
    let options = [
        (MacroStep::Tap(combo.clone()), "Press and release"),
        (MacroStep::Press(combo.clone()), "Press"),
        (MacroStep::Release(combo), "Release"),
        (MacroStep::WaitMs(50), "Wait"),
    ];
    let same_kind = |a: &MacroStep| std::mem::discriminant(a) == std::mem::discriminant(step);
    let selected = options
        .iter()
        .find(|(s, _)| same_kind(s))
        .map_or("", |(_, label)| label);
    let mut chosen = None;
    ComboBox::from_id_salt("step")
        .width(140.0)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (option, label) in options {
                if ui.selectable_label(label == selected, label).clicked() && label != selected {
                    chosen = Some(option);
                }
            }
        });
    if let Some(chosen) = chosen {
        *step = chosen;
    }
}

fn default_combo() -> KeyCombo {
    "a".parse().expect("`a` is in the key table")
}

/// Edits a shortcut by recording it or by choosing its keys. The compositor acts on some
/// shortcuts before this window can record them, so recording cannot be the only way.
fn combo_editor(ui: &mut Ui, combo: &mut KeyCombo) {
    ui.horizontal_wrapped(|ui| {
        for modifier in actions::main_modifiers() {
            let active = actions::has_key(combo, modifier.code);
            if toggle(ui, active, modifier.label).clicked() {
                *combo = actions::toggle_key(combo, modifier.code);
            }
        }
        key_picker(ui, combo);
        record_button(ui, combo);
    });
}

fn key_picker(ui: &mut Ui, combo: &mut KeyCombo) {
    let current = actions::other_key(combo);
    let label = current
        .and_then(keys::by_code)
        .map_or("No key", |key| key.label);
    let search_id = ui.scope_id().with("search");
    ComboBox::from_id_salt("key")
        .width(120.0)
        .selected_text(label)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut search: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
            ui.add(TextEdit::singleline(&mut search).hint_text("Search keys"));
            let wanted = search.to_lowercase();
            ui.data_mut(|d| d.insert_temp(search_id, search));
            let mut choice = None;
            if wanted.is_empty() && ui.selectable_label(current.is_none(), "No key").clicked() {
                choice = Some(None);
            }
            // The main modifiers have their own buttons.
            for key in &KEYS[actions::main_modifiers().len()..] {
                let matches = key.label.to_lowercase().contains(&wanted)
                    || key.name.contains(wanted.as_str());
                if matches
                    && ui
                        .selectable_label(current == Some(key.code), key.label)
                        .clicked()
                {
                    choice = Some(Some(key.code));
                }
            }
            if let Some(code) = choice {
                *combo = actions::set_other_key(combo, code);
                ui.close();
            }
        });
}

fn record_button(ui: &mut Ui, combo: &mut KeyCombo) {
    // Only one shortcut can be recorded at a time.
    let recording_id = Id::unique("recording-shortcut");
    let this = ui.scope_id().with("record");
    let recording = ui.data(|d| d.get_temp::<Id>(recording_id)) == Some(this);
    let label = if recording { "Press keys…" } else { "Record" };
    let button = toggle(ui, recording, label);
    let stop = |ui: &Ui| ui.data_mut(|d| d.remove::<Id>(recording_id));
    if button.clicked() {
        if recording {
            stop(ui);
        } else {
            ui.data_mut(|d| d.insert_temp(recording_id, this));
            // Otherwise Space and Enter would press the focused button again.
            button.surrender_focus();
        }
        return;
    }
    if !recording {
        return;
    }
    if button.clicked_elsewhere() {
        return stop(ui);
    }
    let recorded = ui.input_mut(|input| {
        let mut recorded = None;
        input.events.retain(|event| match event {
            egui::Event::Key {
                key,
                physical_key,
                pressed,
                modifiers,
                repeat: false,
            } => {
                if *pressed && recorded.is_none() {
                    // Bindings are physical keys, whatever the keyboard layout is.
                    recorded = actions::recorded_combo(physical_key.unwrap_or(*key), *modifiers);
                }
                false
            }
            // Copy, cut and paste arrive as these instead of as key presses.
            egui::Event::Copy => {
                recorded = "ctrl+c".parse().ok();
                false
            }
            egui::Event::Cut => {
                recorded = "ctrl+x".parse().ok();
                false
            }
            egui::Event::Paste(_) => {
                recorded = "ctrl+v".parse().ok();
                false
            }
            egui::Event::Key { .. } | egui::Event::Text(_) => false,
            _ => true,
        });
        recorded
    });
    if let Some(recorded) = recorded {
        *combo = recorded;
        stop(ui);
    } else {
        ui.colored_label(theme::palette(ui).text_weak, "Add Meta with its button.");
    }
}

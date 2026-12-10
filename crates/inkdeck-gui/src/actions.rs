//! Names, descriptions and starting values for actions, and the conversion of key presses.

use eframe::egui::{Key, Modifiers};
use inkdeck_core::actions::{
    Action, Direction, Gesture, MacroStep, MediaKey, MouseButton, PenButton,
};
use inkdeck_core::keys::{self, KeyCombo};

/// The choices in the action menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Disabled,
    Key,
    Mouse,
    Scroll,
    Media,
    Macro,
    Run,
    Gesture,
    Layer,
    PenTip,
    PenButton,
    PanScroll,
    Eraser,
    Precision,
    Relative,
    NextMonitor,
    SwitchProfile,
    CycleStripMode,
    OpenSettings,
}

/// Where an action is used, which limits the choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Button,
    PenTip,
    Strip,
    /// Inside a gesture.
    Gesture,
}

impl Kind {
    pub const ALL: [Self; 19] = [
        Self::Disabled,
        Self::Key,
        Self::Mouse,
        Self::Scroll,
        Self::Media,
        Self::Macro,
        Self::Run,
        Self::Gesture,
        Self::Layer,
        Self::PenTip,
        Self::PenButton,
        Self::PanScroll,
        Self::Eraser,
        Self::Precision,
        Self::Relative,
        Self::NextMonitor,
        Self::SwitchProfile,
        Self::CycleStripMode,
        Self::OpenSettings,
    ];

    pub fn of(action: &Action) -> Self {
        match action {
            Action::Disabled => Self::Disabled,
            Action::Key { .. } => Self::Key,
            Action::Mouse { .. } => Self::Mouse,
            Action::Scroll { .. } => Self::Scroll,
            Action::Media { .. } => Self::Media,
            Action::Macro { .. } => Self::Macro,
            Action::Run { .. } => Self::Run,
            Action::PanScroll { .. } => Self::PanScroll,
            Action::PenButton { .. } => Self::PenButton,
            Action::PenTip => Self::PenTip,
            Action::Eraser { .. } => Self::Eraser,
            Action::Precision { .. } => Self::Precision,
            Action::Relative { .. } => Self::Relative,
            Action::NextMonitor => Self::NextMonitor,
            Action::SwitchProfile { .. } => Self::SwitchProfile,
            Action::CycleStripMode => Self::CycleStripMode,
            Action::OpenSettings => Self::OpenSettings,
            Action::Layer { .. } => Self::Layer,
            Action::Gesture(_) => Self::Gesture,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Do nothing",
            Self::Key => "Keyboard shortcut",
            Self::Mouse => "Mouse button",
            Self::Scroll => "Scroll",
            Self::Media => "Media key",
            Self::Macro => "Macro",
            Self::Run => "Run a program",
            Self::Gesture => "Tap / hold / double tap",
            Self::Layer => "Layer",
            Self::PenTip => "Draw",
            Self::PenButton => "Pen button",
            Self::PanScroll => "Scroll with the pen",
            Self::Eraser => "Eraser",
            Self::Precision => "Precision mode",
            Self::Relative => "Mouse mode",
            Self::NextMonitor => "Next monitor",
            Self::SwitchProfile => "Switch profile",
            Self::CycleStripMode => "Next strip function",
            Self::OpenSettings => "Open these settings",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Disabled => "This control is turned off.",
            Self::Key => "Modifiers on their own work too, for example to hold Shift.",
            Self::Mouse => "Acts at the position of the mouse pointer.",
            Self::Scroll => "Scrolls once for each press, or for each step on the strip.",
            Self::Media => "Works in most media players.",
            Self::Macro => "Plays a sequence of keys. Keys still down at the end are released.",
            Self::Run => "The first line is the program. Each further line is one argument.",
            Self::Gesture => "Does different things depending on how it is pressed.",
            Self::Layer => "Gives the other controls their actions from a layer.",
            Self::PenTip => "The normal function of the tip.",
            Self::PenButton => "Drawing apps see a real pen button and decide what it does.",
            Self::PanScroll => "Moving the pen scrolls while this is held.",
            Self::Eraser => "Drawing apps see the eraser instead of the pen.",
            Self::Precision => "Slows the cursor down for detailed work.",
            Self::Relative => "The pen moves the cursor the way a mouse does.",
            Self::NextMonitor => "Maps the tablet to the next monitor, from left to right.",
            Self::SwitchProfile => "Changes the active profile.",
            Self::CycleStripMode => "Switches the touch strip to its next function.",
            Self::OpenSettings => "Opens this window.",
        }
    }

    /// Offered only with advanced options on.
    pub fn is_advanced(self) -> bool {
        matches!(
            self,
            Self::Macro
                | Self::Run
                | Self::Gesture
                | Self::Layer
                | Self::PanScroll
                | Self::Precision
                | Self::Relative
                | Self::NextMonitor
                | Self::SwitchProfile
                | Self::OpenSettings
        )
    }

    pub fn is_available(self, place: Place, has_layers: bool) -> bool {
        match self {
            Self::PenTip => place == Place::PenTip,
            Self::Gesture => place == Place::Button,
            Self::PanScroll => place != Place::Strip,
            // Elsewhere it would always be invalid, because there is no layer to choose.
            Self::Layer => has_layers,
            _ => true,
        }
    }

    /// A new action of this kind. On the strip nothing can be held, so modes are toggled.
    pub fn create(self, place: Place, first_layer: Option<&str>) -> Action {
        let hold = place != Place::Strip;
        match self {
            Self::Disabled => Action::Disabled,
            Self::Key => Action::key("ctrl+z").unwrap_or_default(),
            Self::Mouse => Action::Mouse {
                button: MouseButton::Right,
                double: false,
            },
            Self::Scroll => Action::Scroll {
                direction: Direction::Up,
                amount: 1.0,
            },
            Self::Media => Action::Media {
                key: MediaKey::PlayPause,
            },
            Self::Macro => Action::Macro {
                steps: vec![MacroStep::WaitMs(50)],
            },
            Self::Run => Action::Run {
                argv: vec!["krita".into()],
            },
            Self::Gesture => Action::Gesture(Box::new(Gesture {
                tap: Action::key("ctrl+z").unwrap_or_default(),
                ..Gesture::default()
            })),
            Self::Layer => Action::Layer {
                name: first_layer.unwrap_or_default().to_owned(),
                hold,
            },
            Self::PenTip => Action::PenTip,
            Self::PenButton => Action::PenButton {
                button: PenButton::Primary,
            },
            Self::PanScroll => Action::PanScroll { speed: 1.0 },
            Self::Eraser => Action::Eraser { hold },
            Self::Precision => Action::Precision { factor: 3.0, hold },
            Self::Relative => Action::Relative { hold: false },
            Self::NextMonitor => Action::NextMonitor,
            Self::SwitchProfile => Action::SwitchProfile { to: "next".into() },
            Self::CycleStripMode => Action::CycleStripMode,
            Self::OpenSettings => Action::OpenSettings,
        }
    }
}

/// A short description, such as `Ctrl + Z`.
pub fn describe(action: &Action) -> String {
    match action {
        Action::Key { combo, .. } => combo.label(),
        Action::Mouse {
            button,
            double: true,
        } => format!("{} double click", button.label()),
        Action::Mouse { button, .. } => format!("{} click", button.label()),
        Action::Scroll { direction, .. } => {
            format!("Scroll {}", direction.label().to_lowercase())
        }
        Action::Media { key } => key.label().to_owned(),
        Action::Run { argv } => match argv.first() {
            Some(program) => format!("Run {program}"),
            None => Kind::Run.label().to_owned(),
        },
        Action::Layer { name, .. } => format!("Layer: {name}"),
        Action::SwitchProfile { to } => format!("Profile: {to}"),
        Action::Gesture(gesture) => {
            let parts = [&gesture.tap, &gesture.hold, &gesture.double_tap];
            let parts: Vec<String> = parts
                .into_iter()
                .filter(|action| **action != Action::Disabled)
                .map(describe)
                .collect();
            if parts.is_empty() {
                Kind::Disabled.label().to_owned()
            } else {
                parts.join(" / ")
            }
        }
        other => Kind::of(other).label().to_owned(),
    }
}

/// The modifiers that have their own buttons in the shortcut editor.
pub fn main_modifiers() -> &'static [keys::KeyInfo] {
    &keys::modifiers()[..4]
}

pub fn has_key(combo: &KeyCombo, code: u16) -> bool {
    combo.codes().contains(&code)
}

/// Adds or removes a key. Removing the last one changes nothing, since a shortcut cannot be
/// empty.
pub fn toggle_key(combo: &KeyCombo, code: u16) -> KeyCombo {
    let mut codes = combo.codes().to_vec();
    match codes.iter().position(|c| *c == code) {
        Some(i) => {
            codes.remove(i);
        }
        None => codes.push(code),
    }
    KeyCombo::new(codes).unwrap_or_else(|_| combo.clone())
}

/// The key next to the main modifiers, if there is one.
pub fn other_key(combo: &KeyCombo) -> Option<u16> {
    combo
        .codes()
        .iter()
        .copied()
        .find(|code| !is_main_modifier(*code))
}

/// Replaces everything but the main modifiers with `code`, or with nothing. As in
/// [`toggle_key`], the result is never empty.
pub fn set_other_key(combo: &KeyCombo, code: Option<u16>) -> KeyCombo {
    let modifiers = combo
        .codes()
        .iter()
        .copied()
        .filter(|code| is_main_modifier(*code));
    KeyCombo::new(modifiers.chain(code)).unwrap_or_else(|_| combo.clone())
}

fn is_main_modifier(code: u16) -> bool {
    main_modifiers().iter().any(|key| key.code == code)
}

/// Converts a recorded key press. The Meta key is missing because the toolkit does not report
/// it, so it can only be added with its button.
pub fn recorded_combo(key: Key, modifiers: Modifiers) -> Option<KeyCombo> {
    let held = [
        (modifiers.ctrl, "ctrl"),
        (modifiers.shift, "shift"),
        (modifiers.alt, "alt"),
    ];
    let names = held
        .into_iter()
        .filter(|(down, _)| *down)
        .map(|(_, name)| name);
    let code = |name: &str| keys::by_name(name).map(|key| key.code);
    let codes: Option<Vec<u16>> = names.chain([key_name(key)?]).map(code).collect();
    KeyCombo::new(codes?).ok()
}

/// The name that Inkdeck uses for one of the toolkit's keys.
fn key_name(key: Key) -> Option<&'static str> {
    let name = match key {
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::ArrowDown => "down",
        Key::OpenBracket => "bracketleft",
        Key::CloseBracket => "bracketright",
        Key::Equals | Key::Plus => "equal",
        Key::Backtick => "grave",
        Key::Quote => "apostrophe",
        // The rest have the same names, apart from capital letters.
        other => other.name(),
    };
    keys::by_name(name).map(|key| key.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdeck_core::config::{Profile, StripMode};
    use inkdeck_core::device::{DeviceDescription, PEN_TIP};

    fn combo(text: &str) -> KeyCombo {
        text.parse().unwrap()
    }

    #[test]
    fn every_choice_creates_a_valid_action_of_its_kind() {
        let device = DeviceDescription::hs611();
        for place in [Place::Button, Place::PenTip, Place::Strip, Place::Gesture] {
            for kind in Kind::ALL
                .into_iter()
                .filter(|kind| kind.is_available(place, true))
            {
                let action = kind.create(place, Some("alt"));
                assert_eq!(Kind::of(&action), kind);
                assert!(!describe(&action).is_empty());

                let mut profile = Profile::new("Test");
                profile.layers.insert("alt".into(), Default::default());
                match place {
                    Place::Button => profile.set_binding("key1", action),
                    Place::PenTip => profile.set_binding(PEN_TIP, action),
                    Place::Gesture => {
                        let gesture = Gesture {
                            hold: action,
                            ..Gesture::default()
                        };
                        profile.set_binding("key1", Action::Gesture(Box::new(gesture)));
                    }
                    Place::Strip => profile.strip.modes.push(StripMode {
                        name: "Test".into(),
                        up: action,
                        down: Action::Disabled,
                        steps_per_unit: 1.0,
                    }),
                }
                let result = profile.validate(&device);
                assert_eq!(result, Ok(()), "{kind:?} in {place:?}");
            }
        }
    }

    #[test]
    fn shortcuts_can_be_edited_but_never_emptied() {
        let code = |name| keys::by_name(name).unwrap().code;
        let undo = combo("ctrl+z");
        assert_eq!(toggle_key(&undo, code("shift")), combo("ctrl+shift+z"));
        assert_eq!(toggle_key(&combo("ctrl"), code("ctrl")), combo("ctrl"));
        assert_eq!(other_key(&undo), Some(code("z")));
        assert_eq!(other_key(&combo("ctrl+shift")), None);
        assert_eq!(set_other_key(&undo, Some(code("y"))), combo("ctrl+y"));
        assert_eq!(set_other_key(&undo, None), combo("ctrl"));
        assert_eq!(set_other_key(&combo("z"), None), combo("z"));
        // AltGr has no button of its own, so it counts as the other key.
        assert_eq!(other_key(&combo("altgr")), Some(code("altgr")));
    }

    #[test]
    fn recorded_keys_are_recognised() {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        assert_eq!(recorded_combo(Key::Z, ctrl), Some(combo("ctrl+z")));
        assert_eq!(recorded_combo(Key::F5, shift), Some(combo("shift+f5")));
        for (key, name) in [
            (Key::A, "a"),
            (Key::Num7, "7"),
            (Key::Escape, "escape"),
            (Key::Space, "space"),
            (Key::Enter, "enter"),
            (Key::PageDown, "pagedown"),
            (Key::ArrowLeft, "left"),
            (Key::OpenBracket, "bracketleft"),
            (Key::Minus, "minus"),
            (Key::Equals, "equal"),
            (Key::Comma, "comma"),
            (Key::Period, "period"),
            (Key::Slash, "slash"),
            (Key::Semicolon, "semicolon"),
            (Key::Backslash, "backslash"),
        ] {
            assert_eq!(
                recorded_combo(key, Modifiers::NONE),
                Some(combo(name)),
                "{key:?}"
            );
        }
    }
}

//! What a control can do ([`Action`]) and the state machine that does it ([`engine::Engine`]).

pub mod engine;

use serde::{Deserialize, Serialize};

use crate::keys::KeyCombo;

/// The behaviour bound to a control.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    #[default]
    Disabled,
    /// Presses a key combination. It stays down with the control, or is tapped once.
    Key {
        combo: KeyCombo,
        #[serde(default, skip_serializing_if = "is_false")]
        tap: bool,
    },
    Mouse {
        button: MouseButton,
        #[serde(default, skip_serializing_if = "is_false")]
        double: bool,
    },
    Scroll {
        direction: Direction,
        /// Wheel notches. Fractions produce high-resolution scrolling.
        #[serde(default = "one")]
        amount: f64,
    },
    Media {
        key: MediaKey,
    },
    Macro {
        steps: Vec<MacroStep>,
    },
    /// Starts a program. The arguments are passed as they are, without a shell.
    Run {
        argv: Vec<String>,
    },
    /// While held, pen movement scrolls.
    PanScroll {
        /// Wheel notches per centimetre.
        #[serde(default = "one")]
        speed: f64,
    },
    /// Presses a button of the virtual pen, so applications see a native pen button.
    PenButton {
        button: PenButton,
    },
    /// Normal drawing. Only valid for the pen tip.
    PenTip,
    Eraser {
        #[serde(default = "yes")]
        hold: bool,
    },
    /// Slows the cursor down by `factor` around the current pen position.
    Precision {
        #[serde(default = "default_precision")]
        factor: f64,
        #[serde(default = "yes")]
        hold: bool,
    },
    /// Switches between absolute and mouse-like movement.
    Relative {
        #[serde(default)]
        hold: bool,
    },
    NextMonitor,
    SwitchProfile {
        /// `next`, `previous` or a profile ID.
        to: String,
    },
    CycleStripMode,
    OpenSettings,
    /// Activates a set of alternative bindings (see `layers` in the profile).
    Layer {
        name: String,
        #[serde(default = "yes")]
        hold: bool,
    },
    /// Up to three different actions on one control, chosen by how it is pressed.
    Gesture(Box<Gesture>),
}

impl Action {
    pub fn key(combo: &str) -> Option<Self> {
        combo
            .parse()
            .ok()
            .map(|combo| Self::Key { combo, tap: false })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gesture {
    #[serde(default)]
    pub tap: Action,
    #[serde(default)]
    pub hold: Action,
    #[serde(default)]
    pub double_tap: Action,
    /// How long the control must stay down to count as held.
    #[serde(default = "default_hold_ms")]
    pub hold_ms: u32,
    /// How soon the second press must follow. A tap waits this long when `double_tap` is bound.
    #[serde(default = "default_double_tap_ms")]
    pub double_tap_ms: u32,
}

impl Default for Gesture {
    fn default() -> Self {
        Self {
            tap: Action::Disabled,
            hold: Action::Disabled,
            double_tap: Action::Disabled,
            hold_ms: default_hold_ms(),
            double_tap_ms: default_double_tap_ms(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroStep {
    Press(KeyCombo),
    Release(KeyCombo),
    Tap(KeyCombo),
    WaitMs(u32),
}

/// Declares a fieldless enum with its list of variants and labels for the settings app.
macro_rules! choices {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
        }
    };
}

choices!(MouseButton {
    Left => "Left",
    Right => "Right",
    Middle => "Middle",
    Back => "Back",
    Forward => "Forward",
});

choices!(Direction { Up => "Up", Down => "Down", Left => "Left", Right => "Right" });

choices!(PenButton {
    Primary => "Pen button 1 (middle click in most apps)",
    Secondary => "Pen button 2 (right click in most apps)",
});

choices!(MediaKey {
    PlayPause => "Play / pause",
    Next => "Next track",
    Previous => "Previous track",
    Stop => "Stop",
    VolumeUp => "Volume up",
    VolumeDown => "Volume down",
    Mute => "Mute",
});

impl MediaKey {
    /// The evdev code, taken from the shared key table.
    pub fn code(self) -> u16 {
        match self {
            Self::PlayPause => 164,
            Self::Next => 163,
            Self::Previous => 165,
            Self::Stop => 166,
            Self::VolumeUp => 115,
            Self::VolumeDown => 114,
            Self::Mute => 113,
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn yes() -> bool {
    true
}

fn one() -> f64 {
    1.0
}

fn default_precision() -> f64 {
    3.0
}

/// Long enough that an ordinary press is never taken for a hold: normal taps measured on the HS611
/// took 170 to 320 ms, and 300 ms turned some of them into holds.
fn default_hold_ms() -> u32 {
    500
}

fn default_double_tap_ms() -> u32 {
    250
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;

    #[test]
    fn media_codes_match_the_key_table() {
        for (media, name) in [
            (MediaKey::PlayPause, "playpause"),
            (MediaKey::Next, "nexttrack"),
            (MediaKey::Previous, "previoustrack"),
            (MediaKey::Stop, "stop"),
            (MediaKey::VolumeUp, "volumeup"),
            (MediaKey::VolumeDown, "volumedown"),
            (MediaKey::Mute, "mute"),
        ] {
            assert_eq!(
                Some(media.code()),
                keys::by_name(name).map(|k| k.code),
                "{name}"
            );
        }
    }
}

//! Key names and key combinations.
//!
//! Codes are Linux evdev codes, stored as plain numbers. They identify physical keys, and the
//! labels name those keys as printed on a US keyboard.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInfo {
    /// Name used in config files.
    pub name: &'static str,
    /// Name shown to the user.
    pub label: &'static str,
    pub code: u16,
}

const fn key(name: &'static str, label: &'static str, code: u16) -> KeyInfo {
    KeyInfo { name, label, code }
}

/// How many entries at the start of [`KEYS`] are modifiers.
const MODIFIER_COUNT: usize = 8;

/// Every key that can be bound, modifiers first.
#[rustfmt::skip]
pub const KEYS: &[KeyInfo] = &[
    key("ctrl", "Ctrl", 29),
    key("shift", "Shift", 42),
    key("alt", "Alt", 56),
    key("meta", "Meta", 125),
    key("rightctrl", "Right Ctrl", 97),
    key("rightshift", "Right Shift", 54),
    key("altgr", "AltGr", 100),
    key("rightmeta", "Right Meta", 126),
    key("a", "A", 30),
    key("b", "B", 48),
    key("c", "C", 46),
    key("d", "D", 32),
    key("e", "E", 18),
    key("f", "F", 33),
    key("g", "G", 34),
    key("h", "H", 35),
    key("i", "I", 23),
    key("j", "J", 36),
    key("k", "K", 37),
    key("l", "L", 38),
    key("m", "M", 50),
    key("n", "N", 49),
    key("o", "O", 24),
    key("p", "P", 25),
    key("q", "Q", 16),
    key("r", "R", 19),
    key("s", "S", 31),
    key("t", "T", 20),
    key("u", "U", 22),
    key("v", "V", 47),
    key("w", "W", 17),
    key("x", "X", 45),
    key("y", "Y", 21),
    key("z", "Z", 44),
    key("1", "1", 2),
    key("2", "2", 3),
    key("3", "3", 4),
    key("4", "4", 5),
    key("5", "5", 6),
    key("6", "6", 7),
    key("7", "7", 8),
    key("8", "8", 9),
    key("9", "9", 10),
    key("0", "0", 11),
    key("f1", "F1", 59),
    key("f2", "F2", 60),
    key("f3", "F3", 61),
    key("f4", "F4", 62),
    key("f5", "F5", 63),
    key("f6", "F6", 64),
    key("f7", "F7", 65),
    key("f8", "F8", 66),
    key("f9", "F9", 67),
    key("f10", "F10", 68),
    key("f11", "F11", 87),
    key("f12", "F12", 88),
    key("f13", "F13", 183),
    key("f14", "F14", 184),
    key("f15", "F15", 185),
    key("f16", "F16", 186),
    key("f17", "F17", 187),
    key("f18", "F18", 188),
    key("f19", "F19", 189),
    key("f20", "F20", 190),
    key("f21", "F21", 191),
    key("f22", "F22", 192),
    key("f23", "F23", 193),
    key("f24", "F24", 194),
    key("escape", "Esc", 1),
    key("tab", "Tab", 15),
    key("capslock", "Caps Lock", 58),
    key("space", "Space", 57),
    key("enter", "Enter", 28),
    key("backspace", "Backspace", 14),
    key("insert", "Insert", 110),
    key("delete", "Delete", 111),
    key("home", "Home", 102),
    key("end", "End", 107),
    key("pageup", "Page Up", 104),
    key("pagedown", "Page Down", 109),
    key("left", "Left", 105),
    key("right", "Right", 106),
    key("up", "Up", 103),
    key("down", "Down", 108),
    key("print", "Print Screen", 99),
    key("scrolllock", "Scroll Lock", 70),
    key("pause", "Pause", 119),
    key("menu", "Menu", 127),
    key("minus", "-", 12),
    key("equal", "=", 13),
    key("bracketleft", "[", 26),
    key("bracketright", "]", 27),
    key("backslash", "\\", 43),
    key("semicolon", ";", 39),
    key("apostrophe", "'", 40),
    key("grave", "`", 41),
    key("comma", ",", 51),
    key("period", ".", 52),
    key("slash", "/", 53),
    key("less", "<", 86),
    key("numlock", "Num Lock", 69),
    key("kpdivide", "Keypad /", 98),
    key("kpmultiply", "Keypad *", 55),
    key("kpminus", "Keypad -", 74),
    key("kpplus", "Keypad +", 78),
    key("kpenter", "Keypad Enter", 96),
    key("kpdot", "Keypad .", 83),
    key("kp0", "Keypad 0", 82),
    key("kp1", "Keypad 1", 79),
    key("kp2", "Keypad 2", 80),
    key("kp3", "Keypad 3", 81),
    key("kp4", "Keypad 4", 75),
    key("kp5", "Keypad 5", 76),
    key("kp6", "Keypad 6", 77),
    key("kp7", "Keypad 7", 71),
    key("kp8", "Keypad 8", 72),
    key("kp9", "Keypad 9", 73),
    key("mute", "Mute", 113),
    key("volumedown", "Volume Down", 114),
    key("volumeup", "Volume Up", 115),
    key("playpause", "Play/Pause", 164),
    key("nexttrack", "Next Track", 163),
    key("previoustrack", "Previous Track", 165),
    key("stop", "Stop", 166),
    key("micmute", "Mic Mute", 248),
    key("brightnessdown", "Brightness Down", 224),
    key("brightnessup", "Brightness Up", 225),
    key("calculator", "Calculator", 140),
    key("mail", "Mail", 155),
    key("browser", "Browser Home", 172),
    key("search", "Search", 217),
    key("back", "Browser Back", 158),
    key("forward", "Browser Forward", 159),
    key("refresh", "Browser Refresh", 173),
    key("undo", "Undo", 131),
    key("redo", "Redo", 182),
    key("cut", "Cut", 137),
    key("copy", "Copy", 133),
    key("paste", "Paste", 135),
    key("zoomin", "Zoom In", 418),
    key("zoomout", "Zoom Out", 419),
];

/// Alternative spellings accepted when reading config files.
const ALIASES: &[(&str, &str)] = &[
    ("control", "ctrl"),
    ("super", "meta"),
    ("win", "meta"),
    ("esc", "escape"),
    ("return", "enter"),
    ("del", "delete"),
    ("[", "bracketleft"),
    ("]", "bracketright"),
    ("-", "minus"),
    ("=", "equal"),
    (",", "comma"),
    (".", "period"),
    ("/", "slash"),
];

pub fn by_name(name: &str) -> Option<&'static KeyInfo> {
    let lower = name.to_ascii_lowercase();
    let canonical = ALIASES
        .iter()
        .find(|(a, _)| *a == lower)
        .map_or(lower.as_str(), |(_, c)| c);
    KEYS.iter().find(|k| k.name == canonical)
}

pub fn by_code(code: u16) -> Option<&'static KeyInfo> {
    KEYS.iter().find(|k| k.code == code)
}

pub fn modifiers() -> &'static [KeyInfo] {
    &KEYS[..MODIFIER_COUNT]
}

pub fn is_modifier(code: u16) -> bool {
    modifiers().iter().any(|k| k.code == code)
}

/// One or more keys pressed together, in press order. Config files write it as `ctrl+shift+z`.
///
/// A combination of only modifiers is valid: that is how "hold Shift" is expressed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyCombo(Vec<u16>);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ComboError {
    #[error("the key combination is empty")]
    Empty,
    #[error("unknown key `{0}`")]
    UnknownKey(String),
    #[error("`{0}` appears twice in the key combination")]
    Duplicate(&'static str),
}

impl KeyCombo {
    /// Builds a combination from known codes, moving modifiers to the front so that they are
    /// pressed first and released last.
    pub fn new(codes: impl IntoIterator<Item = u16>) -> Result<Self, ComboError> {
        let mut combo: Vec<u16> = Vec::new();
        for code in codes {
            let info = by_code(code).ok_or_else(|| ComboError::UnknownKey(code.to_string()))?;
            if combo.contains(&code) {
                return Err(ComboError::Duplicate(info.name));
            }
            combo.push(code);
        }
        if combo.is_empty() {
            return Err(ComboError::Empty);
        }
        combo.sort_by_key(|code| !is_modifier(*code));
        Ok(Self(combo))
    }

    pub fn codes(&self) -> &[u16] {
        &self.0
    }

    /// Human-readable form, for example `Ctrl + Shift + Z`.
    pub fn label(&self) -> String {
        self.join(" + ", |k| k.label)
    }

    fn join(&self, separator: &str, part: impl Fn(&KeyInfo) -> &'static str) -> String {
        let parts: Vec<_> = self
            .0
            .iter()
            .filter_map(|c| by_code(*c))
            .map(part)
            .collect();
        parts.join(separator)
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.join("+", |k| k.name))
    }
}

impl FromStr for KeyCombo {
    type Err = ComboError;

    fn from_str(text: &str) -> Result<Self, ComboError> {
        if text.trim().is_empty() {
            return Err(ComboError::Empty);
        }
        let code = |part: &str| {
            by_name(part.trim())
                .map(|k| k.code)
                .ok_or_else(|| ComboError::UnknownKey(part.into()))
        };
        Self::new(text.split('+').map(code).collect::<Result<Vec<_>, _>>()?)
    }
}

impl TryFrom<String> for KeyCombo {
    type Error = ComboError;

    fn try_from(text: String) -> Result<Self, ComboError> {
        text.parse()
    }
}

impl From<KeyCombo> for String {
    fn from(combo: KeyCombo) -> String {
        combo.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_no_duplicates_and_starts_with_the_modifiers() {
        for (i, a) in KEYS.iter().enumerate() {
            assert!(
                KEYS[i + 1..]
                    .iter()
                    .all(|b| a.name != b.name && a.code != b.code),
                "{a:?}"
            );
        }
        assert_eq!(modifiers().last().map(|k| k.name), Some("rightmeta"));
        assert!(ALIASES.iter().all(|(alias, _)| by_name(alias).is_some()));
    }

    #[test]
    fn every_key_round_trips_through_text() {
        for k in KEYS {
            let combo: KeyCombo = k.name.parse().unwrap();
            assert_eq!(combo.codes(), [k.code]);
            assert_eq!(combo.to_string(), k.name);
        }
    }

    #[test]
    fn modifiers_are_pressed_first() {
        let combo: KeyCombo = "Z + Shift + control".parse().unwrap();
        assert_eq!(combo.to_string(), "shift+ctrl+z");
        assert_eq!(combo.label(), "Shift + Ctrl + Z");
    }

    #[test]
    fn bad_combinations_name_the_problem() {
        assert_eq!("".parse::<KeyCombo>(), Err(ComboError::Empty));
        assert_eq!(
            "ctrl+nope".parse::<KeyCombo>(),
            Err(ComboError::UnknownKey("nope".into()))
        );
        assert_eq!(
            "ctrl+control".parse::<KeyCombo>(),
            Err(ComboError::Duplicate("ctrl"))
        );
    }
}

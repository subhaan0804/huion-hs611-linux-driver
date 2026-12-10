//! User configuration: profiles and settings, as stored in TOML files.
//!
//! Parsing is lenient about keys it does not know, so a file written by a newer version
//! survives an older one: [`Document`] puts such keys back when it saves. Validation is strict
//! and reports the exact path of the value at fault.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::actions::{Action, MacroStep, PenButton};
use crate::device::{DeviceDescription, PEN_LOWER, PEN_TIP, PEN_UPPER};
use crate::geometry::{Rect, Rotation};

pub const SCHEMA: u32 = 1;
pub const MAX_STRIP_MODES: usize = 4;
const MAX_MACRO_STEPS: usize = 256;
const MAX_DELAY_MS: u32 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {message}")]
pub struct ConfigError {
    /// Dotted path of the value at fault, such as `keys.key3.factor`.
    pub path: String,
    pub message: String,
}

impl ConfigError {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default = "schema")]
    pub schema: u32,
    pub name: String,
    #[serde(default)]
    pub area: AreaConfig,
    #[serde(default)]
    pub mapping: Mapping,
    #[serde(default)]
    pub pen: PenConfig,
    /// Bindings of press keys and media keys, by control ID.
    #[serde(default)]
    pub keys: BTreeMap<String, Action>,
    #[serde(default)]
    pub strip: StripConfig,
    /// Alternative bindings, by layer name and then control ID. A control that a layer leaves
    /// out keeps its normal binding.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<String, BTreeMap<String, Action>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AreaConfig {
    /// The active area, as fractions of the tablet surface after rotation.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotation: Rotation,
    /// Keeps the area in the screen's proportions while it is edited.
    pub lock_aspect: bool,
    pub outside: OutsideArea,
}

impl AreaConfig {
    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.w, self.h)
    }

    pub fn set_rect(&mut self, r: Rect) {
        (self.x, self.y, self.w, self.h) = (r.x, r.y, r.w, r.h);
    }
}

impl Default for AreaConfig {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            rotation: Rotation::R0,
            lock_aspect: false,
            outside: OutsideArea::Clamp,
        }
    }
}

/// What happens when the pen leaves the active area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutsideArea {
    #[default]
    Clamp,
    Ignore,
}

/// The part of the desktop that the active area covers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum Mapping {
    #[default]
    All,
    Monitor {
        monitor: String,
    },
    /// A region of one monitor, as fractions of its size.
    Region {
        monitor: String,
        region: Rect,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PenConfig {
    pub mode: PenMode,
    /// Pressure below this fraction counts as not touching.
    pub tip_threshold: f64,
    /// Control points `[x1, y1, x2, y2]` of the pressure curve.
    pub curve: [f64; 4],
    pub pressure_min: f64,
    pub pressure_max: f64,
    pub tilt: bool,
    /// 0 is off and 1 is the strongest.
    pub smoothing: f64,
    /// Mouse counts per millimetre in relative mode.
    pub sensitivity: f64,
    pub tip: Action,
    pub lower: Action,
    pub upper: Action,
}

impl Default for PenConfig {
    fn default() -> Self {
        Self {
            mode: PenMode::Absolute,
            tip_threshold: 0.0,
            curve: CURVE_LINEAR,
            pressure_min: 0.0,
            pressure_max: 1.0,
            tilt: true,
            smoothing: 0.0,
            sensitivity: 12.0,
            tip: Action::PenTip,
            // The lower button is the one pressed most. As pen button 1 it is a middle click in
            // Qt and GTK apps, which pastes the selection, so it gets the right click instead.
            lower: Action::PenButton {
                button: PenButton::Secondary,
            },
            upper: Action::PenButton {
                button: PenButton::Primary,
            },
        }
    }
}

pub const CURVE_SOFT: [f64; 4] = [0.1, 0.4, 0.6, 1.0];
pub const CURVE_LINEAR: [f64; 4] = [0.25, 0.25, 0.75, 0.75];
pub const CURVE_FIRM: [f64; 4] = [0.4, 0.0, 0.9, 0.6];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PenMode {
    #[default]
    Absolute,
    Relative,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StripConfig {
    #[serde(rename = "mode")]
    pub modes: Vec<StripMode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StripMode {
    pub name: String,
    #[serde(default)]
    pub up: Action,
    #[serde(default)]
    pub down: Action,
    /// Steps fired for each position the finger moves.
    #[serde(default = "one")]
    pub steps_per_unit: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub active_profile: String,
    pub notifications: bool,
    pub tray: bool,
    pub theme: Theme,
    /// Shows every option in the settings app. Off, it shows what most people need.
    pub advanced: bool,
    #[serde(rename = "app_rule")]
    pub app_rules: Vec<AppRule>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            active_profile: "default".into(),
            notifications: true,
            tray: true,
            theme: Theme::System,
            advanced: false,
            app_rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

/// Uses `profile` while a window of the application `app_id` has focus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRule {
    pub app_id: String,
    pub profile: String,
}

impl Profile {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema: SCHEMA,
            name: name.into(),
            area: AreaConfig::default(),
            mapping: Mapping::default(),
            pen: PenConfig::default(),
            keys: BTreeMap::new(),
            strip: StripConfig::default(),
            layers: BTreeMap::new(),
        }
    }

    /// The profile created on first run. Every key does what it did in the tablet's normal mode
    /// (captured on 2026-12-02), so nothing changes until the user customises it. Key 10 also
    /// switches the touch strip's function when held, because the strip has no factory function.
    pub fn starter() -> Self {
        use crate::actions::{Direction, Gesture, MediaKey};

        let mut profile = Self::new("Default");
        let shortcuts = [
            ("key1", "b"),
            ("key2", "bracketright"),
            ("key3", "bracketleft"),
            ("key4", "ctrl+kpplus"),
            ("key5", "ctrl+kpminus"),
            ("key6", "space"),
            ("key7", "f6"),
            ("key8", "ctrl+shift+alt+n"),
            ("key9", "ctrl+alt+z"),
            ("media7", "meta+tab"),
            ("media8", "meta+d"),
        ];
        for (id, combo) in shortcuts {
            profile
                .keys
                .insert(id.into(), Action::key(combo).unwrap_or_default());
        }
        let media = [
            ("media1", MediaKey::Mute),
            ("media2", MediaKey::VolumeDown),
            ("media3", MediaKey::VolumeUp),
            ("media4", MediaKey::Previous),
            ("media5", MediaKey::PlayPause),
            ("media6", MediaKey::Next),
        ];
        for (id, key) in media {
            profile.keys.insert(id.into(), Action::Media { key });
        }
        profile.keys.insert(
            "key10".into(),
            Action::Gesture(Box::new(Gesture {
                tap: Action::key("ctrl+s").unwrap_or_default(),
                hold: Action::CycleStripMode,
                ..Gesture::default()
            })),
        );

        let scroll = |direction| Action::Scroll {
            direction,
            amount: 1.0,
        };
        let key = |combo| Action::key(combo).unwrap_or_default();
        let mode = |name: &str, up, down| StripMode {
            name: name.into(),
            up,
            down,
            steps_per_unit: 1.0,
        };
        profile.strip.modes = vec![
            mode("Scroll", scroll(Direction::Up), scroll(Direction::Down)),
            mode("Zoom", key("ctrl+equal"), key("ctrl+minus")),
            mode("Brush size", key("bracketright"), key("bracketleft")),
        ];
        profile
    }

    /// The normal binding of a control, ignoring layers.
    pub fn binding(&self, control: &str) -> Option<&Action> {
        match control {
            PEN_TIP => Some(&self.pen.tip),
            PEN_LOWER => Some(&self.pen.lower),
            PEN_UPPER => Some(&self.pen.upper),
            id => self.keys.get(id),
        }
    }

    pub fn set_binding(&mut self, control: &str, action: Action) {
        match control {
            PEN_TIP => self.pen.tip = action,
            PEN_LOWER => self.pen.lower = action,
            PEN_UPPER => self.pen.upper = action,
            id => {
                self.keys.insert(id.to_owned(), action);
            }
        }
    }

    pub fn validate(&self, device: &DeviceDescription) -> Result<(), ConfigError> {
        check_schema(self.schema)?;
        check(!self.name.trim().is_empty(), "name", "must not be empty")?;
        check(
            self.area.rect().is_valid_subrect(),
            "area",
            "must lie inside the tablet surface",
        )?;
        if let Mapping::Region { region, .. } = &self.mapping {
            check(
                region.is_valid_subrect(),
                "mapping.region",
                "must lie inside the monitor",
            )?;
        }

        let pen = &self.pen;
        check_range("pen.tip_threshold", pen.tip_threshold, 0.0, 0.95)?;
        for (i, value) in pen.curve.iter().enumerate() {
            check_range(&format!("pen.curve[{i}]"), *value, 0.0, 1.0)?;
        }
        check_range("pen.pressure_min", pen.pressure_min, 0.0, 1.0)?;
        check_range("pen.pressure_max", pen.pressure_max, 0.0, 1.0)?;
        check(
            pen.pressure_min < pen.pressure_max,
            "pen.pressure_min",
            "must be below pressure_max",
        )?;
        check_range("pen.smoothing", pen.smoothing, 0.0, 1.0)?;
        check_range("pen.sensitivity", pen.sensitivity, 0.1, 200.0)?;
        self.check_action("pen.tip", &pen.tip, Some(PEN_TIP))?;
        self.check_action("pen.lower", &pen.lower, Some(PEN_LOWER))?;
        self.check_action("pen.upper", &pen.upper, Some(PEN_UPPER))?;

        for (id, action) in &self.keys {
            let path = format!("keys.{id}");
            let on_tablet = device.control(id).is_some() && !is_pen_control(id);
            check(on_tablet, &path, "the tablet has no such key")?;
            self.check_action(&path, action, Some(id))?;
        }
        for (layer, bindings) in &self.layers {
            check(
                !layer.trim().is_empty(),
                "layers",
                "a layer name must not be empty",
            )?;
            for (id, action) in bindings {
                let path = format!("layers.{layer}.{id}");
                check(
                    device.control(id).is_some(),
                    &path,
                    "the tablet has no such control",
                )?;
                // Whether the tip draws is decided once per profile, not per layer.
                check(
                    id != PEN_TIP,
                    &path,
                    "the pen tip cannot change with the layer",
                )?;
                self.check_action(&path, action, Some(id))?;
            }
        }

        let modes = &self.strip.modes;
        check(
            modes.len() <= MAX_STRIP_MODES,
            "strip.mode",
            format!("at most {MAX_STRIP_MODES} modes are supported"),
        )?;
        for (i, mode) in modes.iter().enumerate() {
            let path = format!("strip.mode[{i}]");
            check(
                !mode.name.trim().is_empty(),
                format!("{path}.name"),
                "must not be empty",
            )?;
            check_range(
                &format!("{path}.steps_per_unit"),
                mode.steps_per_unit,
                0.1,
                20.0,
            )?;
            self.check_strip_action(&format!("{path}.up"), &mode.up)?;
            self.check_strip_action(&format!("{path}.down"), &mode.down)?;
        }
        Ok(())
    }

    /// Strip steps are instantaneous, so actions that last while held would do nothing.
    fn check_strip_action(&self, path: &str, action: &Action) -> Result<(), ConfigError> {
        let momentary = !matches!(
            action,
            Action::PanScroll { .. }
                | Action::Gesture(_)
                | Action::Eraser { hold: true }
                | Action::Precision { hold: true, .. }
                | Action::Relative { hold: true }
                | Action::Layer { hold: true, .. }
        );
        check(momentary, path, "the touch strip cannot hold an action")?;
        self.check_action(path, action, None)
    }

    fn check_action(
        &self,
        path: &str,
        action: &Action,
        control: Option<&str>,
    ) -> Result<(), ConfigError> {
        match action {
            Action::Scroll { amount, .. } => {
                check_range(&format!("{path}.amount"), *amount, 0.01, 50.0)
            }
            Action::PanScroll { speed } => {
                check_range(&format!("{path}.speed"), *speed, 0.01, 50.0)
            }
            Action::Precision { factor, .. } => {
                check_range(&format!("{path}.factor"), *factor, 1.0, 20.0)
            }
            Action::Run { argv } => check(
                argv.first()
                    .is_some_and(|program| !program.trim().is_empty()),
                format!("{path}.argv"),
                "must name a program",
            ),
            Action::Macro { steps } => check_macro(&format!("{path}.steps"), steps),
            Action::SwitchProfile { to } => check(
                !to.trim().is_empty(),
                format!("{path}.to"),
                "must name a profile",
            ),
            Action::Layer { name, .. } => check(
                self.layers.contains_key(name),
                format!("{path}.name"),
                format!("there is no layer called `{name}`"),
            ),
            Action::PenTip => check(
                control == Some(PEN_TIP),
                path,
                "only the pen tip can use `pen_tip`",
            ),
            Action::Gesture(gesture) => {
                check(
                    control != Some(PEN_TIP),
                    path,
                    "the pen tip cannot use gestures",
                )?;
                check_range(
                    &format!("{path}.hold_ms"),
                    gesture.hold_ms.into(),
                    50.0,
                    5000.0,
                )?;
                let double_tap_ms = gesture.double_tap_ms.into();
                check_range(
                    &format!("{path}.double_tap_ms"),
                    double_tap_ms,
                    50.0,
                    2000.0,
                )?;
                for (name, inner) in [
                    ("tap", &gesture.tap),
                    ("hold", &gesture.hold),
                    ("double_tap", &gesture.double_tap),
                ] {
                    let path = format!("{path}.{name}");
                    let nested = matches!(inner, Action::Gesture(_));
                    check(!nested, &path, "a gesture cannot contain another gesture")?;
                    self.check_action(&path, inner, control)?;
                }
                Ok(())
            }
            Action::Disabled
            | Action::Key { .. }
            | Action::Mouse { .. }
            | Action::Media { .. }
            | Action::PenButton { .. }
            | Action::Eraser { .. }
            | Action::Relative { .. }
            | Action::NextMonitor
            | Action::CycleStripMode
            | Action::OpenSettings => Ok(()),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), ConfigError> {
        check_schema(self.schema)?;
        check(
            is_valid_profile_id(&self.active_profile),
            "active_profile",
            INVALID_ID,
        )?;
        for (i, rule) in self.app_rules.iter().enumerate() {
            let path = format!("app_rule[{i}]");
            check(
                !rule.app_id.trim().is_empty(),
                format!("{path}.app_id"),
                "must not be empty",
            )?;
            check(
                is_valid_profile_id(&rule.profile),
                format!("{path}.profile"),
                INVALID_ID,
            )?;
        }
        Ok(())
    }

    /// The profile of the first rule that matches the focused application.
    pub fn profile_for_app(&self, app_id: &str) -> Option<&str> {
        let matches = |rule: &&AppRule| rule.app_id.eq_ignore_ascii_case(app_id);
        self.app_rules
            .iter()
            .find(matches)
            .map(|rule| rule.profile.as_str())
    }
}

const INVALID_ID: &str = "profile IDs use only a-z, 0-9, `-` and `_`, are at most 64 long, and cannot be `next` or `previous`";

/// Profile IDs become file names, so nothing that could form another path is allowed. `next` and
/// `previous` are taken by the "switch profile" action.
pub fn is_valid_profile_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
        && !matches!(id, "next" | "previous")
}

fn is_pen_control(id: &str) -> bool {
    matches!(id, PEN_TIP | PEN_LOWER | PEN_UPPER)
}

fn check_macro(path: &str, steps: &[MacroStep]) -> Result<(), ConfigError> {
    check(
        (1..=MAX_MACRO_STEPS).contains(&steps.len()),
        path,
        format!("a macro needs 1 to {MAX_MACRO_STEPS} steps"),
    )?;
    for (i, step) in steps.iter().enumerate() {
        if let MacroStep::WaitMs(ms) = step {
            let within_limit = *ms <= MAX_DELAY_MS;
            check(
                within_limit,
                format!("{path}[{i}]"),
                "a delay can last 60 seconds at most",
            )?;
        }
    }
    Ok(())
}

fn check_schema(found: u32) -> Result<(), ConfigError> {
    check(
        found == SCHEMA,
        "schema",
        format!("this version of Inkdeck reads schema {SCHEMA}, but the file uses {found}"),
    )
}

fn check_range(path: &str, value: f64, min: f64, max: f64) -> Result<(), ConfigError> {
    // `contains` is false for NaN, so NaN is rejected as well.
    check(
        (min..=max).contains(&value),
        path,
        format!("{value} is not between {min} and {max}"),
    )
}

fn check(ok: bool, path: impl Into<String>, message: impl Into<String>) -> Result<(), ConfigError> {
    if ok {
        Ok(())
    } else {
        Err(ConfigError::new(path, message))
    }
}

fn schema() -> u32 {
    SCHEMA
}

fn one() -> f64 {
    1.0
}

/// A parsed config file, plus the keys in it that this version does not understand.
///
/// Unknown keys are kept in tables at any depth, but not inside arrays, whose entries have no
/// identity that would survive an edit.
#[derive(Debug, Clone, PartialEq)]
pub struct Document<T> {
    pub value: T,
    unknown: Table,
}

impl<T: Serialize + DeserializeOwned> Document<T> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            unknown: Table::new(),
        }
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let raw: Table = text
            .parse()
            .map_err(|e: toml::de::Error| ConfigError::new("file", e.to_string()))?;
        let value: T = serde_path_to_error::deserialize(Value::Table(raw.clone()))
            .map_err(|e| ConfigError::new(e.path().to_string(), e.inner().to_string()))?;
        // A key is unknown if it disappears when the parsed value is written out again.
        let unknown = difference(raw, &to_table(&value)?);
        Ok(Self { value, unknown })
    }

    pub fn to_toml(&self) -> Result<String, ConfigError> {
        let mut table = to_table(&self.value)?;
        merge_missing(&mut table, &self.unknown);
        toml::to_string_pretty(&table).map_err(|e| ConfigError::new("file", e.to_string()))
    }
}

fn to_table<T: Serialize>(value: &T) -> Result<Table, ConfigError> {
    Table::try_from(value).map_err(|e| ConfigError::new("file", e.to_string()))
}

fn difference(raw: Table, known: &Table) -> Table {
    raw.into_iter()
        .filter_map(|(key, value)| match (value, known.get(&key)) {
            (value, None) => Some((key, value)),
            (Value::Table(raw), Some(Value::Table(known))) => {
                let rest = difference(raw, known);
                (!rest.is_empty()).then_some((key, Value::Table(rest)))
            }
            _ => None,
        })
        .collect()
}

fn merge_missing(into: &mut Table, from: &Table) {
    for (key, value) in from {
        match (into.get_mut(key), value) {
            (None, value) => {
                into.insert(key.clone(), value.clone());
            }
            (Some(Value::Table(into)), Value::Table(from)) => merge_missing(into, from),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Gesture;

    /// The example from the plan, plus a gesture and a layer.
    const KRITA: &str = r#"
        schema = 1
        name = "Krita"

        [area]
        x = 0.0
        y = 0.0
        w = 1.0
        h = 0.9
        rotation = 180
        lock_aspect = true
        outside = "ignore"

        [mapping]
        target = "monitor"
        monitor = "HDMI-A-1"

        [pen]
        mode = "absolute"
        tip_threshold = 0.02
        curve = [0.25, 0.0, 0.75, 1.0]
        lower = { action = "mouse", button = "right" }
        upper = { action = "pan_scroll" }

        [keys]
        key1 = { action = "key", combo = "ctrl+z" }
        key3 = { action = "precision", factor = 4, hold = true }
        key4 = { action = "layer", name = "brushes" }
        key10 = { action = "cycle_strip_mode" }
        media1 = { action = "media", key = "previous" }

        [keys.key5]
        action = "gesture"
        tap = { action = "key", combo = "b" }
        hold = { action = "eraser" }
        double_tap = { action = "macro", steps = [{ tap = "ctrl+c" }, { wait_ms = 50 }] }

        [layers.brushes]
        key1 = { action = "key", combo = "1" }

        [[strip.mode]]
        name = "Brush size"
        up = { action = "key", combo = "bracketright" }
        down = { action = "key", combo = "bracketleft" }
        steps_per_unit = 1
    "#;

    fn validate(profile: &Profile) -> Result<(), ConfigError> {
        profile.validate(&DeviceDescription::hs611())
    }

    fn krita() -> Profile {
        Document::parse(KRITA).unwrap().value
    }

    #[test]
    fn example_profile_is_valid_and_round_trips() {
        let document: Document<Profile> = Document::parse(KRITA).unwrap();
        validate(&document.value).unwrap();
        assert_eq!(document.value.area.rotation, Rotation::R180);
        assert_eq!(
            Document::parse(&document.to_toml().unwrap()).unwrap(),
            document
        );
    }

    #[test]
    fn built_in_profile_and_default_settings_are_valid() {
        validate(&Profile::starter()).unwrap();
        Settings::default().validate().unwrap();
        for value in [
            Document::new(Profile::starter()),
            Document::new(Profile::new("Empty")),
        ] {
            assert_eq!(
                Document::<Profile>::parse(&value.to_toml().unwrap())
                    .unwrap()
                    .value,
                value.value
            );
        }
    }

    #[test]
    fn profiles_survive_json() {
        let json = serde_json::to_string(&krita()).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&json).unwrap(), krita());
    }

    #[test]
    fn unknown_keys_survive_but_removed_bindings_do_not_return() {
        let text = KRITA
            .replace("schema = 1", "schema = 1\nfuture = true")
            .replace("[pen]", "[pen]\nglow = 5");
        let mut document: Document<Profile> = Document::parse(&text).unwrap();
        document.value.keys.remove("key1");
        let saved = document.to_toml().unwrap();
        let table: Table = saved.parse().unwrap();
        assert_eq!(table["future"], Value::Boolean(true));
        assert_eq!(table["pen"]["glow"], Value::Integer(5));
        assert!(table["keys"].get("key1").is_none(), "{saved}");
    }

    #[test]
    fn parse_errors_name_the_path() {
        let path = |from: &str, to: &str| {
            Document::<Profile>::parse(&KRITA.replace(from, to))
                .unwrap_err()
                .path
        };
        assert_eq!(path("rotation = 180", "rotation = 45"), "area.rotation");
        assert!(path("\"ctrl+z\"", "\"ctrl+nope\"").starts_with("keys.key1"));
    }

    #[test]
    fn validation_errors_name_the_path() {
        type Edit = fn(&mut Profile);
        let cases: [(&str, Edit); 12] = [
            ("schema", |p| p.schema = 99),
            ("area", |p| p.area.w = 1.5),
            ("pen.curve[1]", |p| p.pen.curve[1] = f64::NAN),
            ("pen.pressure_min", |p| p.pen.pressure_min = 1.0),
            ("keys.key99", |p| p.set_binding("key99", Action::Disabled)),
            ("keys.key1", |p| p.set_binding("key1", Action::PenTip)),
            ("keys.key1.argv", |p| {
                p.set_binding("key1", Action::Run { argv: vec![] })
            }),
            ("keys.key4.name", |p| p.layers.clear()),
            ("keys.key1.hold", |p| {
                let hold = Action::Gesture(Box::default());
                p.set_binding(
                    "key1",
                    Action::Gesture(Box::new(Gesture {
                        hold,
                        ..Gesture::default()
                    })),
                );
            }),
            ("pen.tip", |p| p.pen.tip = Action::Gesture(Box::default())),
            ("strip.mode[0].up", |p| {
                p.strip.modes[0].up = Action::PanScroll { speed: 1.0 }
            }),
            ("layers.brushes.pen_tip", |p| {
                p.layers
                    .get_mut("brushes")
                    .unwrap()
                    .insert(PEN_TIP.into(), Action::Disabled);
            }),
        ];
        for (path, edit) in cases {
            let mut profile = krita();
            edit(&mut profile);
            assert_eq!(validate(&profile).unwrap_err().path, path);
        }
    }

    #[test]
    fn profile_ids_cannot_escape_the_directory() {
        assert!(is_valid_profile_id("krita-2_x"));
        for id in [
            "",
            "../x",
            "a/b",
            "A",
            "a.b",
            "next",
            "previous",
            &"a".repeat(65),
        ] {
            assert!(!is_valid_profile_id(id), "{id}");
        }
    }

    #[test]
    fn first_matching_app_rule_wins() {
        let rule = |app: &str, profile: &str| AppRule {
            app_id: app.into(),
            profile: profile.into(),
        };
        let settings = Settings {
            app_rules: vec![rule("org.kde.krita", "a"), rule("org.kde.krita", "b")],
            ..Settings::default()
        };
        assert_eq!(settings.profile_for_app("ORG.KDE.Krita"), Some("a"));
        assert_eq!(settings.profile_for_app("firefox"), None);
    }
}

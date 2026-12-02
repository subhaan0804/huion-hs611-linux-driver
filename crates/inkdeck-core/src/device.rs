//! The device description: a data file holding everything specific to one tablet model.

use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

/// Highest bit the key bitmap can hold (three bytes).
const MAX_KEY_BIT: u8 = 23;

pub const PEN_TIP: &str = "pen_tip";
pub const PEN_LOWER: &str = "pen_lower";
pub const PEN_UPPER: &str = "pen_upper";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceDescription {
    pub name: String,
    /// True until the values have been checked against captures from real hardware.
    pub provisional: bool,
    pub body_mm: [f64; 2],
    pub active_mm: [f64; 2],
    /// The pen area within the drawing of the tablet.
    pub active_rect: Rect,
    pub usb: UsbSpec,
    pub limits: Limits,
    pub protocol: ProtocolSpec,
    pub strip: StripSpec,
    #[serde(rename = "control")]
    pub controls: Vec<ControlSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbSpec {
    pub vendor_id: u16,
    pub product_id: u16,
    pub firmware_prefix: String,
    /// Interface that carries vendor-mode reports.
    pub vendor_interface: u8,
    /// Keyboard and consumer-control interface, read only for `evdev` control sources.
    pub aux_interface: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub max_x: u32,
    pub max_y: u32,
    pub max_pressure: u16,
    /// Degrees.
    pub max_tilt: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolSpec {
    pub report_id: u8,
    pub report_length: usize,
    pub keys_kind: u8,
    pub strip_kind: u8,
    pub ignored_kinds: Vec<u8>,
    pub pen_in_range_mask: u8,
    pub pen_tip_mask: u8,
    pub pen_lower_mask: u8,
    pub pen_upper_mask: u8,
    pub tilt_y_flipped: bool,
    /// The pen counts as gone after this long without a report.
    pub proximity_timeout_ms: u64,
}

impl ProtocolSpec {
    /// Every bit a pen report may have set.
    pub fn pen_flags(&self) -> u8 {
        self.pen_in_range_mask | self.pen_tip_mask | self.pen_lower_mask | self.pen_upper_mask
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StripSpec {
    pub min: u8,
    pub max: u8,
    pub reversed: bool,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlSpec {
    /// Stable name used in profiles.
    pub id: String,
    pub label: String,
    pub kind: ControlKind,
    /// What the control does in the tablet's own normal mode, if it does anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory: Option<String>,
    pub source: ControlSource,
    /// Position in the drawing. Pen controls have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    Key,
    Media,
    Pen,
}

/// Where the state of a control is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ControlSource {
    /// A bit of the press-key report.
    Bit { bit: u8 },
    /// A key event on the auxiliary interface, which the daemon then grabs exclusively.
    Evdev { code: u16 },
    /// Part of the pen report.
    Pen,
    /// Not discovered yet. It can be bound, but never fires.
    Unmapped,
}

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("cannot read the device description: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid device description: {0}")]
    Invalid(String),
}

/// Index of a control in [`DeviceDescription::controls`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ControlIndex(pub usize);

impl DeviceDescription {
    /// Parses and validates a description, then appends the pen controls every model has.
    pub fn parse(text: &str) -> Result<Self, DeviceError> {
        let mut description: Self = toml::from_str(text)?;
        for (id, label) in [
            (PEN_TIP, "Pen tip"),
            (PEN_LOWER, "Lower pen button"),
            (PEN_UPPER, "Upper pen button"),
        ] {
            description.controls.push(ControlSpec {
                id: id.to_owned(),
                label: label.to_owned(),
                kind: ControlKind::Pen,
                factory: None,
                source: ControlSource::Pen,
                rect: None,
            });
        }
        description.validate().map_err(DeviceError::Invalid)?;
        Ok(description)
    }

    /// The built-in HS611 description.
    pub fn hs611() -> Arc<Self> {
        static HS611: OnceLock<Arc<DeviceDescription>> = OnceLock::new();
        Arc::clone(HS611.get_or_init(|| {
            let parsed = Self::parse(include_str!("../../../devices/hs611.toml"));
            Arc::new(parsed.expect("the embedded description is checked by a unit test"))
        }))
    }

    pub fn control(&self, id: &str) -> Option<ControlIndex> {
        self.controls
            .iter()
            .position(|c| c.id == id)
            .map(ControlIndex)
    }

    /// True when some control can only be read from the auxiliary interface.
    pub fn needs_aux_interface(&self) -> bool {
        self.controls
            .iter()
            .any(|c| matches!(c.source, ControlSource::Evdev { .. }))
    }

    fn validate(&self) -> Result<(), String> {
        let l = self.limits;
        if l.max_x == 0 || l.max_y == 0 || l.max_pressure == 0 {
            return Err("limits must be greater than zero".into());
        }
        if self
            .active_mm
            .iter()
            .chain(&self.body_mm)
            .any(|v| !v.is_finite() || *v <= 0.0)
        {
            return Err("physical sizes must be greater than zero".into());
        }
        if self.protocol.report_length != 12 {
            return Err("only 12-byte reports are supported".into());
        }
        if self.strip.min == 0 || self.strip.min >= self.strip.max {
            return Err("strip.min must be at least 1 and below strip.max".into());
        }
        for (i, control) in self.controls.iter().enumerate() {
            let duplicate = |other: &ControlSpec| {
                other.id == control.id
                    || (other.source == control.source
                        && !matches!(control.source, ControlSource::Unmapped | ControlSource::Pen))
            };
            if let Some(other) = self.controls[..i].iter().find(|c| duplicate(c)) {
                return Err(format!(
                    "`{}` and `{}` share an id or source",
                    other.id, control.id
                ));
            }
            if matches!(control.source, ControlSource::Bit { bit } if bit > MAX_KEY_BIT) {
                return Err(format!(
                    "`{}`: bit must be at most {MAX_KEY_BIT}",
                    control.id
                ));
            }
            if control.rect.is_some_and(|r| !r.is_valid_subrect()) {
                return Err(format!("`{}`: rect lies outside the drawing", control.id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HS611: &str = include_str!("../../../devices/hs611.toml");

    #[test]
    fn embedded_description_is_valid_and_complete() {
        let d = DeviceDescription::hs611();
        for id in (1..=10)
            .map(|n| format!("key{n}"))
            .chain((1..=8).map(|n| format!("media{n}")))
        {
            assert!(d.control(&id).is_some(), "{id} is missing");
        }
        for id in [PEN_TIP, PEN_LOWER, PEN_UPPER] {
            assert!(d.control(id).is_some(), "{id} is missing");
        }
        assert!(d.active_rect.is_valid_subrect() && d.strip.rect.is_valid_subrect());
    }

    #[test]
    fn two_controls_cannot_share_a_bit() {
        let text = HS611.replace("bit = 1 }", "bit = 0 }");
        let error = DeviceDescription::parse(&text).unwrap_err().to_string();
        assert!(error.contains("`key1` and `key2`"), "{error}");
    }

    #[test]
    fn misspelled_fields_are_rejected() {
        assert!(DeviceDescription::parse(&HS611.replace("keys_kind", "key_kind")).is_err());
    }
}

//! A profile prepared for the device thread, with every lookup done in advance.

use crate::actions::Action;
use crate::config::{ConfigError, OutsideArea, PenMode, Profile, StripMode};
use crate::device::{ControlIndex, DeviceDescription, Limits, PEN_TIP};
use crate::geometry::{Point, Rect, Rotation};
use crate::pipeline::curve::PressureMap;
use crate::protocol::PenSample;

#[derive(Debug, Clone)]
pub struct CompiledProfile {
    pub area: Rect,
    pub rotation: Rotation,
    pub outside: OutsideArea,
    /// Part of the desktop that the area covers, as fractions of the desktop.
    pub target: Rect,
    pub pressure: PressureMap,
    pub smoothing: f64,
    pub tilt: bool,
    pub relative: bool,
    pub sensitivity: f64,
    /// Size of the tablet surface after rotation.
    pub surface_mm: (f64, f64),
    pub limits: Limits,
    /// False when the tip is bound to something other than drawing.
    pub tip_draws: bool,
    pub strip_modes: Vec<StripMode>,
    /// Indexed by [`ControlIndex`].
    bindings: Vec<Action>,
    layers: Vec<Layer>,
}

#[derive(Debug, Clone)]
struct Layer {
    name: String,
    /// Indexed by [`ControlIndex`]. `None` falls back to the normal binding.
    bindings: Vec<Option<Action>>,
}

impl CompiledProfile {
    /// `target` is the part of the desktop that the profile's mapping resolves to. `limits` are
    /// the connected tablet's own, or those in the description when there is no tablet.
    pub fn compile(
        profile: &Profile,
        device: &DeviceDescription,
        limits: Limits,
        target: Rect,
    ) -> Result<Self, ConfigError> {
        profile.validate(device)?;
        let ids = || device.controls.iter().map(|control| control.id.as_str());
        let layers = profile.layers.iter().map(|(name, bindings)| Layer {
            name: name.clone(),
            bindings: ids().map(|id| bindings.get(id).cloned()).collect(),
        });
        let rotation = profile.area.rotation;
        Ok(Self {
            area: profile.area.rect(),
            rotation,
            outside: profile.area.outside,
            target,
            pressure: PressureMap::new(&profile.pen),
            smoothing: profile.pen.smoothing,
            tilt: profile.pen.tilt,
            relative: profile.pen.mode == PenMode::Relative,
            sensitivity: profile.pen.sensitivity,
            surface_mm: rotation.size(device.active_mm[0], device.active_mm[1]),
            limits,
            tip_draws: profile.binding(PEN_TIP) == Some(&Action::PenTip),
            strip_modes: profile.strip.modes.clone(),
            bindings: ids()
                .map(|id| profile.binding(id).cloned().unwrap_or_default())
                .collect(),
            layers: layers.collect(),
        })
    }

    /// What a control does while `layer` is active.
    pub fn binding(&self, control: ControlIndex, layer: Option<&str>) -> Option<&Action> {
        layer
            .and_then(|name| self.layers.iter().find(|layer| layer.name == name))
            .and_then(|layer| layer.bindings.get(control.0)?.as_ref())
            .or_else(|| self.bindings.get(control.0))
    }

    pub(crate) fn normalise(&self, sample: &PenSample) -> Point {
        let fraction = |value: u32, max: u32| (f64::from(value) / f64::from(max)).min(1.0);
        Point::new(
            fraction(sample.x, self.limits.max_x),
            fraction(sample.y, self.limits.max_y),
        )
    }

    pub(crate) fn raw_pressure(&self, sample: &PenSample) -> f64 {
        (f64::from(sample.pressure) / f64::from(self.limits.max_pressure)).min(1.0)
    }

    /// Whether the pen is outside the area and the profile says to ignore it there. Only
    /// meaningful while the pen maps to the screen, since relative movement has no area.
    pub(crate) fn ignores(&self, sample: &PenSample) -> bool {
        let local = self
            .area
            .to_local(self.rotation.point(self.normalise(sample)));
        let inside = (0.0..=1.0).contains(&local.x) && (0.0..=1.0).contains(&local.y);
        !inside && self.outside == OutsideArea::Ignore
    }

    /// Whether the tip is pressed hard enough to count as touching.
    pub(crate) fn touches(&self, sample: &PenSample) -> bool {
        sample.in_range && sample.tip && self.pressure.touches(self.raw_pressure(sample))
    }
}

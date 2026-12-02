//! Turns pen samples into virtual pen frames, pointer motion or scrolling.

pub mod curve;
pub mod smoothing;

use std::time::Duration;

use crate::actions::engine::Modes;
use crate::config::OutsideArea;
use crate::geometry::Point;
use crate::output::{Output, PenFrame};
use crate::profile::CompiledProfile;
use crate::protocol::PenSample;
use smoothing::Smoother;

/// One wheel notch in high-resolution scroll units.
pub const NOTCH: f64 = 120.0;

/// What carries over from one pen report to the next.
#[derive(Debug, Default)]
pub struct Pipeline {
    smoother: Smoother,
    /// The last frame sent, while the virtual pen is in range.
    last: Option<PenFrame>,
    precision_anchor: Option<Point>,
    /// Previous position in millimetres, for relative movement and panning.
    previous_mm: Option<Point>,
    /// Movement too small to send as a whole unit yet.
    remainder: Point,
    /// What `previous_mm` and `remainder` were measured for.
    motion_kind: Option<MotionKind>,
}

/// Scrolling and pointer motion count in different units, so neither may inherit the other's
/// leftovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MotionKind {
    Pan,
    Pointer,
}

impl Pipeline {
    /// Processes a sample. `contact` says whether the tip is drawing or clicking.
    pub fn process(
        &mut self,
        profile: &CompiledProfile,
        modes: &Modes,
        sample: &PenSample,
        contact: bool,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        if !sample.in_range {
            return self.leave(out);
        }
        let surface = profile.rotation.point(profile.normalise(sample));
        if let Some(speed) = modes.pan_speed() {
            self.lift(out);
            let (right, down) =
                self.motion(MotionKind::Pan, profile, surface, NOTCH * speed / 10.0);
            if (right, down) != (0, 0) {
                // Content follows the pen: moving down scrolls up, and moving right scrolls left.
                out.push(Output::Scroll {
                    vertical: down,
                    horizontal: -right,
                });
            }
        } else if profile.relative != modes.relative() {
            self.hide(out);
            let (dx, dy) = self.motion(MotionKind::Pointer, profile, surface, profile.sensitivity);
            if (dx, dy) != (0, 0) {
                out.push(Output::Motion { dx, dy });
            }
        } else {
            self.forget_motion();
            self.absolute(profile, modes, sample, surface, contact, now, out);
        }
    }

    /// Whether the virtual pen is in range.
    pub fn in_range(&self) -> bool {
        self.last.is_some()
    }

    /// The pen left, or the tablet was disconnected.
    pub fn leave(&mut self, out: &mut Vec<Output>) {
        self.hide(out);
        self.forget_motion();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "private continuation of `process`"
    )]
    fn absolute(
        &mut self,
        profile: &CompiledProfile,
        modes: &Modes,
        sample: &PenSample,
        surface: Point,
        contact: bool,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        let local = profile.area.to_local(surface);
        let inside = (0.0..=1.0).contains(&local.x) && (0.0..=1.0).contains(&local.y);
        if !inside && profile.outside == OutsideArea::Ignore {
            return self.hide(out);
        }
        let mut local = Point::new(local.x.clamp(0.0, 1.0), local.y.clamp(0.0, 1.0));
        if let Some(factor) = modes.precision_factor() {
            let anchor = *self.precision_anchor.get_or_insert(local);
            local.x = anchor.x + (local.x - anchor.x) / factor;
            local.y = anchor.y + (local.y - anchor.y) / factor;
        } else {
            self.precision_anchor = None;
        }
        let target = profile.target.to_parent(local);
        let position = self.smoother.apply(profile.smoothing, target, now);

        let (tilt_x, tilt_y) = if profile.tilt {
            let limit = f32::from(profile.limits.max_tilt);
            let (x, y) = profile
                .rotation
                .vector(f32::from(sample.tilt_x), f32::from(sample.tilt_y));
            (x.clamp(-limit, limit), y.clamp(-limit, limit))
        } else {
            (0.0, 0.0)
        };
        let frame = PenFrame {
            x: position.x,
            y: position.y,
            pressure: if contact {
                profile.pressure.apply(profile.raw_pressure(sample))
            } else {
                0.0
            },
            tilt_x,
            tilt_y,
            in_range: true,
            touching: contact,
            eraser: modes.eraser(),
        };
        if self.last != Some(frame) {
            self.last = Some(frame);
            out.push(Output::Pen(frame));
        }
    }

    /// Distance moved since the last sample, in whole units of `1 / units_per_mm`.
    fn motion(
        &mut self,
        kind: MotionKind,
        profile: &CompiledProfile,
        surface: Point,
        units_per_mm: f64,
    ) -> (i32, i32) {
        if self.motion_kind != Some(kind) {
            self.forget_motion();
            self.motion_kind = Some(kind);
        }
        let (width, height) = profile.surface_mm;
        let mm = Point::new(surface.x * width, surface.y * height);
        let previous = self.previous_mm.replace(mm).unwrap_or(mm);
        let x = (mm.x - previous.x) * units_per_mm + self.remainder.x;
        let y = (mm.y - previous.y) * units_per_mm + self.remainder.y;
        self.remainder = Point::new(x.fract(), y.fract());
        (x.trunc() as i32, y.trunc() as i32)
    }

    fn forget_motion(&mut self) {
        self.previous_mm = None;
        self.remainder = Point::default();
        self.motion_kind = None;
    }

    /// Ends contact but leaves the cursor where it is.
    fn lift(&mut self, out: &mut Vec<Output>) {
        if let Some(frame) = self.last.as_mut().filter(|frame| frame.touching) {
            frame.touching = false;
            frame.pressure = 0.0;
            out.push(Output::Pen(*frame));
        }
        self.smoother.reset();
    }

    /// Takes the virtual pen out of range.
    fn hide(&mut self, out: &mut Vec<Output>) {
        if let Some(frame) = self.last.take() {
            out.push(Output::Pen(PenFrame {
                in_range: false,
                touching: false,
                pressure: 0.0,
                ..frame
            }));
        }
        self.smoother.reset();
        self.precision_anchor = None;
    }
}

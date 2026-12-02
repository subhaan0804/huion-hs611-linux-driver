//! The complete report-to-output path for one tablet.

use std::sync::Arc;
use std::time::Duration;

use crate::actions::engine::Engine;
use crate::device::{
    ControlIndex, ControlSource, DeviceDescription, PEN_LOWER, PEN_TIP, PEN_UPPER,
};
use crate::output::Output;
use crate::pipeline::Pipeline;
use crate::profile::CompiledProfile;
use crate::protocol::{PenSample, Report, parse_report};

/// Output capacity reserved by callers. No single report comes close to it in normal use, so
/// the device thread does not allocate while drawing.
pub const OUTPUT_CAPACITY: usize = 64;

pub struct Driver {
    device: Arc<DeviceDescription>,
    profile: Arc<CompiledProfile>,
    engine: Engine,
    pipeline: Pipeline,
    /// Controls read from the press-key report, with their bits.
    bit_controls: Vec<(ControlIndex, u8)>,
    evdev_controls: Vec<(ControlIndex, u16)>,
    pen: PenControls,
    /// When the pen last reported, while it is in range.
    pen_seen: Option<Duration>,
    /// Whether the tip is holding the left mouse button (relative mode).
    clicking: bool,
}

struct PenControls {
    tip: Option<ControlIndex>,
    lower: Option<ControlIndex>,
    upper: Option<ControlIndex>,
}

impl Driver {
    pub fn new(device: Arc<DeviceDescription>, profile: Arc<CompiledProfile>) -> Self {
        let mut bit_controls = Vec::new();
        let mut evdev_controls = Vec::new();
        for (i, control) in device.controls.iter().enumerate() {
            match control.source {
                ControlSource::Bit { bit } => bit_controls.push((ControlIndex(i), bit)),
                ControlSource::Evdev { code } => evdev_controls.push((ControlIndex(i), code)),
                ControlSource::Pen | ControlSource::Unmapped => {}
            }
        }
        Self {
            engine: Engine::new(device.controls.len()),
            pipeline: Pipeline::default(),
            pen: PenControls {
                tip: device.control(PEN_TIP),
                lower: device.control(PEN_LOWER),
                upper: device.control(PEN_UPPER),
            },
            bit_controls,
            evdev_controls,
            pen_seen: None,
            clicking: false,
            device,
            profile,
        }
    }

    pub fn profile(&self) -> &Arc<CompiledProfile> {
        &self.profile
    }

    pub fn strip_mode(&self) -> usize {
        self.engine.strip_mode()
    }

    /// Changes the profile. Everything the old profile was holding is released first.
    pub fn set_profile(&mut self, profile: Arc<CompiledProfile>, out: &mut Vec<Output>) {
        self.release_all(out);
        self.engine.fit_strip_mode(&profile);
        self.profile = profile;
    }

    /// Decodes and handles one raw report, and returns it for diagnostics.
    pub fn handle_raw(&mut self, data: &[u8], now: Duration, out: &mut Vec<Output>) -> Report {
        let report = parse_report(&self.device.protocol, data);
        self.handle(&report, now, out);
        report
    }

    pub fn handle(&mut self, report: &Report, now: Duration, out: &mut Vec<Output>) {
        self.tick(now, out);
        match report {
            Report::Pen(sample) => self.handle_pen(sample, now, out),
            Report::Keys(bits) => {
                for &(control, bit) in &self.bit_controls {
                    let pressed = bits & (1 << bit) != 0;
                    self.engine
                        .set_control(&self.profile, control, pressed, now, out);
                }
            }
            Report::Strip(position) => {
                let strip = &self.device.strip;
                let position = position.map(|raw| {
                    let raw = raw.clamp(strip.min, strip.max);
                    if strip.reversed {
                        strip.max - (raw - strip.min)
                    } else {
                        raw
                    }
                });
                self.engine.set_strip(&self.profile, position, now, out);
            }
            Report::Unknown => {}
        }
    }

    /// Handles a key event from the auxiliary interface.
    pub fn handle_evdev(
        &mut self,
        code: u16,
        pressed: bool,
        now: Duration,
        out: &mut Vec<Output>,
    ) -> Option<ControlIndex> {
        self.tick(now, out);
        let &(control, _) = self.evdev_controls.iter().find(|(_, c)| *c == code)?;
        self.engine
            .set_control(&self.profile, control, pressed, now, out)
            .then_some(control)
    }

    fn handle_pen(&mut self, sample: &PenSample, now: Duration, out: &mut Vec<Output>) {
        if !sample.in_range {
            return self.pen_left(now, out);
        }
        // Outside an ignored area the pen counts as gone, buttons and tip included.
        let modes = self.engine.modes();
        let absolute = modes.pan_speed().is_none() && modes.relative() == self.profile.relative;
        if absolute && self.profile.ignores(sample) {
            return self.pen_left(now, out);
        }
        self.pen_seen = Some(now);
        let entering = !self.pipeline.in_range();
        let buttons_start = out.len();
        let touching = self.profile.touches(sample);
        let tip_action = touching && !self.profile.tip_draws;
        for (control, pressed) in [
            (self.pen.lower, sample.lower),
            (self.pen.upper, sample.upper),
            (self.pen.tip, tip_action),
        ] {
            if let Some(control) = control {
                self.engine
                    .set_control(&self.profile, control, pressed, now, out);
            }
        }
        let buttons_end = out.len();

        let contact = touching && self.profile.tip_draws;
        let modes = self.engine.modes();
        let relative = modes.relative() != self.profile.relative && modes.pan_speed().is_none();
        self.set_clicking(contact && relative, out);
        let modes = self.engine.modes();
        self.pipeline
            .process(&self.profile, modes, sample, contact, now, out);
        if entering {
            buttons_after_entry(out, buttons_start, buttons_end);
        }
    }

    fn pen_left(&mut self, now: Duration, out: &mut Vec<Output>) {
        self.pen_seen = None;
        // Buttons go up while the virtual pen is still in range, so that applications see it.
        for control in [self.pen.lower, self.pen.upper, self.pen.tip]
            .into_iter()
            .flatten()
        {
            self.engine
                .set_control(&self.profile, control, false, now, out);
        }
        self.set_clicking(false, out);
        self.pipeline.leave(out);
    }

    fn set_clicking(&mut self, clicking: bool, out: &mut Vec<Output>) {
        if self.clicking != clicking {
            self.clicking = clicking;
            self.engine.set_click(clicking, out);
        }
    }

    /// Runs whatever has come due. Call it at [`Driver::next_deadline`].
    pub fn tick(&mut self, now: Duration, out: &mut Vec<Output>) {
        if self.pen_deadline().is_some_and(|deadline| deadline <= now) {
            self.pen_left(now, out);
        }
        self.engine.tick(&self.profile, now, out);
    }

    pub fn next_deadline(&self) -> Option<Duration> {
        self.pen_deadline()
            .into_iter()
            .chain(self.engine.next_deadline())
            .min()
    }

    fn pen_deadline(&self) -> Option<Duration> {
        let timeout = Duration::from_millis(self.device.protocol.proximity_timeout_ms);
        self.pen_seen.map(|seen| seen + timeout)
    }

    /// The tablet is gone, or the daemon is stopping.
    pub fn disconnect(&mut self, out: &mut Vec<Output>) {
        self.release_all(out);
        self.engine.forget_controls();
    }

    fn release_all(&mut self, out: &mut Vec<Output>) {
        self.engine.release_all(out);
        // `release_all` already let go of the button that `clicking` refers to.
        self.clicking = false;
        self.pen_seen = None;
        self.pipeline.leave(out);
    }
}

/// Moves what the pen's controls did (`out[start..end]`) to just after the frame that brings
/// the virtual pen into range. libinput ignores a pen button on a tool that is not in range, so
/// a button held as the pen arrives would otherwise be lost.
fn buttons_after_entry(out: &mut [Output], start: usize, end: usize) {
    let entry = out[end..]
        .iter()
        .position(|output| matches!(output, Output::Pen(frame) if frame.in_range));
    if let Some(entry) = entry {
        out[start..=end + entry].rotate_left(end - start);
    }
}

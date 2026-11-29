//! Tells clients what the device thread sees, and costs almost nothing when nobody listens.

use std::fmt::Write;
use std::sync::Arc;
use std::time::Duration;

use inkdeck_core::device::{
    ControlIndex, ControlSource, DeviceDescription, PEN_LOWER, PEN_TIP, PEN_UPPER,
};
use inkdeck_core::output::Output;
use inkdeck_core::profile::CompiledProfile;
use inkdeck_core::protocol::{PenSample, Report};
use inkdeck_ipc::{Event, PenEvent};

use crate::link::{Interest, Message, Sender, Shared};

/// At most 120 pen events per second.
const PEN_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 120);
const RAW_INTERVAL: Duration = Duration::from_millis(50);
const RATE_INTERVAL: Duration = Duration::from_secs(1);

pub struct Telemetry {
    device: Arc<DeviceDescription>,
    shared: Arc<Shared>,
    sender: Sender,
    keys: u32,
    pen: PenSample,
    processed_pressure: f64,
    last_pen: Option<Duration>,
    last_raw: Option<Duration>,
    rate: (Duration, u32),
}

impl Telemetry {
    pub fn new(device: Arc<DeviceDescription>, shared: Arc<Shared>, sender: Sender) -> Self {
        Self {
            device,
            shared,
            sender,
            keys: 0,
            pen: PenSample::default(),
            processed_pressure: 0.0,
            last_pen: None,
            last_raw: None,
            rate: (Duration::ZERO, 0),
        }
    }

    /// Describes a report and what came of it.
    pub fn report(
        &mut self,
        data: &[u8],
        report: &Report,
        outputs: &[Output],
        profile: &CompiledProfile,
        now: Duration,
    ) {
        let interest = self.shared.interest();
        // The previous state is kept even when nobody listens. Otherwise a new client would
        // see changes that happened long ago.
        match report {
            Report::Keys(bits) => {
                let changed = self.keys ^ bits;
                self.keys = *bits;
                if changed != 0 && interest >= Interest::Controls {
                    self.key_events(*bits, changed);
                }
            }
            Report::Strip(position) if interest >= Interest::Controls => {
                self.event(Event::Strip {
                    position: *position,
                });
            }
            Report::Pen(sample) => {
                let previous = std::mem::replace(&mut self.pen, *sample);
                if interest >= Interest::Controls {
                    self.pen_controls(&previous, sample);
                }
            }
            Report::Strip(_) | Report::Unknown => {}
        }
        if interest == Interest::Live {
            self.live(data, report, outputs, profile, now);
        }
    }

    /// Describes a control read from the auxiliary interface.
    pub fn control(&self, control: ControlIndex, pressed: bool) {
        if self.shared.interest() >= Interest::Controls
            && let Some(spec) = self.device.controls.get(control.0)
        {
            self.event(Event::Control {
                id: spec.id.clone(),
                pressed,
            });
        }
    }

    fn key_events(&self, bits: u32, changed: u32) {
        for control in &self.device.controls {
            if let ControlSource::Bit { bit } = control.source
                && changed & (1 << bit) != 0
            {
                let pressed = bits & (1 << bit) != 0;
                self.event(Event::Control {
                    id: control.id.clone(),
                    pressed,
                });
            }
        }
    }

    fn pen_controls(&self, previous: &PenSample, sample: &PenSample) {
        for (id, before, pressed) in [
            (PEN_TIP, previous.tip, sample.tip),
            (PEN_LOWER, previous.lower, sample.lower),
            (PEN_UPPER, previous.upper, sample.upper),
        ] {
            if before != pressed {
                self.event(Event::Control {
                    id: id.to_owned(),
                    pressed,
                });
            }
        }
    }

    fn live(
        &mut self,
        data: &[u8],
        report: &Report,
        outputs: &[Output],
        profile: &CompiledProfile,
        now: Duration,
    ) {
        self.rate.1 += 1;
        let elapsed = now.saturating_sub(self.rate.0);
        if elapsed >= RATE_INTERVAL {
            let per_second = f64::from(self.rate.1) / elapsed.as_secs_f64();
            self.rate = (now, 0);
            self.event(Event::ReportRate {
                per_second: per_second.round() as u32,
            });
        }

        // Key and strip reports are rare and interesting, so only pen reports are thinned out.
        let is_pen = matches!(report, Report::Pen(_));
        if !is_pen || due(&mut self.last_raw, RAW_INTERVAL, now) {
            let mut hex = String::with_capacity(data.len() * 3);
            for byte in data {
                let _ = write!(hex, "{byte:02x} ");
            }
            hex.truncate(hex.trim_end().len());
            self.event(Event::Raw { data: hex });
        }

        let Report::Pen(sample) = report else { return };
        let frame = outputs.iter().rev().find_map(|output| match output {
            Output::Pen(frame) => Some(frame),
            _ => None,
        });
        if let Some(frame) = frame {
            self.processed_pressure = frame.pressure;
        }
        if due(&mut self.last_pen, PEN_INTERVAL, now) || !sample.in_range {
            let limits = profile.limits;
            self.event(Event::Pen {
                pen: PenEvent {
                    x: f64::from(sample.x) / f64::from(limits.max_x),
                    y: f64::from(sample.y) / f64::from(limits.max_y),
                    raw_pressure: f64::from(sample.pressure) / f64::from(limits.max_pressure),
                    pressure: self.processed_pressure,
                    tilt_x: sample.tilt_x,
                    tilt_y: sample.tilt_y,
                    in_range: sample.in_range,
                    touching: sample.tip,
                },
            });
        }
    }

    fn event(&self, event: Event) {
        self.sender.send(Message::Event(event));
    }
}

fn due(last: &mut Option<Duration>, interval: Duration, now: Duration) -> bool {
    let due = last.is_none_or(|last| now.saturating_sub(last) >= interval);
    if due {
        *last = Some(now);
    }
    due
}

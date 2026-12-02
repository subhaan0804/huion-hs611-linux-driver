//! Watches the pen for strokes that break while writing, and says what happened in one line.
//!
//! Every stroke gets a summary line (`stroke: ...`), so a stroke that is missing on screen can
//! be looked up by time. A line starting `problem:` is added when the tablet's reports look
//! wrong: the tip drops out, the reports pause or stop, a stroke starts or ends too hard to be
//! deliberate, the pen presses without the tip registering, or a barrel button changes mid
//! stroke. Each gives the pressure, tilt and position on the tablet, so that a spot on the
//! surface, a steep pen or a pressed button stands out when several lines are compared.

use std::time::Duration;

use inkdeck_core::device::{DeviceDescription, Limits};
use inkdeck_core::protocol::{PenSample, Report};

/// The tablet reports every 4 to 6 ms while the pen is in range, and now and then 8 to 13.
const GAP: Duration = Duration::from_millis(10);
/// The reports have stopped, though the pen was touching.
const LOST: Duration = Duration::from_millis(40);
/// A tip that comes back sooner than this was not lifted on purpose.
const BREAK: Duration = Duration::from_millis(250);
/// Pressure, as a share of the maximum, above which the tip is pressing: it has to be
/// registered as touching.
const PRESSING: f64 = 0.02;
/// Pressure above which a stroke starts or ends too hard to be deliberate. Writing starts and
/// ends with the pen eased down to under 8%.
const HARD: f64 = 0.10;
/// Tilt, in degrees, from which a line calls it steep.
const STEEP: u8 = 45;

pub struct PenWatch {
    size_mm: [f64; 2],
    limits: Limits,
    /// The last report while the pen was in range.
    last: Option<(Duration, PenSample)>,
    /// When the tip last went up, and how the pen was just before.
    lift: Option<(Duration, PenSample)>,
    stroke: Option<Stroke>,
    /// The reports stopped mid-stroke, and that has been logged.
    lost: bool,
    /// The pen has been pressing without the tip registering, and that has been logged.
    unregistered: bool,
}

struct Stroke {
    began: Duration,
    reports: u32,
    longest_gap: Duration,
    peak_pressure: u16,
    steepest: u8,
    latest: Duration,
    ended_at: Option<PenSample>,
}

impl PenWatch {
    pub fn new(device: &DeviceDescription, limits: Limits) -> Self {
        Self {
            size_mm: device.active_mm,
            limits,
            last: None,
            lift: None,
            stroke: None,
            lost: false,
            unregistered: false,
        }
    }

    /// Adds a line to `notes` for anything wrong with this report, and for each finished stroke.
    pub fn report(&mut self, now: Duration, report: &Report, notes: &mut Vec<String>) {
        let Report::Pen(sample) = report else { return };
        let last = self.last.take();
        if !sample.in_range {
            if let Some((_, before)) = last.filter(|(_, before)| before.tip)
                && !self.lost
            {
                notes.push(format!(
                    "problem: pen left range mid-stroke; before: {}",
                    self.describe(&before)
                ));
            }
            self.end_stroke(last.map(|(_, before)| before), notes);
            self.lift = None;
            self.lost = false;
            self.unregistered = false;
            return;
        }
        if let Some((at, before)) = last {
            let gap = now.saturating_sub(at);
            if before.tip && gap >= GAP && !self.lost {
                notes.push(format!(
                    "problem: no reports for {} ms mid-stroke; before: {}",
                    gap.as_millis(),
                    self.describe(&before)
                ));
            }
            if before.tip || sample.tip {
                for (name, was, is) in [
                    ("lower", before.lower, sample.lower),
                    ("upper", before.upper, sample.upper),
                ] {
                    if was != is {
                        let change = if is { "pressed" } else { "released" };
                        notes.push(format!(
                            "problem: {name} barrel button {change} mid-stroke; now: {}",
                            self.describe(sample)
                        ));
                    }
                }
            }
            if before.tip && !sample.tip {
                self.lift = Some((now, before));
            }
        }

        // Pressing without the tip registering is a stroke that is not being drawn.
        if !sample.tip && self.pressure(sample) >= PRESSING {
            if !self.unregistered {
                self.unregistered = true;
                notes.push(format!(
                    "problem: pressing, but the tip is not registered; now: {}",
                    self.describe(sample)
                ));
            }
        } else {
            self.unregistered = false;
        }

        if sample.tip {
            let returned = self.lift.take();
            if let Some((at, before)) = returned {
                let off = now.saturating_sub(at);
                if off < BREAK && self.pressure(&before) >= PRESSING {
                    notes.push(format!(
                        "problem: stroke broke for {} ms; before: {}",
                        off.as_millis(),
                        self.describe(&before)
                    ));
                }
            } else if self.stroke.is_none() && self.pressure(sample) >= HARD {
                notes.push(format!(
                    "problem: stroke started hard, so its start may be missing; now: {}",
                    self.describe(sample)
                ));
            }
            let steepest = sample
                .tilt_x
                .unsigned_abs()
                .max(sample.tilt_y.unsigned_abs());
            let gap = last.map_or(Duration::ZERO, |(at, _)| now.saturating_sub(at));
            let stroke = self.stroke.get_or_insert(Stroke {
                began: now,
                reports: 0,
                longest_gap: Duration::ZERO,
                peak_pressure: 0,
                steepest: 0,
                latest: now,
                ended_at: None,
            });
            stroke.reports += 1;
            stroke.longest_gap = stroke.longest_gap.max(gap);
            stroke.peak_pressure = stroke.peak_pressure.max(sample.pressure);
            stroke.steepest = stroke.steepest.max(steepest);
            stroke.latest = now;
        } else {
            if let Some((_, before)) = last.filter(|(_, before)| before.tip) {
                self.end_stroke(Some(before), notes);
            }
            if self
                .lift
                .is_some_and(|(at, _)| now.saturating_sub(at) >= BREAK)
            {
                self.lift = None;
            }
        }
        self.last = Some((now, *sample));
        self.lost = false;
    }

    /// Notices reports that stopped mid-stroke. Call it whenever the device thread wakes.
    pub fn tick(&mut self, now: Duration, notes: &mut Vec<String>) {
        if let Some((at, before)) = self.last
            && before.tip
            && !self.lost
            && now.saturating_sub(at) >= LOST
        {
            self.lost = true;
            notes.push(format!(
                "problem: reports stopped mid-stroke for over {} ms; before: {}",
                LOST.as_millis(),
                self.describe(&before)
            ));
        }
    }

    /// Writes the summary of the stroke that has just ended, with `end` as its last report.
    fn end_stroke(&mut self, end: Option<PenSample>, notes: &mut Vec<String>) {
        let Some(mut stroke) = self.stroke.take() else {
            return;
        };
        stroke.ended_at = end;
        let ended = end.map_or(0.0, |sample| self.pressure(&sample));
        let peak = f64::from(stroke.peak_pressure) / f64::from(self.limits.max_pressure);
        notes.push(format!(
            "stroke: {} ms, {} reports, longest gap {} ms, peak pressure {:.0}%, ended at {:.0}%{}, max tilt {}°",
            stroke.latest.saturating_sub(stroke.began).as_millis(),
            stroke.reports,
            stroke.longest_gap.as_millis(),
            peak * 100.0,
            ended * 100.0,
            if ended >= HARD { " (ended abruptly)" } else { "" },
            stroke.steepest,
        ));
    }

    fn pressure(&self, sample: &PenSample) -> f64 {
        f64::from(sample.pressure) / f64::from(self.limits.max_pressure)
    }

    /// Pressure, tilt and position (in mm from the area's top left corner).
    fn describe(&self, sample: &PenSample) -> String {
        let mm = |value: u32, max: u32, size: f64| f64::from(value) / f64::from(max) * size;
        let x = mm(sample.x, self.limits.max_x, self.size_mm[0]);
        let y = mm(sample.y, self.limits.max_y, self.size_mm[1]);
        let steep = sample
            .tilt_x
            .unsigned_abs()
            .max(sample.tilt_y.unsigned_abs())
            >= STEEP;
        format!(
            "pressure {:.0}%, tilt {}°/{}°{}, at {x:.0},{y:.0} mm{}",
            self.pressure(sample) * 100.0,
            sample.tilt_x,
            sample.tilt_y,
            if steep { " (steep)" } else { "" },
            match (sample.lower, sample.upper) {
                (false, false) => "",
                (true, false) => ", lower button held",
                (false, true) => ", upper button held",
                (true, true) => ", both buttons held",
            },
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use std::fs::File;
    use std::path::PathBuf;

    use inkdeck_core::protocol::parse_report;
    use inkdeck_hw::capture;

    use super::*;

    /// Plays a recording through the watcher and returns what it noted.
    fn notes(name: &str) -> Vec<String> {
        let device = DeviceDescription::hs611();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name);
        let records = capture::read(File::open(path).unwrap()).unwrap();
        let mut watch = PenWatch::new(&device, device.limits);
        let mut notes = Vec::new();
        for record in records.iter().filter(|r| r.interface == 0) {
            watch.tick(record.at, &mut notes);
            let report = parse_report(&device.protocol, &record.data);
            watch.report(record.at, &report, &mut notes);
        }
        notes
    }

    fn problems(name: &str) -> Vec<String> {
        let mut notes = notes(name);
        notes.retain(|note| note.starts_with("problem:"));
        notes
    }

    #[test]
    fn every_stroke_gets_a_summary() {
        let strokes = notes("pen-corners.bin")
            .iter()
            .filter(|note| note.starts_with("stroke:"))
            .count();
        assert_eq!(strokes, 14);
    }

    #[test]
    fn ordinary_drawing_has_no_problems() {
        for name in ["pen-hover.bin", "pen-corners.bin"] {
            assert_eq!(problems(name), Vec::<String>::new(), "{name}");
        }
    }

    #[test]
    fn a_pause_in_the_reports_is_a_problem() {
        // Writing at a steep angle: the tablet went quiet for 12 ms once.
        let problems = problems("pen-tilt.bin");
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(problems[0].starts_with("problem: no reports for 12 ms mid-stroke"));
    }

    #[test]
    fn a_barrel_button_mid_stroke_and_the_break_it_causes_are_logged() {
        // While pressing hard, the lower button went down and later up. Each time, the tablet
        // dropped the tip for a few reports.
        let problems = problems("pen-pressure.bin");
        let kinds: Vec<&str> = problems
            .iter()
            .map(|note| note.split(';').next().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "problem: lower barrel button pressed mid-stroke",
                "problem: stroke broke for 27 ms",
                "problem: lower barrel button released mid-stroke",
                "problem: stroke broke for 9 ms",
            ],
            "{problems:#?}"
        );
    }

    #[test]
    fn reports_that_stop_mid_stroke_are_logged_once() {
        let device = DeviceDescription::hs611();
        let mut watch = PenWatch::new(&device, device.limits);
        let touching = Report::Pen(PenSample {
            in_range: true,
            tip: true,
            pressure: 400,
            ..PenSample::default()
        });
        let mut notes = Vec::new();
        watch.report(Duration::ZERO, &touching, &mut notes);
        watch.tick(Duration::from_millis(39), &mut notes);
        assert!(notes.is_empty());
        watch.tick(Duration::from_millis(40), &mut notes);
        watch.tick(Duration::from_millis(200), &mut notes);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("problem: reports stopped mid-stroke"));
    }

    #[test]
    fn pressing_without_a_registered_tip_is_logged_once() {
        let device = DeviceDescription::hs611();
        let mut watch = PenWatch::new(&device, device.limits);
        let pressing = |pressure| {
            Report::Pen(PenSample {
                in_range: true,
                tip: false,
                pressure,
                ..PenSample::default()
            })
        };
        let mut notes = Vec::new();
        for (i, pressure) in [0, 50, 500, 600, 700, 0].into_iter().enumerate() {
            let at = Duration::from_millis(5 * i as u64);
            watch.report(at, &pressing(pressure), &mut notes);
        }
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("the tip is not registered"));
    }

    #[test]
    fn a_stroke_that_starts_or_ends_hard_is_logged() {
        let device = DeviceDescription::hs611();
        let mut watch = PenWatch::new(&device, device.limits);
        let pen = |tip, pressure| {
            Report::Pen(PenSample {
                in_range: true,
                tip,
                pressure,
                ..PenSample::default()
            })
        };
        let mut notes = Vec::new();
        for (i, (tip, pressure)) in [(false, 0), (true, 3000), (true, 3100), (false, 0)]
            .into_iter()
            .enumerate()
        {
            watch.report(
                Duration::from_millis(5 * i as u64),
                &pen(tip, pressure),
                &mut notes,
            );
        }
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes[0].starts_with("problem: stroke started hard"));
        assert!(
            notes[1].contains("ended at 38% (ended abruptly)"),
            "{notes:?}"
        );
    }
}

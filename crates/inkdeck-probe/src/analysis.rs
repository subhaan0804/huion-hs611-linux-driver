//! Works out from captures the values that `devices/hs611.toml` needs.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use inkdeck_core::device::DeviceDescription;
use inkdeck_core::protocol::{Report, parse_report};
use inkdeck_hw::capture::Record;

/// What a capture contains. Displaying it gives a report to read.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    reports_per_interface: BTreeMap<u8, usize>,
    /// Reports per sub-type (byte 1) on the vendor interface.
    kinds: BTreeMap<u8, usize>,
    /// Key bits in the order they were first pressed.
    key_bits: Vec<u32>,
    /// Each run of strip positions, from touch to lift.
    strip_touches: Vec<Vec<u8>>,
    pen: Option<PenSummary>,
    /// Different reports on the other interfaces, in order of appearance.
    other_reports: Vec<(u8, Vec<u8>)>,
}

#[derive(Debug, PartialEq)]
struct PenSummary {
    count: usize,
    x: (u32, u32),
    y: (u32, u32),
    max_pressure: u16,
    tilt_x: (i8, i8),
    tilt_y: (i8, i8),
    saw_out_of_range: bool,
    saw_lower: bool,
    saw_upper: bool,
    /// The most common gap between two pen reports.
    interval: Option<Duration>,
}

/// Enough to show every media key twice without a held key flooding the output.
const MAX_OTHER_REPORTS: usize = 40;

pub fn summarise(device: &DeviceDescription, records: &[Record]) -> Summary {
    let mut summary = Summary::default();
    let mut pen_times = Vec::new();
    let mut pressed = 0;
    let mut touching = false;
    for record in records {
        *summary
            .reports_per_interface
            .entry(record.interface)
            .or_default() += 1;
        if record.interface != device.usb.vendor_interface {
            let entry = (record.interface, record.data.clone());
            if summary.other_reports.len() < MAX_OTHER_REPORTS
                && !summary.other_reports.contains(&entry)
            {
                summary.other_reports.push(entry);
            }
            continue;
        }
        if let Some(kind) = record.data.get(1) {
            *summary.kinds.entry(*kind).or_default() += 1;
        }
        match parse_report(&device.protocol, &record.data) {
            Report::Keys(bits) => {
                let new = bits & !pressed;
                pressed = bits;
                for bit in (0..u32::BITS).filter(|bit| new & (1 << bit) != 0) {
                    if !summary.key_bits.contains(&bit) {
                        summary.key_bits.push(bit);
                    }
                }
            }
            Report::Strip(Some(position)) => {
                if !touching {
                    summary.strip_touches.push(Vec::new());
                }
                touching = true;
                if let Some(touch) = summary.strip_touches.last_mut()
                    && touch.last() != Some(&position)
                {
                    touch.push(position);
                }
            }
            Report::Strip(None) => touching = false,
            Report::Pen(sample) => {
                let pen = summary.pen.get_or_insert(PenSummary {
                    count: 0,
                    x: (u32::MAX, 0),
                    y: (u32::MAX, 0),
                    max_pressure: 0,
                    tilt_x: (i8::MAX, i8::MIN),
                    tilt_y: (i8::MAX, i8::MIN),
                    saw_out_of_range: false,
                    saw_lower: false,
                    saw_upper: false,
                    interval: None,
                });
                pen.count += 1;
                pen.saw_lower |= sample.lower;
                pen.saw_upper |= sample.upper;
                // A report that announces the pen leaving may carry zeros, not a position.
                if sample.in_range {
                    pen.x = widen(pen.x, sample.x);
                    pen.y = widen(pen.y, sample.y);
                    pen.tilt_x = widen(pen.tilt_x, sample.tilt_x);
                    pen.tilt_y = widen(pen.tilt_y, sample.tilt_y);
                    pen.max_pressure = pen.max_pressure.max(sample.pressure);
                    pen_times.push(record.at);
                } else {
                    pen.saw_out_of_range = true;
                }
            }
            Report::Unknown => {}
        }
    }
    if let Some(pen) = &mut summary.pen {
        pen.interval = median_gap(&pen_times);
    }
    summary
}

fn widen<T: Ord + Copy>((min, max): (T, T), value: T) -> (T, T) {
    (min.min(value), max.max(value))
}

/// The median is not thrown off by the pauses between strokes, as an average would be.
fn median_gap(times: &[Duration]) -> Option<Duration> {
    let mut gaps: Vec<_> = times
        .windows(2)
        .map(|pair| pair[1].saturating_sub(pair[0]))
        .collect();
    gaps.sort();
    gaps.get(gaps.len() / 2).copied()
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.reports_per_interface.is_empty() {
            return writeln!(f, "  no reports");
        }
        for (interface, count) in &self.reports_per_interface {
            writeln!(f, "  interface {interface}: {count} reports")?;
        }
        for (kind, count) in &self.kinds {
            writeln!(f, "  vendor sub-type 0x{kind:02x}: {count} reports")?;
        }
        if !self.key_bits.is_empty() {
            writeln!(f, "  key bits in the order pressed: {:?}", self.key_bits)?;
        }
        for touch in &self.strip_touches {
            writeln!(f, "  strip touch: {touch:?}")?;
        }
        if let Some(pen) = &self.pen {
            writeln!(f, "  pen: {} reports", pen.count)?;
            writeln!(f, "    x {:?}, y {:?}", pen.x, pen.y)?;
            writeln!(f, "    highest pressure {}", pen.max_pressure)?;
            writeln!(f, "    tilt x {:?}, tilt y {:?}", pen.tilt_x, pen.tilt_y)?;
            writeln!(
                f,
                "    lower button {}, upper button {}",
                pen.saw_lower, pen.saw_upper
            )?;
            writeln!(f, "    reports leaving range: {}", pen.saw_out_of_range)?;
            if let Some(interval) = pen.interval.filter(|interval| !interval.is_zero()) {
                writeln!(
                    f,
                    "    about {:.0} reports per second",
                    1.0 / interval.as_secs_f64()
                )?;
            }
        }
        for (interface, data) in &self.other_reports {
            writeln!(f, "  interface {interface} sent {data:02x?}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(ms: u64, interface: u8, data: &[u8]) -> Record {
        Record {
            at: Duration::from_millis(ms),
            interface,
            data: data.to_vec(),
        }
    }

    fn vendor(ms: u64, kind: u8, rest: [u8; 10]) -> Record {
        record(ms, 0, &[&[8, kind][..], &rest].concat())
    }

    #[test]
    fn keys_keep_press_order_and_strip_touches_are_separated() {
        let keys = |ms, low, high| vendor(ms, 0xe0, [1, 1, low, high, 0, 0, 0, 0, 0, 0]);
        let strip = |ms, position| vendor(ms, 0xf0, [1, 1, 0, position, 0, 0, 0, 0, 0, 0]);
        let records = [
            keys(0, 0b100, 0),
            keys(1, 0, 0),
            keys(2, 0b001, 0),
            keys(3, 0b101, 0b10),
            strip(4, 1),
            strip(5, 1),
            strip(6, 2),
            strip(7, 0),
            strip(8, 5),
            record(9, 2, &[1, 0xcd, 0]),
            record(10, 2, &[1, 0xcd, 0]),
        ];
        let summary = summarise(&DeviceDescription::hs611(), &records);
        assert_eq!(summary.key_bits, [2, 0, 9]);
        assert_eq!(summary.strip_touches, [vec![1, 2], vec![5]]);
        assert_eq!(summary.other_reports, [(2, vec![1, 0xcd, 0])]);
        assert_eq!(summary.reports_per_interface[&2], 2);
    }

    #[test]
    fn pen_extent_ignores_the_report_that_leaves_range() {
        let records = [
            vendor(0, 0x81, [10, 0, 20, 0, 0, 1, 0, 0, 5, 0]),
            vendor(4, 0x82, [30, 0, 40, 0, 0, 0, 0, 0, 0xfb, 0]),
            vendor(900, 0x00, [0; 10]),
        ];
        let pen = summarise(&DeviceDescription::hs611(), &records)
            .pen
            .unwrap();
        assert_eq!((pen.x, pen.y), ((10, 30), (20, 40)));
        assert_eq!((pen.max_pressure, pen.tilt_x), (256, (-5, 5)));
        assert_eq!(pen.interval, Some(Duration::from_millis(4)));
        assert!(pen.saw_out_of_range && pen.saw_lower && !pen.saw_upper);
    }
}

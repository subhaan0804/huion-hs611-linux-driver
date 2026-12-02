//! Checks the parser and the driver against recordings from a real HS611, made on 2026-12-02.
//!
//! These recordings are what the descriptions in `devices/hs611.toml` are based on, so a failure
//! here means that either the description or the code has drifted from what the tablet sends.

#![allow(clippy::unwrap_used, reason = "helpers in tests may panic")]

use std::collections::BTreeSet;
use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use inkdeck_core::config::Profile;
use inkdeck_core::device::DeviceDescription;
use inkdeck_core::driver::Driver;
use inkdeck_core::geometry::Rect;
use inkdeck_core::keys;
use inkdeck_core::output::Output;
use inkdeck_core::profile::CompiledProfile;
use inkdeck_core::protocol::{Report, parse_report};
use inkdeck_hw::capture::{self, Record};

fn load(name: &str) -> Vec<Record> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(format!("{name}.bin"));
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    capture::read(file).unwrap()
}

/// Only the reports of the vendor interface, in the order they arrived.
fn vendor(name: &str) -> Vec<Record> {
    let interface = DeviceDescription::hs611().usb.vendor_interface;
    load(name)
        .into_iter()
        .filter(|r| r.interface == interface)
        .collect()
}

const VENDOR_MODE: [&str; 8] = [
    "keys",
    "strip",
    "pen-hover",
    "pen-pressure",
    "pen-corners",
    "pen-tilt",
    "pen-buttons",
    "media",
];

#[test]
fn only_the_vendor_interface_and_the_media_keys_speak_in_vendor_mode() {
    for name in VENDOR_MODE {
        let silent: Vec<_> = load(name)
            .into_iter()
            .filter(|r| r.interface == 1 || (r.interface == 2 && name != "media"))
            .collect();
        assert_eq!(silent, [], "{name}");
    }
    assert!(
        vendor("media").is_empty(),
        "the media keys do not use the vendor interface"
    );
    assert!(load("media").iter().all(|r| r.interface == 2));
}

#[test]
fn every_vendor_report_is_understood_and_within_the_limits() {
    let device = DeviceDescription::hs611();
    let (limits, protocol) = (device.limits, &device.protocol);
    for name in VENDOR_MODE {
        for record in vendor(name) {
            match parse_report(protocol, &record.data) {
                Report::Unknown => panic!("{name}: {:02x?}", record.data),
                Report::Pen(pen) => {
                    // Only these flag combinations have ever been seen.
                    let kind = record.data[1];
                    assert!(matches!(kind, 0x00 | 0x80..=0x85), "{name}: {kind:#04x}");
                    if pen.in_range {
                        assert!(
                            pen.x <= limits.max_x && pen.y <= limits.max_y,
                            "{name}: {pen:?}"
                        );
                        assert!(pen.pressure <= limits.max_pressure, "{name}: {pen:?}");
                        let tilt = i16::from(limits.max_tilt);
                        assert!(i16::from(pen.tilt_x).abs() <= tilt, "{name}: {pen:?}");
                        assert!(i16::from(pen.tilt_y).abs() <= tilt, "{name}: {pen:?}");
                    }
                    assert!(!pen.tip || pen.in_range, "{name}: tip without proximity");
                }
                Report::Strip(Some(position)) => {
                    assert!((device.strip.min..=device.strip.max).contains(&position));
                }
                Report::Keys(bits) => assert_eq!(bits >> 10, 0, "{name}: {bits:#x}"),
                Report::Strip(None) => {}
            }
        }
    }
}

#[test]
fn the_pen_reports_buttons_pressure_and_leaving() {
    let device = DeviceDescription::hs611();
    let pens = |name: &str| -> Vec<_> {
        vendor(name)
            .iter()
            .filter_map(|r| match parse_report(&device.protocol, &r.data) {
                Report::Pen(pen) => Some(pen),
                _ => None,
            })
            .collect()
    };
    let buttons = pens("pen-buttons");
    assert!(buttons.iter().any(|p| p.lower) && buttons.iter().any(|p| p.upper));
    assert!(
        buttons.iter().any(|p| !p.in_range),
        "the pen reports leaving"
    );
    let pressure = pens("pen-pressure");
    let hardest = pressure.iter().map(|p| p.pressure).max().unwrap();
    assert!(hardest > 5000, "{hardest}");
    assert!(pressure.iter().filter(|p| p.tip).all(|p| p.in_range));
    // Hovering is not touching, and pressure must be zero then.
    let hover = pens("pen-hover");
    assert!(hover.iter().any(|p| p.in_range && !p.tip));
}

#[test]
fn the_pen_reports_about_250_times_a_second() {
    let records = vendor("pen-pressure");
    let mut gaps: Vec<Duration> = records
        .windows(2)
        .map(|pair| pair[1].at.saturating_sub(pair[0].at))
        .collect();
    gaps.sort();
    let median = gaps[gaps.len() / 2];
    assert!((3..=5).contains(&median.as_millis()), "{median:?}");
}

#[test]
fn the_ten_keys_are_bits_zero_to_nine_from_top_to_bottom() {
    let device = DeviceDescription::hs611();
    let mut first_pressed = Vec::new();
    let mut held = 0;
    for record in vendor("keys") {
        if let Report::Keys(bits) = parse_report(&device.protocol, &record.data) {
            for bit in 0..10 {
                if bits & !held & (1 << bit) != 0 && !first_pressed.contains(&bit) {
                    first_pressed.push(bit);
                }
            }
            held = bits;
        }
    }
    // The recording asks for the keys from top to bottom.
    assert_eq!(first_pressed, (0..10).collect::<Vec<_>>());
    for bit in 0..10 {
        let control = device
            .controls
            .iter()
            .find(|c| c.source == inkdeck_core::device::ControlSource::Bit { bit });
        assert_eq!(control.unwrap().id, format!("key{}", bit + 1));
    }
}

#[test]
fn the_strip_counts_from_one_to_eight_from_left_to_right() {
    let device = DeviceDescription::hs611();
    let mut touches: Vec<Vec<u8>> = Vec::new();
    let mut touching = false;
    for record in vendor("strip") {
        match parse_report(&device.protocol, &record.data) {
            Report::Strip(Some(position)) => {
                if !touching {
                    touches.push(Vec::new());
                }
                touching = true;
                let touch = touches.last_mut().unwrap();
                if touch.last() != Some(&position) {
                    touch.push(position);
                }
            }
            Report::Strip(None) => touching = false,
            _ => {}
        }
    }
    let rising: Vec<u8> = (1..=8).collect();
    let falling: Vec<u8> = (1..=8).rev().collect();
    // The recording asks for a slide from left to right, then back.
    assert!(touches.contains(&rising), "{touches:?}");
    assert!(touches.contains(&falling), "{touches:?}");
    assert!(!device.strip.reversed);
}

/// Replays a recording through the whole driver, as the daemon does.
fn replay(name: &str, profile: &Profile) -> Vec<(Duration, Output)> {
    let device = DeviceDescription::hs611();
    let compiled = CompiledProfile::compile(profile, &device, device.limits, Rect::UNIT).unwrap();
    let mut driver = Driver::new(device, compiled.into());
    let mut outputs = Vec::new();
    let mut out = Vec::new();
    let emit = |at: Duration, out: &mut Vec<Output>, into: &mut Vec<(Duration, Output)>| {
        into.extend(out.drain(..).map(|output| (at, output)));
    };
    for record in vendor(name) {
        // Deadlines that pass between two reports run when they are due, as in the daemon.
        while let Some(deadline) = driver.next_deadline().filter(|d| *d <= record.at) {
            driver.tick(deadline, &mut out);
            emit(deadline, &mut out, &mut outputs);
        }
        driver.handle_raw(&record.data, record.at, &mut out);
        emit(record.at, &mut out, &mut outputs);
    }
    driver.disconnect(&mut out);
    emit(Duration::MAX, &mut out, &mut outputs);
    outputs
}

fn code(name: &str) -> u16 {
    keys::by_name(name).unwrap().code
}

#[test]
fn the_starter_profile_gives_every_key_its_factory_function() {
    let outputs = replay("keys", &Profile::starter());
    let pressed: BTreeSet<u16> = outputs
        .iter()
        .filter_map(|(_, o)| match o {
            Output::Key { code, down: true } => Some(*code),
            _ => None,
        })
        .collect();
    for name in [
        "b",
        "bracketright",
        "bracketleft",
        "kpplus",
        "kpminus",
        "space",
        "f6",
        "n",
        "z",
    ] {
        assert!(
            pressed.contains(&code(name)),
            "{name} was never pressed: {pressed:?}"
        );
    }
    // Keys 4 to 9 use modifiers, and key 10 only taps Ctrl + S if it is not held for long.
    for name in ["ctrl", "shift", "alt"] {
        assert!(pressed.contains(&code(name)), "{name}");
    }
    // Nothing may stay pressed.
    let mut down = BTreeSet::new();
    for (_, output) in &outputs {
        if let Output::Key {
            code,
            down: is_down,
        } = output
        {
            assert!(if *is_down {
                down.insert(*code)
            } else {
                down.remove(code)
            });
        }
    }
    assert_eq!(down, BTreeSet::new());
}

#[test]
fn the_pen_recordings_replay_without_stuck_buttons() {
    for name in [
        "pen-hover",
        "pen-pressure",
        "pen-corners",
        "pen-tilt",
        "pen-buttons",
    ] {
        let outputs = replay(name, &Profile::starter());
        let frames: Vec<_> = outputs
            .iter()
            .filter_map(|(_, o)| {
                if let Output::Pen(f) = o {
                    Some(*f)
                } else {
                    None
                }
            })
            .collect();
        assert!(frames.len() > 50, "{name}");
        assert!(
            frames
                .iter()
                .all(|f| (0.0..=1.0).contains(&f.x) && (0.0..=1.0).contains(&f.y))
        );
        assert!(
            !frames.last().unwrap().in_range,
            "{name}: the pen stays in range"
        );
        assert!(frames.iter().any(|f| f.touching) || name == "pen-hover" || name == "pen-tilt");
    }
}

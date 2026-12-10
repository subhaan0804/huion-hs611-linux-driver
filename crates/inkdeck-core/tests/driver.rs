//! Behaviour of the whole path from raw report to output, using made-up reports.
//!
//! These tests cover what the driver does with a report, not whether a real HS611 sends it.
//! That is the job of the recorded fixtures.

#![allow(clippy::unwrap_used, reason = "helpers in integration tests may panic")]

use std::sync::Arc;
use std::time::Duration;

use inkdeck_core::actions::{Action, Gesture, MacroStep, MouseButton, PenButton};
use inkdeck_core::config::{OutsideArea, PenMode, Profile, StripMode};
use inkdeck_core::device::{ControlSource, DeviceDescription};
use inkdeck_core::driver::Driver;
use inkdeck_core::geometry::{Rect, Rotation};
use inkdeck_core::output::{Notice, Output, PenFrame, Request};
use inkdeck_core::profile::CompiledProfile;
use proptest::prelude::*;

const TIP: u8 = 0x01;
const LOWER: u8 = 0x02;

struct Rig {
    driver: Driver,
    now: Duration,
}

fn compile(profile: &Profile, target: Rect) -> Arc<CompiledProfile> {
    let device = DeviceDescription::hs611();
    Arc::new(CompiledProfile::compile(profile, &device, device.limits, target).unwrap())
}

impl Rig {
    fn new(edit: impl FnOnce(&mut Profile)) -> Self {
        Self::with_target(Rect::UNIT, edit)
    }

    fn with_target(target: Rect, edit: impl FnOnce(&mut Profile)) -> Self {
        let mut profile = Profile::new("Test");
        edit(&mut profile);
        let driver = Driver::new(DeviceDescription::hs611(), compile(&profile, target));
        Self {
            driver,
            now: Duration::from_secs(1),
        }
    }

    fn raw(&mut self, report: [u8; 12]) -> Vec<Output> {
        let mut out = Vec::new();
        self.driver.handle_raw(&report, self.now, &mut out);
        out
    }

    fn keys(&mut self, bits: u16) -> Vec<Output> {
        let [low, high] = bits.to_le_bytes();
        self.raw([8, 0xe0, 1, 1, low, high, 0, 0, 0, 0, 0, 0])
    }

    fn strip(&mut self, position: u8) -> Vec<Output> {
        self.raw([8, 0xf0, 1, 1, 0, position, 0, 0, 0, 0, 0, 0])
    }

    /// Sends a pen report at a position given as fractions of the surface.
    fn pen(&mut self, flags: u8, x: f64, y: f64, pressure: u16) -> Vec<Output> {
        let [x0, x1, x2, _] = ((x * 51680.0).round() as u32).to_le_bytes();
        let [y0, y1, y2, _] = ((y * 32300.0).round() as u32).to_le_bytes();
        let [p0, p1] = pressure.to_le_bytes();
        self.raw([8, 0x80 | flags, x0, x1, y0, y1, p0, p1, x2, y2, 10, 0xec])
    }

    /// Moves time forward, stopping at every deadline just as the device thread does.
    fn wait(&mut self, ms: u64) -> Vec<Output> {
        let end = self.now + Duration::from_millis(ms);
        let mut out = Vec::new();
        while let Some(deadline) = self.driver.next_deadline().filter(|d| *d <= end) {
            self.now = self.now.max(deadline);
            self.driver.tick(self.now, &mut out);
        }
        self.now = end;
        out
    }
}

fn combo(text: &str) -> Action {
    Action::key(text).unwrap()
}

fn key(name: &str, down: bool) -> Output {
    Output::Key {
        code: inkdeck_core::keys::by_name(name).unwrap().code,
        down,
    }
}

fn tapped(name: &str) -> Vec<Output> {
    vec![key(name, true), key(name, false)]
}

fn frame(out: &[Output]) -> PenFrame {
    let mut frames = out.iter().filter_map(|o| match o {
        Output::Pen(frame) => Some(*frame),
        _ => None,
    });
    frames.next_back().expect("a pen frame")
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

// --- Keys -------------------------------------------------------------------------------------

#[test]
fn a_combination_is_held_and_released_in_reverse() {
    let mut rig = Rig::new(|p| p.set_binding("key1", combo("ctrl+z")));
    assert_eq!(rig.keys(1), [key("ctrl", true), key("z", true)]);
    assert_eq!(rig.keys(1), []);
    assert_eq!(rig.keys(0), [key("z", false), key("ctrl", false)]);
}

#[test]
fn every_press_key_can_be_bound() {
    for n in 1..=10 {
        let mut rig = Rig::new(|p| p.set_binding(&format!("key{n}"), combo("a")));
        assert_eq!(rig.keys(1 << (n - 1)), [key("a", true)], "key{n}");
        assert_eq!(rig.keys(0), [key("a", false)], "key{n}");
    }
}

#[test]
fn a_shared_modifier_stays_down_until_both_keys_are_up() {
    let mut rig = Rig::new(|p| {
        p.set_binding("key1", combo("ctrl"));
        p.set_binding("key2", combo("ctrl+z"));
    });
    assert_eq!(rig.keys(0b01), [key("ctrl", true)]);
    assert_eq!(rig.keys(0b11), [key("z", true)]);
    assert_eq!(rig.keys(0b10), []);
    assert_eq!(rig.keys(0b00), [key("z", false), key("ctrl", false)]);
}

#[test]
fn changing_profile_releases_held_keys_and_ignores_the_late_release() {
    let mut rig = Rig::new(|p| p.set_binding("key1", combo("shift")));
    rig.keys(1);
    let mut next = Profile::new("Next");
    next.set_binding("key1", combo("a"));
    let mut out = Vec::new();
    rig.driver.set_profile(compile(&next, Rect::UNIT), &mut out);
    assert_eq!(out, [key("shift", false)]);
    assert_eq!(rig.keys(0), []);
    assert_eq!(rig.keys(1), [key("a", true)]);
}

#[test]
fn a_key_still_down_after_reconnecting_fires_again() {
    let mut rig = Rig::new(|p| p.set_binding("key1", combo("a")));
    rig.keys(1);
    let mut out = Vec::new();
    rig.driver.disconnect(&mut out);
    assert_eq!(out, [key("a", false)]);
    assert_eq!(rig.keys(1), [key("a", true)]);
}

#[test]
fn media_keys_work_from_either_possible_source() {
    let action = || combo("a");
    let mut device = DeviceDescription::clone(&DeviceDescription::hs611());
    let (first, second) = (
        device.control("media1").unwrap(),
        device.control("media2").unwrap(),
    );
    device.controls[first.0].source = ControlSource::Bit { bit: 12 };
    device.controls[second.0].source = ControlSource::Evdev { code: 165 };
    assert!(device.needs_aux_interface());

    let mut profile = Profile::new("Test");
    profile.set_binding("media1", action());
    profile.set_binding("media2", action());
    let compiled = CompiledProfile::compile(&profile, &device, device.limits, Rect::UNIT).unwrap();
    let driver = Driver::new(Arc::new(device), Arc::new(compiled));
    let mut rig = Rig {
        driver,
        now: Duration::from_secs(1),
    };

    assert_eq!(rig.keys(1 << 12), [key("a", true)]);
    assert_eq!(rig.keys(0), [key("a", false)]);
    let mut out = Vec::new();
    assert_eq!(
        rig.driver.handle_evdev(165, true, rig.now, &mut out),
        Some(second)
    );
    assert_eq!(rig.driver.handle_evdev(165, true, rig.now, &mut out), None);
    assert_eq!(rig.driver.handle_evdev(999, true, rig.now, &mut out), None);
    assert_eq!(
        rig.driver.handle_evdev(165, false, rig.now, &mut out),
        Some(second)
    );
    assert_eq!(out, tapped("a"));
}

#[test]
fn run_and_profile_requests_are_handed_over() {
    let mut rig = Rig::new(|p| {
        p.set_binding(
            "key1",
            Action::Run {
                argv: vec!["krita".into(), "a b".into()],
            },
        );
        p.set_binding("key2", Action::SwitchProfile { to: "next".into() });
    });
    let argv: Arc<[String]> = ["krita".to_owned(), "a b".to_owned()].into();
    assert_eq!(rig.keys(0b01), [Output::Request(Request::Run(argv))]);
    let switch = Request::SwitchProfile("next".into());
    assert_eq!(rig.keys(0b11), [Output::Request(switch)]);
}

// --- Macros, gestures and layers --------------------------------------------------------------

#[test]
fn a_macro_keeps_its_order_and_timing_and_leaves_nothing_pressed() {
    let parse = |text: &str| text.parse().unwrap();
    let steps = vec![
        MacroStep::Press(parse("shift")),
        MacroStep::Tap(parse("a")),
        MacroStep::WaitMs(50),
        MacroStep::Release(parse("ctrl")), // never pressed, so ignored
        MacroStep::Tap(parse("b")),
    ];
    let mut rig = Rig::new(|p| p.set_binding("key1", Action::Macro { steps }));
    assert_eq!(
        rig.keys(1),
        [key("shift", true), key("a", true), key("a", false)]
    );
    assert_eq!(rig.keys(0), []);
    assert_eq!(rig.wait(49), []);
    assert_eq!(
        rig.wait(1),
        [key("b", true), key("b", false), key("shift", false)]
    );
    assert_eq!(rig.driver.next_deadline(), None);
}

#[test]
fn a_double_click_has_gaps_between_its_events() {
    let action = Action::Mouse {
        button: MouseButton::Left,
        double: true,
    };
    let mut rig = Rig::new(|p| p.set_binding("key1", action));
    let button = |down| Output::Button {
        button: MouseButton::Left,
        down,
    };
    assert_eq!(rig.keys(1), [button(true)]);
    assert_eq!(rig.wait(30), [button(false)]);
    assert_eq!(rig.wait(30), [button(true)]);
    assert_eq!(rig.wait(30), [button(false)]);
}

fn gesture(edit: impl FnOnce(&mut Gesture)) -> Action {
    let mut gesture = Gesture {
        tap: combo("a"),
        ..Gesture::default()
    };
    edit(&mut gesture);
    Action::Gesture(Box::new(gesture))
}

#[test]
fn one_key_can_tap_hold_and_double_tap() {
    let action = gesture(|g| {
        g.hold = combo("shift");
        g.double_tap = combo("b");
    });
    let mut rig = Rig::new(|p| p.set_binding("key1", action));

    // Tap: decided once a second press can no longer follow.
    assert_eq!(rig.keys(1), []);
    assert_eq!(rig.keys(0), []);
    assert_eq!(rig.wait(249), []);
    assert_eq!(rig.wait(1), tapped("a"));

    // Hold: starts at the threshold and lasts until release.
    assert_eq!(rig.keys(1), []);
    assert_eq!(rig.wait(500), [key("shift", true)]);
    assert_eq!(rig.keys(0), [key("shift", false)]);

    // Double tap: the second press holds its action.
    rig.keys(1);
    rig.keys(0);
    rig.wait(100);
    assert_eq!(rig.keys(1), [key("b", true)]);
    assert_eq!(rig.keys(0), [key("b", false)]);
    assert_eq!(rig.driver.next_deadline(), None);
}

#[test]
fn a_tap_is_immediate_without_a_double_tap_action() {
    let mut rig = Rig::new(|p| p.set_binding("key1", gesture(|g| g.hold = combo("shift"))));
    rig.keys(1);
    assert_eq!(rig.keys(0), tapped("a"));
}

#[test]
fn a_late_release_still_counts_as_a_hold() {
    // The release arrives before the thread had a chance to wake up for the deadline.
    let mut rig = Rig::new(|p| p.set_binding("key1", gesture(|g| g.hold = combo("b"))));
    rig.keys(1);
    rig.now += Duration::from_millis(600);
    assert_eq!(rig.keys(0), tapped("b"));
}

#[test]
fn a_tapped_pen_button_lasts_long_enough_to_be_seen() {
    let press = Action::PenButton {
        button: PenButton::Primary,
    };
    let mut rig = Rig::new(|p| p.set_binding("key1", gesture(|g| g.tap = press)));
    let button = |down| Output::PenButton {
        button: PenButton::Primary,
        down,
    };
    rig.keys(1);
    assert_eq!(rig.keys(0), [button(true)]);
    assert_eq!(rig.wait(30), [button(false)]);
}

fn with_layer(profile: &mut Profile, hold: bool) {
    profile.set_binding(
        "key1",
        Action::Layer {
            name: "alt".into(),
            hold,
        },
    );
    profile.set_binding("key2", combo("a"));
    profile.set_binding("key3", combo("c"));
    profile
        .layers
        .entry("alt".into())
        .or_default()
        .insert("key2".into(), combo("b"));
}

#[test]
fn a_held_layer_replaces_only_the_bindings_it_defines() {
    let mut rig = Rig::new(|p| with_layer(p, true));
    assert_eq!(rig.keys(0b001), []);
    assert_eq!(rig.keys(0b011), [key("b", true)]);
    // Releasing the layer first must not release `a`, which was never pressed.
    assert_eq!(rig.keys(0b010), []);
    assert_eq!(rig.keys(0b000), [key("b", false)]);
    assert_eq!(rig.keys(0b010), [key("a", true)]);
    rig.keys(0);
    rig.keys(0b001);
    assert_eq!(rig.keys(0b101), [key("c", true)]);
}

#[test]
fn a_toggled_layer_stays_until_toggled_again() {
    let mut rig = Rig::new(|p| with_layer(p, false));
    let notice = |active| {
        Output::Request(Request::Notify(Notice::Layer {
            name: "alt".into(),
            active,
        }))
    };
    assert_eq!(rig.keys(1), [notice(true)]);
    rig.keys(0);
    assert_eq!(rig.keys(0b10), [key("b", true)]);
    rig.keys(0);
    assert_eq!(rig.keys(1), [notice(false)]);
    rig.keys(0);
    assert_eq!(rig.keys(0b10), [key("a", true)]);
}

// --- Touch strip ------------------------------------------------------------------------------

#[test]
fn a_late_tap_still_has_a_gap_between_press_and_release() {
    // The thread wakes up well after the double-tap window closed.
    let press = Action::PenButton {
        button: PenButton::Primary,
    };
    let action = gesture(|g| {
        g.tap = press;
        g.double_tap = combo("b");
    });
    let mut rig = Rig::new(|p| p.set_binding("key1", action));
    let button = |down| Output::PenButton {
        button: PenButton::Primary,
        down,
    };
    rig.keys(1);
    rig.keys(0);
    rig.now += Duration::from_millis(400);
    let mut out = Vec::new();
    rig.driver.tick(rig.now, &mut out);
    assert_eq!(out, [button(true)]);
    assert_eq!(rig.wait(29), []);
    assert_eq!(rig.wait(1), [button(false)]);
}

fn strip_mode(name: &str, up: &str, down: &str, steps_per_unit: f64) -> StripMode {
    StripMode {
        name: name.into(),
        up: combo(up),
        down: combo(down),
        steps_per_unit,
    }
}

#[test]
fn the_strip_steps_with_movement_but_not_on_touch_or_lift() {
    let mut rig = Rig::new(|p| p.strip.modes = vec![strip_mode("One", "a", "b", 1.0)]);
    assert_eq!(rig.strip(4), []);
    assert_eq!(rig.strip(6), [tapped("a"), tapped("a")].concat());
    assert_eq!(rig.strip(5), tapped("b"));
    assert_eq!(rig.strip(0), []);
    assert_eq!(rig.strip(1), []);
}

#[test]
fn fractional_steps_do_not_drift() {
    let mut rig = Rig::new(|p| p.strip.modes = vec![strip_mode("Half", "a", "b", 0.5)]);
    let up: usize = (1..=8).map(|position| rig.strip(position).len() / 2).sum();
    assert_eq!(up, 3);
    let down: usize = (1..8)
        .rev()
        .map(|position| rig.strip(position).len() / 2)
        .sum();
    assert_eq!(down, 3);
}

#[test]
fn strip_modes_cycle_and_announce_themselves() {
    let mut rig = Rig::new(|p| {
        p.set_binding("key10", Action::CycleStripMode);
        p.strip.modes = vec![
            strip_mode("One", "a", "b", 1.0),
            strip_mode("Two", "c", "d", 1.0),
        ];
    });
    let notice = |name: &str| Output::Request(Request::Notify(Notice::StripMode(name.into())));
    assert_eq!(rig.keys(1 << 9), [notice("Two")]);
    rig.strip(1);
    assert_eq!(rig.strip(2), tapped("c"));
    rig.keys(0);
    assert_eq!(rig.keys(1 << 9), [notice("One")]);
}

#[test]
fn a_profile_with_fewer_strip_modes_starts_at_its_first() {
    let mut rig = Rig::new(|p| {
        p.set_binding("key10", Action::CycleStripMode);
        p.strip.modes = vec![
            strip_mode("One", "a", "b", 1.0),
            strip_mode("Two", "c", "d", 1.0),
        ];
    });
    rig.keys(1 << 9);
    rig.keys(0);
    let mut next = Profile::new("Next");
    next.strip.modes = vec![strip_mode("Only", "e", "f", 1.0)];
    rig.driver
        .set_profile(compile(&next, Rect::UNIT), &mut Vec::new());
    assert_eq!(rig.driver.strip_mode(), 0);
    rig.strip(1);
    assert_eq!(rig.strip(2), tapped("e"));
}

// --- Pen --------------------------------------------------------------------------------------

#[test]
fn corners_reach_the_edges_of_the_target() {
    let mut rig = Rig::with_target(Rect::new(0.5, 0.0, 0.5, 1.0), |p| {
        p.area.set_rect(Rect::new(0.25, 0.0, 0.5, 1.0));
    });
    let left = frame(&rig.pen(TIP, 0.0, 0.0, 4000));
    assert!(near(left.x, 0.5) && near(left.y, 0.0) && left.touching);
    let right = frame(&rig.pen(TIP, 1.0, 1.0, 4000));
    assert!(near(right.x, 1.0) && near(right.y, 1.0));
}

#[test]
fn rotation_moves_both_position_and_tilt() {
    let mut rig = Rig::new(|p| p.area.rotation = Rotation::R180);
    let f = frame(&rig.pen(0, 0.1, 0.2, 0));
    assert!(near(f.x, 0.9) && near(f.y, 0.8));
    assert_eq!((f.tilt_x, f.tilt_y), (-10.0, -20.0));
}

#[test]
fn light_contact_below_the_threshold_only_hovers() {
    let mut rig = Rig::new(|p| p.pen.tip_threshold = 0.5);
    let light = frame(&rig.pen(TIP, 0.5, 0.5, 2000));
    assert!(!light.touching && light.pressure == 0.0);
    let firm = frame(&rig.pen(TIP, 0.5, 0.5, 8191));
    assert!(firm.touching && near(firm.pressure, 1.0));
}

#[test]
fn a_button_held_as_the_pen_arrives_follows_the_pen_into_range() {
    let mut rig = Rig::new(|_| {});
    let out = rig.pen(LOWER, 0.5, 0.5, 0);
    let pressed = Output::PenButton {
        button: PenButton::Secondary,
        down: true,
    };
    let entry = out
        .iter()
        .position(|o| matches!(o, Output::Pen(f) if f.in_range))
        .expect("the pen comes into range");
    let button = out.iter().position(|o| *o == pressed).expect("the button");
    assert!(entry < button, "{out:?}");
}

#[test]
fn a_pen_that_stops_reporting_leaves_and_releases_its_buttons() {
    let mut rig = Rig::new(|_| {});
    rig.pen(LOWER | TIP, 0.5, 0.5, 4000);
    assert_eq!(rig.wait(99), []);
    let out = rig.wait(1);
    let released = Output::PenButton {
        button: PenButton::Secondary,
        down: false,
    };
    assert_eq!(out[0], released);
    let last = frame(&out);
    assert!(!last.in_range && !last.touching);
    assert_eq!(rig.driver.next_deadline(), None);
}

#[test]
fn pen_buttons_do_nothing_outside_an_ignored_area() {
    let mut rig = Rig::new(|p| {
        p.area.set_rect(Rect::new(0.0, 0.0, 0.5, 0.5));
        p.area.outside = OutsideArea::Ignore;
    });
    assert_eq!(rig.pen(LOWER, 0.8, 0.8, 0), []);
    // Coming back inside with the button still held presses it.
    let pressed = Output::PenButton {
        button: PenButton::Secondary,
        down: true,
    };
    assert!(rig.pen(LOWER, 0.2, 0.2, 0).contains(&pressed));
}

#[test]
fn leaving_the_area_ends_the_stroke_when_set_to_ignore() {
    let mut rig = Rig::new(|p| {
        p.area.set_rect(Rect::new(0.0, 0.0, 0.5, 0.5));
        p.area.outside = OutsideArea::Ignore;
    });
    assert!(frame(&rig.pen(TIP, 0.2, 0.2, 4000)).touching);
    assert!(!frame(&rig.pen(TIP, 0.8, 0.8, 4000)).in_range);
    assert_eq!(rig.pen(TIP, 0.9, 0.9, 4000), []);
}

#[test]
fn precision_slows_movement_around_where_it_started() {
    let action = Action::Precision {
        factor: 4.0,
        hold: true,
    };
    let mut rig = Rig::new(|p| p.set_binding("key1", action));
    rig.pen(0, 0.5, 0.5, 0);
    rig.keys(1);
    assert!(near(frame(&rig.pen(0, 0.4, 0.5, 0)).x, 0.4));
    assert!(near(frame(&rig.pen(0, 0.8, 0.5, 0)).x, 0.5));
    rig.keys(0);
    assert!(near(frame(&rig.pen(0, 0.79, 0.5, 0)).x, 0.79));
}

#[test]
fn relative_mode_moves_and_clicks_the_mouse() {
    let mut rig = Rig::new(|p| {
        p.pen.mode = PenMode::Relative;
        p.pen.sensitivity = 10.0;
    });
    assert_eq!(rig.pen(0, 0.5, 0.5, 0), []);
    // A tenth of 258.4 mm at 10 counts per millimetre.
    let out = rig.pen(0, 0.6, 0.5, 0);
    assert!(
        matches!(
            out[..],
            [Output::Motion {
                dx: 257..=259,
                dy: 0
            }]
        ),
        "{out:?}"
    );
    let click = |down| Output::Button {
        button: MouseButton::Left,
        down,
    };
    assert_eq!(rig.pen(TIP, 0.6, 0.5, 4000), [click(true)]);
    assert_eq!(rig.wait(100), [click(false)]);
    // Coming back somewhere else must not move the cursor.
    assert_eq!(rig.pen(0, 0.1, 0.1, 0), []);
}

#[test]
fn panning_lifts_the_pen_and_scrolls() {
    let mut rig = Rig::new(|p| p.pen.lower = Action::PanScroll { speed: 1.0 });
    rig.pen(TIP, 0.5, 0.5, 4000);
    let out = rig.pen(TIP | LOWER, 0.5, 0.5, 4000);
    assert!(!frame(&out).touching && frame(&out).in_range);
    let out = rig.pen(TIP | LOWER, 0.5, 0.6, 4000);
    assert!(
        matches!(
            out[..],
            [Output::Scroll {
                vertical: 190..=195,
                horizontal: 0
            }]
        ),
        "{out:?}"
    );
}

#[test]
fn the_tip_can_do_something_other_than_draw() {
    let mut rig = Rig::new(|p| p.pen.tip = combo("a"));
    let out = rig.pen(TIP, 0.5, 0.5, 4000);
    // The pen comes into range first, as it does for its buttons.
    assert!(matches!(out[0], Output::Pen(f) if f.in_range));
    assert_eq!(out[1], key("a", true));
    assert!(!frame(&out).touching);
    assert_eq!(rig.pen(0, 0.5, 0.5, 0)[0], key("a", false));
}

#[test]
fn holding_the_eraser_key_changes_the_tool() {
    let mut rig = Rig::new(|p| p.set_binding("key1", Action::Eraser { hold: true }));
    assert!(!frame(&rig.pen(0, 0.5, 0.5, 0)).eraser);
    rig.keys(1);
    assert!(frame(&rig.pen(0, 0.5, 0.5, 0)).eraser);
    rig.keys(0);
    assert!(!frame(&rig.pen(0, 0.5, 0.5, 0)).eraser);
}

// --- Properties -------------------------------------------------------------------------------

/// A report that is usually well formed, plus the pause that follows it.
fn any_event() -> impl Strategy<Value = ([u8; 12], u64)> {
    let kind = prop_oneof![Just(0xe0u8), Just(0xf0), Just(0x80), any::<u8>()];
    (kind, any::<[u8; 10]>(), 0u64..400).prop_map(|(kind, rest, pause)| {
        let mut report = [8; 12];
        report[1] = kind;
        report[2..].copy_from_slice(&rest);
        (report, pause)
    })
}

/// A profile in which the keys use every kind of action that can leave something held.
fn busy_profile(p: &mut Profile) {
    let ctrl_z: inkdeck_core::keys::KeyCombo = "ctrl+z".parse().unwrap();
    with_layer(p, true);
    p.set_binding("key4", combo("a+ctrl"));
    p.set_binding(
        "key5",
        gesture(|g| (g.hold, g.double_tap) = (combo("shift"), combo("ctrl"))),
    );
    let steps = vec![MacroStep::Press(ctrl_z), MacroStep::WaitMs(90)];
    p.set_binding("key6", Action::Macro { steps });
    p.set_binding("key7", Action::Relative { hold: false });
    p.set_binding(
        "key8",
        Action::Mouse {
            button: MouseButton::Left,
            double: false,
        },
    );
    p.set_binding(
        "key9",
        Action::Mouse {
            button: MouseButton::Left,
            double: true,
        },
    );
    p.set_binding("key10", Action::PanScroll { speed: 2.0 });
    p.strip.modes = vec![strip_mode("One", "a", "b", 1.5)];
    p.area.set_rect(Rect::new(0.2, 0.1, 0.6, 0.7));
    p.pen.smoothing = 0.5;
}

proptest! {
    #[test]
    fn nothing_stays_pressed_and_the_pen_stays_on_target(
        events in proptest::collection::vec(any_event(), 1..60),
    ) {
        let target = Rect::new(0.25, 0.5, 0.5, 0.25);
        let mut rig = Rig::with_target(target, busy_profile);
        let mut out = Vec::new();
        for (report, pause) in events {
            out.extend(rig.raw(report));
            out.extend(rig.wait(pause));
        }
        rig.driver.disconnect(&mut out);

        let mut down: Vec<Output> = Vec::new();
        let mut pen_in_range = false;
        for output in out {
            match output {
                Output::Key { down: true, .. }
                | Output::Button { down: true, .. }
                | Output::PenButton { down: true, .. } => {
                    prop_assert!(!down.contains(&output), "{output:?} pressed twice");
                    down.push(output);
                }
                Output::Key { code, .. } => {
                    let press = Output::Key { code, down: true };
                    let i = down.iter().position(|o| *o == press);
                    prop_assert!(i.is_some(), "{press:?} released without a press");
                    down.remove(i.unwrap());
                }
                Output::Button { button, .. } => {
                    let press = Output::Button { button, down: true };
                    let i = down.iter().position(|o| *o == press);
                    prop_assert!(i.is_some(), "{press:?} released without a press");
                    down.remove(i.unwrap());
                }
                Output::PenButton { button, .. } => {
                    down.retain(|o| *o != Output::PenButton { button, down: true });
                }
                Output::Pen(f) => {
                    pen_in_range = f.in_range;
                    prop_assert!((target.x - 1e-9..=target.x + target.w + 1e-9).contains(&f.x));
                    prop_assert!((target.y - 1e-9..=target.y + target.h + 1e-9).contains(&f.y));
                    prop_assert!((0.0..=1.0).contains(&f.pressure));
                }
                Output::Motion { .. } | Output::Scroll { .. } | Output::Request(_) => {}
            }
        }
        prop_assert!(down.is_empty(), "left pressed: {down:?}");
        prop_assert!(!pen_in_range);
        prop_assert_eq!(rig.driver.next_deadline(), None);
    }

    #[test]
    fn four_quarter_turns_change_nothing(x in 0.0..=1.0f64, y in 0.0..=1.0f64) {
        let start = inkdeck_core::geometry::Point::new(x, y);
        let end = (0..4).fold(start, |p, _| Rotation::R90.point(p));
        prop_assert!(near(start.x, end.x) && near(start.y, end.y));
    }
}

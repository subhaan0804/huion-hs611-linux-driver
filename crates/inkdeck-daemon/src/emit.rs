//! Translates core output into Linux input events. Nothing here does any I/O.

use std::io;

use evdev::{AbsoluteAxisCode as Abs, EventType, InputEvent, KeyCode, RelativeAxisCode as Rel};
use inkdeck_core::actions::{MouseButton, PenButton};
use inkdeck_core::device::Limits;
use inkdeck_core::output::{Output, PenFrame};
use inkdeck_core::pipeline::NOTCH;

/// The virtual device that an event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Pen,
    Keyboard,
    Mouse,
}

pub struct Translator {
    limits: Limits,
    /// The tool in range, if any.
    tool: Option<KeyCode>,
    /// High-resolution scrolling that does not add up to a whole notch yet.
    vertical: i32,
    horizontal: i32,
}

impl Translator {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            tool: None,
            vertical: 0,
            horizontal: 0,
        }
    }

    /// Calls `write` once per packet. The packets do not include `SYN_REPORT`.
    pub fn translate(
        &mut self,
        output: &Output,
        mut write: impl FnMut(Target, &[InputEvent]) -> io::Result<()>,
    ) -> io::Result<()> {
        match output {
            Output::Pen(frame) => self.pen(frame, write),
            Output::Key { code, down } => {
                write(Target::Keyboard, &[key(KeyCode::new(*code), *down)])
            }
            Output::Button { button, down } => {
                write(Target::Mouse, &[key(mouse_button(*button), *down)])
            }
            Output::PenButton { button, down } => {
                write(Target::Pen, &[key(pen_button(*button), *down)])
            }
            Output::Motion { dx, dy } => {
                write(Target::Mouse, &[rel(Rel::REL_X, *dx), rel(Rel::REL_Y, *dy)])
            }
            Output::Scroll {
                vertical,
                horizontal,
            } => {
                for (amount, pending, fine, coarse) in [
                    (
                        *vertical,
                        &mut self.vertical,
                        Rel::REL_WHEEL_HI_RES,
                        Rel::REL_WHEEL,
                    ),
                    (
                        *horizontal,
                        &mut self.horizontal,
                        Rel::REL_HWHEEL_HI_RES,
                        Rel::REL_HWHEEL,
                    ),
                ] {
                    if amount == 0 {
                        continue;
                    }
                    // Programs that do not know about fine scrolling need whole notches too.
                    *pending += amount;
                    let notches = *pending / NOTCH as i32;
                    *pending %= NOTCH as i32;
                    let events = [rel(fine, amount), rel(coarse, notches)];
                    write(Target::Mouse, &events[..if notches == 0 { 1 } else { 2 }])?;
                }
                Ok(())
            }
            Output::Request(_) => Ok(()),
        }
    }

    fn pen(
        &mut self,
        frame: &PenFrame,
        mut write: impl FnMut(Target, &[InputEvent]) -> io::Result<()>,
    ) -> io::Result<()> {
        let tool = frame.in_range.then_some(if frame.eraser {
            KeyCode::BTN_TOOL_RUBBER
        } else {
            KeyCode::BTN_TOOL_PEN
        });
        // Only one tool may be in range, so the old one has to leave in a packet of its own.
        if let Some(old) = self.tool
            && tool != self.tool
        {
            let leave = [
                abs(Abs::ABS_PRESSURE, 0),
                key(KeyCode::BTN_TOUCH, false),
                key(old, false),
            ];
            write(Target::Pen, &leave)?;
            if tool.is_none() {
                // KDE hides the cursor while no tablet tool is in range, until the mouse moves.
                // A move there and back shows it again where the pen was, without moving it.
                write(Target::Mouse, &[rel(Rel::REL_X, 1)])?;
                write(Target::Mouse, &[rel(Rel::REL_X, -1)])?;
            }
        }
        self.tool = tool;
        let Some(tool) = tool else { return Ok(()) };
        let scale = |value: f64, max: u32| (value * f64::from(max)).round() as i32;
        let limits = &self.limits;
        let events = [
            key(tool, true),
            abs(Abs::ABS_X, scale(frame.x, limits.max_x)),
            abs(Abs::ABS_Y, scale(frame.y, limits.max_y)),
            abs(
                Abs::ABS_PRESSURE,
                scale(frame.pressure, limits.max_pressure.into()),
            ),
            abs(Abs::ABS_TILT_X, frame.tilt_x.round() as i32),
            abs(Abs::ABS_TILT_Y, frame.tilt_y.round() as i32),
            key(KeyCode::BTN_TOUCH, frame.touching),
        ];
        write(Target::Pen, &events)
    }
}

pub fn mouse_button(button: MouseButton) -> KeyCode {
    match button {
        MouseButton::Left => KeyCode::BTN_LEFT,
        MouseButton::Right => KeyCode::BTN_RIGHT,
        MouseButton::Middle => KeyCode::BTN_MIDDLE,
        MouseButton::Back => KeyCode::BTN_SIDE,
        MouseButton::Forward => KeyCode::BTN_EXTRA,
    }
}

pub fn pen_button(button: PenButton) -> KeyCode {
    match button {
        PenButton::Primary => KeyCode::BTN_STYLUS,
        PenButton::Secondary => KeyCode::BTN_STYLUS2,
    }
}

fn key(code: KeyCode, down: bool) -> InputEvent {
    InputEvent::new(EventType::KEY.0, code.code(), i32::from(down))
}

fn abs(axis: Abs, value: i32) -> InputEvent {
    InputEvent::new(EventType::ABSOLUTE.0, axis.0, value)
}

fn rel(axis: Rel, value: i32) -> InputEvent {
    InputEvent::new(EventType::RELATIVE.0, axis.0, value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdeck_core::device::DeviceDescription;
    use inkdeck_core::keys::KEYS;

    type Packet = (Target, Vec<(u16, i32)>);

    fn run(translator: &mut Translator, output: Output) -> Vec<Packet> {
        let mut packets = Vec::new();
        translator
            .translate(&output, |target, events| {
                let events = events.iter().map(|e| (e.code(), e.value())).collect();
                packets.push((target, events));
                Ok(())
            })
            .unwrap();
        packets
    }

    fn translator() -> Translator {
        Translator::new(DeviceDescription::hs611().limits)
    }

    fn pen(eraser: bool) -> PenFrame {
        PenFrame {
            x: 1.0,
            y: 0.5,
            pressure: 1.0,
            tilt_x: -10.4,
            in_range: true,
            touching: true,
            eraser,
            ..PenFrame::default()
        }
    }

    #[test]
    fn a_pen_frame_becomes_one_full_packet() {
        let packets = run(&mut translator(), Output::Pen(pen(false)));
        let expected = vec![
            (KeyCode::BTN_TOOL_PEN.code(), 1),
            (Abs::ABS_X.0, 51680),
            (Abs::ABS_Y.0, 16150),
            (Abs::ABS_PRESSURE.0, 8191),
            (Abs::ABS_TILT_X.0, -10),
            (Abs::ABS_TILT_Y.0, 0),
            (KeyCode::BTN_TOUCH.code(), 1),
        ];
        assert_eq!(packets, [(Target::Pen, expected)]);
    }

    #[test]
    fn the_old_tool_leaves_before_the_new_one_arrives() {
        let mut t = translator();
        run(&mut t, Output::Pen(pen(false)));
        let packets = run(&mut t, Output::Pen(pen(true)));
        assert_eq!(packets.len(), 2);
        assert_eq!(
            packets[0].1.last(),
            Some(&(KeyCode::BTN_TOOL_PEN.code(), 0))
        );
        assert_eq!(
            packets[1].1.first(),
            Some(&(KeyCode::BTN_TOOL_RUBBER.code(), 1))
        );

        let gone = Output::Pen(PenFrame::default());
        let packets = run(&mut t, gone.clone());
        let expected = vec![
            (Abs::ABS_PRESSURE.0, 0),
            (KeyCode::BTN_TOUCH.code(), 0),
            (KeyCode::BTN_TOOL_RUBBER.code(), 0),
        ];
        // The mouse moves there and back, so that KDE shows the cursor where the pen left.
        let x = Rel::REL_X.0;
        assert_eq!(
            packets,
            [
                (Target::Pen, expected),
                (Target::Mouse, vec![(x, 1)]),
                (Target::Mouse, vec![(x, -1)]),
            ]
        );
        assert_eq!(run(&mut t, gone), []);
    }

    #[test]
    fn fine_scrolling_adds_up_to_whole_notches() {
        let mut t = translator();
        let scroll = |vertical| Output::Scroll {
            vertical,
            horizontal: 0,
        };
        let fine = |value| (Rel::REL_WHEEL_HI_RES.0, value);
        assert_eq!(run(&mut t, scroll(70)), [(Target::Mouse, vec![fine(70)])]);
        let notch = (Rel::REL_WHEEL.0, 1);
        assert_eq!(
            run(&mut t, scroll(70)),
            [(Target::Mouse, vec![fine(70), notch])]
        );
        assert_eq!(run(&mut t, scroll(-30)), [(Target::Mouse, vec![fine(-30)])]);
    }

    /// The key table is typed by hand, so compare it with the evdev crate's names.
    #[test]
    fn key_codes_match_evdev() {
        for key in KEYS
            .iter()
            .filter(|key| key.name.len() == 1 || key.name.starts_with("kp"))
        {
            let expected = match key.name {
                "kpdivide" => "KEY_KPSLASH".into(),
                "kpmultiply" => "KEY_KPASTERISK".into(),
                name => format!("KEY_{}", name.to_uppercase()),
            };
            assert_eq!(format!("{:?}", KeyCode::new(key.code)), expected);
        }
    }
}

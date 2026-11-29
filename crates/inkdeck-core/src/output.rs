//! What the core asks the outside world to do.

use std::sync::Arc;

use crate::actions::{MouseButton, PenButton};

#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// The complete new state of the virtual pen.
    Pen(PenFrame),
    Key {
        code: u16,
        down: bool,
    },
    Button {
        button: MouseButton,
        down: bool,
    },
    /// Separate from [`PenFrame`] so that a press and release between two reports is not lost.
    PenButton {
        button: PenButton,
        down: bool,
    },
    /// Relative pointer movement in mouse counts.
    Motion {
        dx: i32,
        dy: i32,
    },
    /// Scrolling in 1/120ths of a wheel notch. Positive values scroll up and right.
    Scroll {
        vertical: i32,
        horizontal: i32,
    },
    /// Work for the control thread. It never runs on the device thread.
    Request(Request),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PenFrame {
    /// Position on the desktop, 0.0–1.0.
    pub x: f64,
    pub y: f64,
    /// 0.0–1.0, and zero unless `touching`.
    pub pressure: f64,
    /// Degrees.
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub in_range: bool,
    pub touching: bool,
    pub eraser: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Run(Arc<[String]>),
    SwitchProfile(Arc<str>),
    NextMonitor,
    OpenSettings,
    /// A mode changed and the user may want to see its new state.
    Notify(Notice),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    StripMode(Arc<str>),
    Precision(bool),
    Relative(bool),
    Eraser(bool),
    Layer { name: Arc<str>, active: bool },
}

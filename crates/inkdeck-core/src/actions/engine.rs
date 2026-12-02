//! Runs the actions bound to controls.
//!
//! Three rules keep keys from getting stuck:
//!
//! * A release ends the action that its press started, whatever the binding is by then.
//! * Keys and buttons are counted, so when two controls hold Ctrl, it goes up only after both
//!   are released.
//! * [`Engine::release_all`] ends everything. It runs on profile changes, when the tablet is
//!   disconnected and on shutdown.

use std::time::Duration;

use super::{Action, Direction, Gesture, MacroStep, MouseButton, PenButton};
use crate::device::ControlIndex;
use crate::keys::KeyCombo;
use crate::output::{Notice, Output, Request};
use crate::pipeline::NOTCH;
use crate::profile::CompiledProfile;

/// Macros that may run at once. Triggers beyond this are ignored, so that a macro bound to the
/// strip cannot pile up.
const MAX_SCRIPTS: usize = 8;

/// Gap between the events of a double click. Events at the same instant look like a bouncing
/// switch to libinput, which drops them.
const CLICK_GAP: Duration = Duration::from_millis(30);

/// Something that can be held down on a virtual device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Key(u16),
    Button(MouseButton),
    Pen(PenButton),
}

impl Target {
    fn output(self, down: bool) -> Output {
        match self {
            Self::Key(code) => Output::Key { code, down },
            Self::Button(button) => Output::Button { button, down },
            Self::Pen(button) => Output::PenButton { button, down },
        }
    }
}

/// Counts how many holders each target has.
#[derive(Debug, Default)]
struct Held(Vec<(Target, usize)>);

impl Held {
    fn press(&mut self, target: Target, out: &mut Vec<Output>) {
        if let Some((_, count)) = self.0.iter_mut().find(|(held, _)| *held == target) {
            *count += 1;
        } else {
            self.0.push((target, 1));
            out.push(target.output(true));
        }
    }

    fn release(&mut self, target: Target, out: &mut Vec<Output>) {
        let Some(i) = self.0.iter().position(|(held, _)| *held == target) else {
            return;
        };
        self.0[i].1 -= 1;
        if self.0[i].1 == 0 {
            self.0.remove(i);
            out.push(target.output(false));
        }
    }

    fn press_combo(&mut self, combo: &KeyCombo, out: &mut Vec<Output>) {
        for code in combo.codes() {
            self.press(Target::Key(*code), out);
        }
    }

    fn release_combo(&mut self, combo: &KeyCombo, out: &mut Vec<Output>) {
        for code in combo.codes().iter().rev() {
            self.release(Target::Key(*code), out);
        }
    }

    fn clear(&mut self, out: &mut Vec<Output>) {
        out.extend(
            self.0
                .drain(..)
                .rev()
                .map(|(target, _)| target.output(false)),
        );
    }
}

/// A mode that can be toggled, and reversed for as long as something holds it.
#[derive(Debug, Clone, Copy, Default)]
struct Switch {
    toggled: bool,
    holders: usize,
}

impl Switch {
    fn is_on(self) -> bool {
        self.toggled != (self.holders > 0)
    }
}

/// Modes that change how the pen and the other controls behave.
#[derive(Debug, Default)]
pub struct Modes {
    eraser: Switch,
    relative: Switch,
    precision: Switch,
    precision_factor: f64,
    pan: Vec<f64>,
    held_layers: Vec<String>,
    toggled_layer: Option<String>,
}

impl Modes {
    pub fn eraser(&self) -> bool {
        self.eraser.is_on()
    }

    /// True when the profile's own movement mode is reversed.
    pub fn relative(&self) -> bool {
        self.relative.is_on()
    }

    pub fn precision_factor(&self) -> Option<f64> {
        self.precision.is_on().then_some(self.precision_factor)
    }

    pub fn pan_speed(&self) -> Option<f64> {
        self.pan.last().copied()
    }

    /// The layer held most recently, or else the toggled one.
    pub fn layer(&self) -> Option<&str> {
        self.held_layers
            .last()
            .or(self.toggled_layer.as_ref())
            .map(String::as_str)
    }
}

#[derive(Debug, Clone, Default)]
struct Control {
    pressed: bool,
    phase: Phase,
}

#[derive(Debug, Clone, Default)]
enum Phase {
    #[default]
    Idle,
    /// An action is running until the control is released.
    Active(Action),
    /// A gesture control is down, and it is not yet clear whether this is a tap or a hold.
    Down {
        gesture: Box<Gesture>,
        since: Duration,
    },
    /// A gesture control was tapped, and a second tap may still follow.
    Tapped {
        gesture: Box<Gesture>,
        since: Duration,
    },
}

impl Phase {
    /// When this phase ends without further input.
    fn deadline(&self) -> Option<Duration> {
        match self {
            Self::Down { gesture, since } if gesture.hold != Action::Disabled => {
                Some(*since + Duration::from_millis(gesture.hold_ms.into()))
            }
            Self::Tapped { gesture, since } => {
                Some(*since + Duration::from_millis(gesture.double_tap_ms.into()))
            }
            _ => None,
        }
    }
}

/// A macro in progress. It tracks what it pressed, so it can only release its own keys and
/// leaves none of them down when it ends.
#[derive(Debug)]
struct Script {
    steps: std::vec::IntoIter<ScriptStep>,
    resume_at: Duration,
    pressed: Vec<Target>,
}

#[derive(Debug)]
enum ScriptStep {
    Press(Target),
    Release(Target),
    Wait(Duration),
}

#[derive(Debug, Default)]
struct Strip {
    mode: usize,
    /// Where the finger came down, and the steps fired since.
    touch: Option<(u8, i32)>,
}

#[derive(Debug)]
pub struct Engine {
    controls: Vec<Control>,
    held: Held,
    modes: Modes,
    scripts: Vec<Script>,
    strip: Strip,
}

impl Engine {
    pub fn new(control_count: usize) -> Self {
        Self {
            controls: vec![Control::default(); control_count],
            held: Held::default(),
            modes: Modes::default(),
            scripts: Vec::new(),
            strip: Strip::default(),
        }
    }

    pub fn modes(&self) -> &Modes {
        &self.modes
    }

    pub fn strip_mode(&self) -> usize {
        self.strip.mode
    }

    /// Goes back to the first strip mode if `profile` does not have the current one.
    pub fn fit_strip_mode(&mut self, profile: &CompiledProfile) {
        if self.strip.mode >= profile.strip_modes.len() {
            self.strip.mode = 0;
        }
    }

    /// Reports the state of a control. Returns whether it changed.
    pub fn set_control(
        &mut self,
        profile: &CompiledProfile,
        control: ControlIndex,
        pressed: bool,
        now: Duration,
        out: &mut Vec<Output>,
    ) -> bool {
        // This runs for every pen report, so the common case has to return early.
        if self
            .controls
            .get(control.0)
            .is_none_or(|c| c.pressed == pressed)
        {
            return false;
        }
        self.tick(profile, now, out);
        self.controls[control.0].pressed = pressed;
        let phase = std::mem::take(&mut self.controls[control.0].phase);
        let next = if pressed {
            self.on_press(profile, control, phase, now, out)
        } else {
            self.on_release(profile, phase, now, out)
        };
        self.controls[control.0].phase = next;
        true
    }

    fn on_press(
        &mut self,
        profile: &CompiledProfile,
        control: ControlIndex,
        phase: Phase,
        now: Duration,
        out: &mut Vec<Output>,
    ) -> Phase {
        if let Phase::Tapped { gesture, .. } = phase {
            self.begin(profile, &gesture.double_tap, now, out);
            return Phase::Active(gesture.double_tap);
        }
        match profile.binding(control, self.modes.layer()).cloned() {
            None | Some(Action::Disabled) => Phase::Idle,
            Some(Action::Gesture(gesture)) => Phase::Down {
                gesture,
                since: now,
            },
            Some(action) => {
                self.begin(profile, &action, now, out);
                Phase::Active(action)
            }
        }
    }

    fn on_release(
        &mut self,
        profile: &CompiledProfile,
        phase: Phase,
        now: Duration,
        out: &mut Vec<Output>,
    ) -> Phase {
        match phase {
            Phase::Active(action) => self.end(&action, out),
            Phase::Down { gesture, .. } if gesture.double_tap != Action::Disabled => {
                return Phase::Tapped {
                    gesture,
                    since: now,
                };
            }
            Phase::Down { gesture, .. } => self.trigger(profile, &gesture.tap, now, out),
            // `release_all` ran while the control was down.
            Phase::Idle | Phase::Tapped { .. } => {}
        }
        Phase::Idle
    }

    /// Reports the touch strip, with positions increasing in the "up" direction.
    pub fn set_strip(
        &mut self,
        profile: &CompiledProfile,
        position: Option<u8>,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        self.tick(profile, now, out);
        let Some(position) = position else {
            self.strip.touch = None;
            return;
        };
        let (start, fired) = *self.strip.touch.get_or_insert((position, 0));
        let Some(mode) = profile.strip_modes.get(self.strip.mode) else {
            return;
        };
        // Counting from where the finger came down keeps rounding errors from adding up.
        let distance = f64::from(position) - f64::from(start);
        let wanted = (distance * mode.steps_per_unit).trunc() as i32;
        self.strip.touch = Some((start, wanted));
        let action = if wanted > fired { &mode.up } else { &mode.down };
        for _ in 0..wanted.abs_diff(fired) {
            self.trigger(profile, action, now, out);
        }
    }

    /// Runs whatever has come due: gesture timeouts and macro steps.
    pub fn tick(&mut self, profile: &CompiledProfile, now: Duration, out: &mut Vec<Output>) {
        for i in 0..self.controls.len() {
            let due = self.controls[i]
                .phase
                .deadline()
                .is_some_and(|deadline| deadline <= now);
            if !due {
                continue;
            }
            // Actions start now rather than at the deadline, which may have passed a while
            // ago: a click's press and release still need their gap.
            let next = match std::mem::take(&mut self.controls[i].phase) {
                Phase::Down { gesture, .. } => {
                    self.begin(profile, &gesture.hold, now, out);
                    Phase::Active(gesture.hold)
                }
                Phase::Tapped { gesture, .. } => {
                    self.trigger(profile, &gesture.tap, now, out);
                    Phase::Idle
                }
                other => other,
            };
            self.controls[i].phase = next;
        }
        let held = &mut self.held;
        self.scripts
            .retain_mut(|script| script.advance(now, held, out));
    }

    /// When [`Engine::tick`] next has something to do.
    pub fn next_deadline(&self) -> Option<Duration> {
        let gestures = self
            .controls
            .iter()
            .filter_map(|control| control.phase.deadline());
        gestures
            .chain(self.scripts.iter().map(|script| script.resume_at))
            .min()
    }

    /// Ends every action and mode. A control that is still down does nothing until it is
    /// pressed again.
    pub fn release_all(&mut self, out: &mut Vec<Output>) {
        for control in &mut self.controls {
            control.phase = Phase::Idle;
        }
        self.scripts.clear();
        self.held.clear(out);
        self.modes = Modes::default();
        self.strip.touch = None;
    }

    /// Forgets which controls are down, because the tablet that reported them is gone.
    pub fn forget_controls(&mut self) {
        self.controls.fill(Control::default());
    }

    /// Holds the left mouse button for the pen tip in relative mode.
    pub fn set_click(&mut self, down: bool, out: &mut Vec<Output>) {
        let target = Target::Button(MouseButton::Left);
        if down {
            self.held.press(target, out)
        } else {
            self.held.release(target, out)
        }
    }

    /// Runs an action that is not tied to a control being held.
    fn trigger(
        &mut self,
        profile: &CompiledProfile,
        action: &Action,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        // Like the parts of a double click, mouse and pen buttons need some time between
        // press and release.
        let target = match action {
            Action::Mouse {
                button,
                double: false,
            } => Some(Target::Button(*button)),
            Action::PenButton { button } => Some(Target::Pen(*button)),
            _ => None,
        };
        if let Some(target) = target {
            let steps = vec![
                ScriptStep::Press(target),
                ScriptStep::Wait(CLICK_GAP),
                ScriptStep::Release(target),
            ];
            return self.run_script(steps, now, out);
        }
        self.begin(profile, action, now, out);
        self.end(action, out);
    }

    fn begin(
        &mut self,
        profile: &CompiledProfile,
        action: &Action,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        match action {
            // Validation keeps gestures from nesting, and the tip is handled by the pipeline.
            Action::Disabled | Action::PenTip | Action::Gesture(_) => {}
            Action::Key { combo, tap } => {
                self.held.press_combo(combo, out);
                if *tap {
                    self.held.release_combo(combo, out);
                }
            }
            Action::Media { key } => self.held.press(Target::Key(key.code()), out),
            Action::PenButton { button } => self.held.press(Target::Pen(*button), out),
            Action::Mouse {
                button,
                double: false,
            } => {
                self.held.press(Target::Button(*button), out);
            }
            Action::Mouse {
                button,
                double: true,
            } => {
                let target = Target::Button(*button);
                let steps = vec![
                    ScriptStep::Press(target),
                    ScriptStep::Wait(CLICK_GAP),
                    ScriptStep::Release(target),
                    ScriptStep::Wait(CLICK_GAP),
                    ScriptStep::Press(target),
                    ScriptStep::Wait(CLICK_GAP),
                    ScriptStep::Release(target),
                ];
                self.run_script(steps, now, out);
            }
            Action::Scroll { direction, amount } => {
                let units = (amount * NOTCH).round() as i32;
                let (vertical, horizontal) = match direction {
                    Direction::Up => (units, 0),
                    Direction::Down => (-units, 0),
                    Direction::Right => (0, units),
                    Direction::Left => (0, -units),
                };
                out.push(Output::Scroll {
                    vertical,
                    horizontal,
                });
            }
            Action::Macro { steps } => self.run_script(compile_macro(steps), now, out),
            Action::PanScroll { speed } => self.modes.pan.push(*speed),
            Action::Eraser { hold: true } => self.modes.eraser.holders += 1,
            Action::Eraser { hold: false } => {
                self.modes.eraser.toggled ^= true;
                notify(Notice::Eraser(self.modes.eraser()), out);
            }
            Action::Relative { hold: true } => self.modes.relative.holders += 1,
            Action::Relative { hold: false } => {
                self.modes.relative.toggled ^= true;
                notify(
                    Notice::Relative(self.modes.relative() != profile.relative),
                    out,
                );
            }
            Action::Precision { factor, hold } => {
                self.modes.precision_factor = *factor;
                if *hold {
                    self.modes.precision.holders += 1;
                } else {
                    self.modes.precision.toggled ^= true;
                    notify(Notice::Precision(self.modes.precision.is_on()), out);
                }
            }
            Action::Layer { name, hold: true } => self.modes.held_layers.push(name.clone()),
            Action::Layer { name, hold: false } => {
                let active = self.modes.toggled_layer.as_ref() != Some(name);
                self.modes.toggled_layer = active.then(|| name.clone());
                notify(
                    Notice::Layer {
                        name: name.as_str().into(),
                        active,
                    },
                    out,
                );
            }
            Action::CycleStripMode => {
                let count = profile.strip_modes.len().max(1);
                self.strip.mode = (self.strip.mode + 1) % count;
                self.strip.touch = None;
                if let Some(mode) = profile.strip_modes.get(self.strip.mode) {
                    notify(Notice::StripMode(mode.name.as_str().into()), out);
                }
            }
            Action::Run { argv } => {
                out.push(Output::Request(Request::Run(argv.as_slice().into())));
            }
            Action::NextMonitor => out.push(Output::Request(Request::NextMonitor)),
            Action::OpenSettings => out.push(Output::Request(Request::OpenSettings)),
            Action::SwitchProfile { to } => {
                out.push(Output::Request(Request::SwitchProfile(to.as_str().into())));
            }
        }
    }

    /// Undoes whatever [`Engine::begin`] left active.
    fn end(&mut self, action: &Action, out: &mut Vec<Output>) {
        match action {
            Action::Key { combo, tap: false } => self.held.release_combo(combo, out),
            Action::Media { key } => self.held.release(Target::Key(key.code()), out),
            Action::PenButton { button } => self.held.release(Target::Pen(*button), out),
            Action::Mouse {
                button,
                double: false,
            } => {
                self.held.release(Target::Button(*button), out);
            }
            Action::PanScroll { speed } => remove_last(&mut self.modes.pan, speed),
            Action::Eraser { hold: true } => drop_holder(&mut self.modes.eraser),
            Action::Relative { hold: true } => drop_holder(&mut self.modes.relative),
            Action::Precision { hold: true, .. } => drop_holder(&mut self.modes.precision),
            Action::Layer { name, hold: true } => {
                remove_last(&mut self.modes.held_layers, name);
            }
            _ => {}
        }
    }

    fn run_script(&mut self, steps: Vec<ScriptStep>, now: Duration, out: &mut Vec<Output>) {
        if self.scripts.len() == MAX_SCRIPTS {
            return;
        }
        let mut script = Script {
            steps: steps.into_iter(),
            resume_at: now,
            pressed: Vec::new(),
        };
        if script.advance(now, &mut self.held, out) {
            self.scripts.push(script);
        }
    }
}

impl Script {
    /// Runs the steps that are due. Returns false once the script has finished.
    fn advance(&mut self, now: Duration, held: &mut Held, out: &mut Vec<Output>) -> bool {
        while self.resume_at <= now {
            match self.steps.next() {
                Some(ScriptStep::Press(target)) => {
                    self.pressed.push(target);
                    held.press(target, out);
                }
                Some(ScriptStep::Release(target)) => {
                    if let Some(i) = self.pressed.iter().rposition(|t| *t == target) {
                        self.pressed.remove(i);
                        held.release(target, out);
                    }
                }
                // Measured from when the step was due, so a late wake-up does not add delay.
                Some(ScriptStep::Wait(duration)) => self.resume_at += duration,
                None => {
                    for target in self.pressed.drain(..).rev() {
                        held.release(target, out);
                    }
                    return false;
                }
            }
        }
        true
    }
}

fn compile_macro(steps: &[MacroStep]) -> Vec<ScriptStep> {
    let press = |combo: &KeyCombo| -> Vec<ScriptStep> {
        combo
            .codes()
            .iter()
            .map(|code| ScriptStep::Press(Target::Key(*code)))
            .collect()
    };
    let release = |combo: &KeyCombo| -> Vec<ScriptStep> {
        combo
            .codes()
            .iter()
            .rev()
            .map(|code| ScriptStep::Release(Target::Key(*code)))
            .collect()
    };
    steps
        .iter()
        .flat_map(|step| match step {
            MacroStep::Press(combo) => press(combo),
            MacroStep::Release(combo) => release(combo),
            MacroStep::Tap(combo) => press(combo).into_iter().chain(release(combo)).collect(),
            MacroStep::WaitMs(ms) => {
                vec![ScriptStep::Wait(Duration::from_millis((*ms).into()))]
            }
        })
        .collect()
}

fn notify(notice: Notice, out: &mut Vec<Output>) {
    out.push(Output::Request(Request::Notify(notice)));
}

fn drop_holder(switch: &mut Switch) {
    switch.holders = switch.holders.saturating_sub(1);
}

fn remove_last<T: PartialEq>(stack: &mut Vec<T>, value: &T) {
    if let Some(i) = stack.iter().rposition(|entry| entry == value) {
        stack.remove(i);
    }
}

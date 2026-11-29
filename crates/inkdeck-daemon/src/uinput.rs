//! Where translated events go: the kernel's uinput, or the log in a dry run.

use std::io;

use anyhow::{Context, Result};
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode as Abs, AttributeSet, BusType, InputEvent, InputId, KeyCode,
    PropType, RelativeAxisCode as Rel, UinputAbsSetup,
};
use inkdeck_core::actions::{MouseButton, PenButton};
use inkdeck_core::device::{DeviceDescription, Limits};
use inkdeck_core::keys::KEYS;
use inkdeck_core::output::Output;
use tracing::{info, warn};

use crate::emit::{Target, Translator, mouse_button, pen_button};

pub trait Sink {
    fn emit(&mut self, outputs: &[Output]) -> io::Result<()>;

    /// Kernel name of the virtual pen, such as `event12`, if there is one.
    fn pen_name(&mut self) -> Option<String> {
        None
    }
}

/// The three virtual devices. They disappear when this is dropped.
pub struct UinputSink {
    translator: Translator,
    devices: Devices,
}

struct Devices {
    pen: VirtualDevice,
    keyboard: VirtualDevice,
    mouse: VirtualDevice,
}

impl UinputSink {
    pub fn create(device: &DeviceDescription, limits: Limits) -> Result<Self> {
        let devices = Devices {
            pen: create_pen(device, limits).context(HELP)?,
            keyboard: create_keyboard().context(HELP)?,
            mouse: create_mouse().context(HELP)?,
        };
        Ok(Self {
            translator: Translator::new(limits),
            devices,
        })
    }
}

const HELP: &str = "cannot create a virtual input device. If this is a permission error, \
                    install the udev rule with dist/install-udev.sh";

impl Sink for UinputSink {
    fn emit(&mut self, outputs: &[Output]) -> io::Result<()> {
        let devices = &mut self.devices;
        for output in outputs {
            self.translator
                .translate(output, |target, events: &[InputEvent]| match target {
                    Target::Pen => devices.pen.emit(events),
                    Target::Keyboard => devices.keyboard.emit(events),
                    Target::Mouse => devices.mouse.emit(events),
                })?;
        }
        Ok(())
    }

    fn pen_name(&mut self) -> Option<String> {
        let nodes = self.devices.pen.enumerate_dev_nodes_blocking();
        let name = nodes
            .ok()
            .and_then(|mut nodes| Some(nodes.next()?.ok()?.file_name()?.to_str()?.to_owned()));
        if name.is_none() {
            warn!("cannot find the virtual pen, so KWin will not be configured for it");
        }
        name
    }
}

fn create_pen(device: &DeviceDescription, limits: Limits) -> io::Result<VirtualDevice> {
    let [width, height] = device.active_mm;
    let per_mm = |max: u32, mm: f64| (f64::from(max) / mm).round() as i32;
    let axis = |code, min, max, resolution| {
        UinputAbsSetup::new(code, AbsInfo::new(0, min, max, 0, 0, resolution))
    };
    let (max_x, max_y) = (limits.max_x as i32, limits.max_y as i32);
    let tilt = i32::from(limits.max_tilt);
    // libinput expects tilt resolution in units per radian.
    let tilt_resolution = 1f64.to_degrees().round() as i32;
    let mut keys: AttributeSet<KeyCode> = [
        KeyCode::BTN_TOOL_PEN,
        KeyCode::BTN_TOOL_RUBBER,
        KeyCode::BTN_TOUCH,
    ]
    .into_iter()
    .collect();
    for button in PenButton::ALL {
        keys.insert(pen_button(*button));
    }
    let properties: AttributeSet<PropType> = [PropType::POINTER].into_iter().collect();
    // The real tablet's IDs and name let libwacom, and so KDE's tablet settings, recognise it.
    let usb = &device.usb;
    VirtualDevice::builder()?
        .name("HUION Huion Tablet_HS611 Pen")
        .input_id(InputId::new(
            BusType::BUS_USB,
            usb.vendor_id,
            usb.product_id,
            1,
        ))
        .with_properties(&properties)?
        .with_keys(&keys)?
        .with_absolute_axis(&axis(Abs::ABS_X, 0, max_x, per_mm(limits.max_x, width)))?
        .with_absolute_axis(&axis(Abs::ABS_Y, 0, max_y, per_mm(limits.max_y, height)))?
        .with_absolute_axis(&axis(Abs::ABS_PRESSURE, 0, limits.max_pressure.into(), 0))?
        .with_absolute_axis(&axis(Abs::ABS_TILT_X, -tilt, tilt, tilt_resolution))?
        .with_absolute_axis(&axis(Abs::ABS_TILT_Y, -tilt, tilt, tilt_resolution))?
        .build()
}

fn create_keyboard() -> io::Result<VirtualDevice> {
    let keys: AttributeSet<KeyCode> = KEYS.iter().map(|key| KeyCode::new(key.code)).collect();
    VirtualDevice::builder()?
        .name("Inkdeck Keyboard")
        .with_keys(&keys)?
        .build()
}

fn create_mouse() -> io::Result<VirtualDevice> {
    let buttons: AttributeSet<KeyCode> = MouseButton::ALL
        .iter()
        .map(|button| mouse_button(*button))
        .collect();
    let axes: AttributeSet<Rel> = [
        Rel::REL_X,
        Rel::REL_Y,
        Rel::REL_WHEEL,
        Rel::REL_HWHEEL,
        Rel::REL_WHEEL_HI_RES,
        Rel::REL_HWHEEL_HI_RES,
    ]
    .into_iter()
    .collect();
    VirtualDevice::builder()?
        .name("Inkdeck Mouse")
        .with_keys(&buttons)?
        .with_relative_axes(&axes)?
        .build()
}

/// Logs what would have been sent, and creates no devices.
#[derive(Default)]
pub struct LogSink;

impl Sink for LogSink {
    fn emit(&mut self, outputs: &[Output]) -> io::Result<()> {
        for output in outputs {
            info!(target: "output", "{output:?}");
        }
        Ok(())
    }
}

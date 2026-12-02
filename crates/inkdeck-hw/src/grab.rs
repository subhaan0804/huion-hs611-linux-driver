//! Takes sole control of the tablet's keyboard, so that its keys do not type into any window.

use anyhow::{Context, Result};
use inkdeck_core::device::UsbSpec;

use crate::nodes::InterfaceNode;

/// Holds the tablet's key interface for as long as it exists. Closing the devices lets go, which
/// the kernel also does if the process dies.
pub struct KeyGrab {
    _devices: Vec<evdev::Device>,
}

impl KeyGrab {
    pub fn new(usb: &UsbSpec, nodes: &[InterfaceNode]) -> Result<Self> {
        let paths = nodes
            .iter()
            .filter(|node| node.interface == usb.aux_interface);
        let mut devices = Vec::new();
        for path in paths.flat_map(|node| &node.events) {
            let mut device = evdev::Device::open(path)
                .with_context(|| format!("cannot open {}", path.display()))?;
            device
                .grab()
                .with_context(|| format!("cannot take over {}", path.display()))?;
            devices.push(device);
        }
        Ok(Self { _devices: devices })
    }
}

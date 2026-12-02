//! Access to the physical tablet, shared by the daemon and the probe.
//!
//! [`nodes`] only reads sysfs. [`usb`] is the only module that changes the state of the tablet.

pub mod capture;
pub mod grab;
pub mod nodes;
pub mod usb;

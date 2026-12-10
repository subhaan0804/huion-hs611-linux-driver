//! The Inkdeck driver.
//!
//! * The **device thread** ([`device`]) reads reports, runs the core driver and writes to the
//!   virtual devices. It never waits for another thread.
//! * The **control thread** ([`control`]) owns configuration, clients and every decision that is
//!   not about a single report. It publishes a compiled profile for the device thread.
//! * The **desktop threads** ([`desktop`]) talk to Wayland and D-Bus. The driver works without
//!   them.
//!
//! Threads tell the control thread things through [`link::Sender`]. State shared in the other
//! direction is limited to the atomics in [`link::Shared`].

pub mod control;
pub mod desktop;
pub mod device;
pub mod emit;
pub mod link;
#[cfg(feature = "pen-diagnostics")]
pub mod penwatch;
pub mod selection;
pub mod server;
pub mod stats;
pub mod store;
pub mod telemetry;
pub mod uinput;

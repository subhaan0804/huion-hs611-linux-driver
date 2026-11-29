//! Everything about the tablet that does not need an operating system.
//!
//! Data flows one way: a raw HID report is decoded by [`protocol`], [`driver`] runs it through
//! the [`pipeline`] (pen) or the [`actions`] engine (everything else), and the result is a list
//! of [`output::Output`] values. Time is always passed in, so every behaviour is testable without
//! hardware, threads or sleeping.

pub mod actions;
pub mod config;
pub mod device;
pub mod driver;
pub mod geometry;
pub mod keys;
pub mod output;
pub mod pipeline;
pub mod profile;
pub mod protocol;

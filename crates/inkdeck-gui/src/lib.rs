//! The Inkdeck settings app.
//!
//! The app is only a client of the driver. [`backend`] talks to it on background threads and
//! [`model`] holds what the app knows, so the code that draws never waits for anything.
//! Everything that can be tested without drawing is kept out of [`pages`] and [`widgets`].

pub mod actions;
pub mod app;
pub mod area;
pub mod backend;
pub mod model;
pub mod pages;
pub mod theme;
pub mod widgets;

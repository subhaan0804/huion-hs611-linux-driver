//! Settings that apply to every profile. They are saved at once.

use eframe::egui::Ui;
use inkdeck_core::config::Theme;
use inkdeck_ipc::{DeviceStatus, Request};

use crate::model::Model;
use crate::widgets::card;

pub fn show(ui: &mut Ui, model: &mut Model) {
    let Some(snapshot) = model.snapshot().cloned() else {
        return;
    };
    let mut settings = snapshot.settings.clone();
    card(ui, "Options", |ui| {
        ui.checkbox(&mut settings.advanced, "Show advanced options");
        ui.weak(
            "Adds layers, tap and hold gestures, macros, running programs, profiles for \
             each app, and diagnostics.",
        );
    });
    card(ui, "Appearance", |ui| {
        ui.horizontal(|ui| {
            for (theme, label) in [
                (Theme::System, "Same as the system"),
                (Theme::Light, "Light"),
                (Theme::Dark, "Dark"),
            ] {
                ui.radio_value(&mut settings.theme, theme, label);
            }
        });
    });
    card(ui, "Desktop", |ui| {
        ui.checkbox(&mut settings.tray, "Show a tray icon");
        ui.checkbox(
            &mut settings.notifications,
            "Show a message when the profile or mode changes",
        );
    });
    if settings != snapshot.settings {
        model.request(Request::SetSettings { settings });
    }
    card(ui, "Tablet", |ui| {
        ui.weak(
            "Releasing the tablet gives it back to the system's own driver. Its keys then do \
             what they did before Inkdeck, until you connect it again.",
        );
        if snapshot.state.device == DeviceStatus::Released {
            if ui.button("Connect the tablet").clicked() {
                model.request(Request::ReconnectDevice);
            }
        } else if snapshot.state.device != DeviceStatus::Replaying {
            ui.horizontal(|ui| {
                if ui.button("Release the tablet").clicked() {
                    model.request(Request::ReleaseDevice);
                }
                if ui.button("Set it up again").clicked() {
                    model.request(Request::ReconnectDevice);
                }
            });
        }
    });
}

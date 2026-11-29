//! Managing profiles, and the rules that choose one for each app.

use eframe::egui::{self, ScrollArea, TextEdit, Ui};
use inkdeck_core::config::{AppRule, Document, Profile};
use inkdeck_ipc::Request;

use crate::backend::Snapshot;
use crate::model::{Editor, Model};
use crate::theme;
use crate::widgets::action_editor::{Choices, pick_id};
use crate::widgets::card;

#[derive(Default)]
pub struct ProfilesPage {
    new_name: String,
    /// The text to import, while the import box is open.
    import: Option<String>,
    import_error: Option<String>,
    /// The profile that the user was asked about deleting.
    confirm_delete: Option<String>,
    new_app: String,
}

impl ProfilesPage {
    pub fn show(&mut self, ui: &mut Ui, model: &mut Model, choices: &Choices) {
        let Some(snapshot) = model.snapshot().cloned() else {
            return;
        };
        card(ui, "Profiles", |ui| {
            self.list(ui, model, &snapshot);
            ui.separator();
            self.create(ui, model);
        });
        if self.import.is_some() {
            card(ui, "Import a profile", |ui| self.import(ui, model));
        }
        card(ui, "Apps", |ui| self.rules(ui, model, &snapshot, choices));
    }

    fn list(&mut self, ui: &mut Ui, model: &mut Model, snapshot: &Snapshot) {
        let dirty = model.editor.as_ref().is_some_and(Editor::is_dirty);
        if let Some(editor) = &mut model.editor {
            ui.horizontal(|ui| {
                ui.label("Name of the profile being edited:");
                ui.add(TextEdit::singleline(&mut editor.draft.name).desired_width(200.0));
            });
        }
        for (id, profile) in &snapshot.profiles {
            ui.push_id(id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let is_default = snapshot.settings.active_profile == *id;
                    let default = ui.radio(is_default, &profile.name);
                    let default = default.on_hover_text("Use this profile by default");
                    if default.clicked() && !is_default {
                        let mut settings = snapshot.settings.clone();
                        settings.active_profile = id.clone();
                        model.request(Request::SetSettings { settings });
                    }
                    if snapshot.state.current_profile == *id {
                        ui.colored_label(theme::palette(ui).accent, "in use");
                    }
                    if ui
                        .add_enabled(!dirty, egui::Button::new("Edit").small())
                        .clicked()
                    {
                        model.edit(id);
                    }
                    if ui.small_button("Duplicate").clicked() {
                        let name = format!("{} copy", profile.name);
                        model.create_profile(Profile {
                            name,
                            ..profile.clone()
                        });
                    }
                    let export = ui.small_button("Copy as text");
                    let export = export.on_hover_text("Copies the profile, to save or share it");
                    if export.clicked() {
                        match Document::new(profile.clone()).to_toml() {
                            Ok(text) => ui.copy_text(text),
                            Err(error) => model.message = Some(error.to_string()),
                        }
                    }
                    self.delete(ui, model, id, snapshot.profiles.len());
                });
            });
        }
    }

    fn delete(&mut self, ui: &mut Ui, model: &mut Model, id: &str, count: usize) {
        if self.confirm_delete.as_deref() == Some(id) {
            ui.label("Delete for good?");
            if ui.small_button("Delete").clicked() {
                // Unsaved changes to a deleted profile would keep it open in the editor.
                if model.editor.as_ref().is_some_and(|editor| editor.id == id) {
                    model.revert();
                }
                model.request(Request::DeleteProfile { id: id.to_owned() });
                self.confirm_delete = None;
            }
            if ui.small_button("Keep").clicked() {
                self.confirm_delete = None;
            }
        } else if ui
            .add_enabled(count > 1, egui::Button::new("Delete…").small())
            .clicked()
        {
            self.confirm_delete = Some(id.to_owned());
        }
    }

    fn create(&mut self, ui: &mut Ui, model: &mut Model) {
        ui.horizontal(|ui| {
            let name = TextEdit::singleline(&mut self.new_name);
            ui.add(name.hint_text("New profile name").desired_width(200.0));
            let name = self.new_name.trim().to_owned();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Create"))
                .clicked()
            {
                model.create_profile(Profile {
                    name,
                    ..Profile::starter()
                });
                self.new_name.clear();
            }
            if ui.button("Import…").clicked() {
                self.import = Some(String::new());
                self.import_error = None;
            }
        });
    }

    fn import(&mut self, ui: &mut Ui, model: &mut Model) {
        let Some(text) = &mut self.import else { return };
        ui.weak("Paste a profile here, as copied with “Copy as text” or from its file.");
        ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            let input = TextEdit::multiline(text).code_editor().desired_rows(6);
            ui.add(input.desired_width(f32::INFINITY));
        });
        if let Some(error) = &self.import_error {
            ui.colored_label(theme::palette(ui).warning, error);
        }
        let text = text.clone();
        ui.horizontal(|ui| {
            if ui.button("Import").clicked() {
                let parsed = Document::<Profile>::parse(&text).and_then(|document| {
                    document.value.validate(&model.device)?;
                    Ok(document.value)
                });
                match parsed {
                    Ok(profile) => {
                        model.create_profile(profile);
                        self.import = None;
                    }
                    Err(error) => self.import_error = Some(error.to_string()),
                }
            }
            if ui.button("Cancel").clicked() {
                self.import = None;
            }
        });
    }

    fn rules(&mut self, ui: &mut Ui, model: &mut Model, snapshot: &Snapshot, choices: &Choices) {
        ui.weak("Uses a different profile while one of these apps has focus.");
        let mut settings = snapshot.settings.clone();
        let mut removed = None;
        for (i, rule) in settings.app_rules.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.label(&rule.app_id);
                    ui.label("uses");
                    pick_id(ui, "rule-profile", &mut rule.profile, &choices.profiles);
                    if ui.small_button("Remove").clicked() {
                        removed = Some(i);
                    }
                });
            });
        }
        if let Some(i) = removed {
            settings.app_rules.remove(i);
        }
        ui.horizontal(|ui| {
            let app = TextEdit::singleline(&mut self.new_app);
            ui.add(
                app.hint_text("App ID, such as org.kde.krita")
                    .desired_width(240.0),
            );
            let seen = &snapshot.state.seen_apps;
            ui.add_enabled_ui(!seen.is_empty(), |ui| {
                ui.menu_button("Recent apps", |ui| {
                    for app in seen {
                        if ui.button(app).clicked() {
                            self.new_app = app.clone();
                        }
                    }
                });
            });
            let app_id = self.new_app.trim().to_owned();
            let profile = snapshot.profiles.keys().next();
            let new = !app_id.is_empty() && settings.profile_for_app(&app_id).is_none();
            if let Some(profile) = profile
                && ui.add_enabled(new, egui::Button::new("Add app")).clicked()
            {
                settings.app_rules.push(AppRule {
                    app_id,
                    profile: profile.clone(),
                });
                self.new_app.clear();
            }
        });
        if settings != snapshot.settings {
            model.request(Request::SetSettings { settings });
        }
    }
}

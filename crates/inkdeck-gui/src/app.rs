//! The window: the bar at the top, the list of pages and the current page.

use std::sync::Arc;

use eframe::egui::{self, Button, CentralPanel, ComboBox, Frame, Margin, Panel, ScrollArea, Ui};
use inkdeck_core::device::DeviceDescription;
use inkdeck_ipc::DeviceStatus;

use crate::backend::{Backend, Task};
use crate::model::{Connection, Editor, Model};
use crate::pages::pen::PenPage;
use crate::pages::profiles::ProfilesPage;
use crate::pages::tablet::TabletPage;
use crate::pages::{Page, diagnostics, mapping, settings};
use crate::theme;
use crate::widgets::action_editor::Choices;
use crate::widgets::column;

pub struct App {
    backend: Backend,
    pub model: Model,
    pub page: Page,
    pub tablet: TabletPage,
    pen: PenPage,
    profiles: ProfilesPage,
    live: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, backend: Backend, device: Arc<DeviceDescription>) -> Self {
        theme::install(ctx);
        Self {
            backend,
            model: Model::new(device),
            page: Page::Tablet,
            tablet: TabletPage::default(),
            pen: PenPage::default(),
            profiles: ProfilesPage::default(),
            live: false,
        }
    }

    /// Takes in what the backend sent, even while the window is hidden.
    pub fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(update) = self.backend.updates.try_recv() {
            self.model.update(update);
        }
        if let Some(snapshot) = self.model.snapshot() {
            ctx.set_theme(theme::preference(snapshot.settings.theme));
        }
        // Live events would otherwise keep the driver busy for a window nobody looks at.
        let live = self.page.is_live() && ctx.input(|input| input.focused);
        if self.live != live {
            self.live = live;
            self.backend.send(Task::Live(live));
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let margin = Frame::side_top_panel(ui.style()).inner_margin(Margin::same(10));
        Panel::top("top")
            .frame(margin)
            .show(ui, |ui| self.top_bar(ui));
        if self.model.message.is_some() {
            Panel::bottom("message")
                .frame(margin)
                .show(ui, |ui| self.message(ui));
        }
        Panel::left("pages")
            .frame(margin)
            .exact_size(150.0)
            .resizable(false)
            .show(ui, |ui| {
                // Tall enough to hit with the pen.
                ui.spacing_mut().interact_size.y = 36.0;
                let advanced = self.model.advanced();
                if self.page.is_advanced() && !advanced {
                    self.page = Page::Tablet;
                }
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                    for page in Page::ALL {
                        if advanced || !page.is_advanced() {
                            ui.selectable_value(&mut self.page, page, page.label());
                        }
                    }
                });
            });
        CentralPanel::default().show(ui, |ui| {
            // Each page keeps its own scroll position.
            ScrollArea::vertical()
                .id_salt(self.page.label())
                .auto_shrink(false)
                .show(ui, |ui| self.page(ui));
        });

        // Not during a drag: the driver lets go of the pen when its settings change, which would
        // end the drag after its first movement.
        if !ui.input(|input| input.pointer.any_down()) {
            self.model.sync_preview();
        }
        for task in self.model.tasks.drain(..) {
            self.backend.send(task);
        }
    }

    fn page(&mut self, ui: &mut Ui) {
        match &self.model.connection {
            Connection::Connecting => {
                ui.weak("Connecting…");
                return;
            }
            Connection::Lost(reason) => {
                ui.heading("The driver is not running");
                ui.label(format!("{reason}."));
                if self.model.editor.as_ref().is_some_and(Editor::is_dirty) {
                    ui.label("Your unsaved changes are kept for when it is back.");
                }
                if ui.button("Start the driver").clicked() {
                    self.model.tasks.push(Task::StartService);
                }
                return;
            }
            Connection::Ready(_) => {}
        }
        let choices = self.choices();
        match self.page {
            // These two size their own columns.
            Page::Tablet => self.tablet.show(ui, &mut self.model, &choices),
            Page::Pen => self.pen.show(ui, &mut self.model, &choices),
            Page::Mapping => column(ui, 1400.0, |ui| mapping::show(ui, &mut self.model)),
            Page::Profiles => column(ui, 900.0, |ui| {
                self.profiles.show(ui, &mut self.model, &choices);
            }),
            Page::Settings => column(ui, 720.0, |ui| settings::show(ui, &mut self.model)),
            Page::Diagnostics => column(ui, 1100.0, |ui| diagnostics::show(ui, &mut self.model)),
        }
    }

    fn choices(&self) -> Choices {
        let editor = self.model.editor.as_ref();
        let layers = editor.map(|editor| editor.draft.layers.keys().cloned().collect());
        Choices {
            layers: layers.unwrap_or_default(),
            profiles: self.profile_names(),
            advanced: self.model.advanced(),
        }
    }

    /// IDs and names.
    fn profile_names(&self) -> Vec<(String, String)> {
        let profiles = self.model.snapshot().into_iter().flat_map(|s| &s.profiles);
        profiles
            .map(|(id, profile)| (id.clone(), profile.name.clone()))
            .collect()
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let error = self.model.draft_error();
        let connected = self.model.snapshot().is_some();
        ui.horizontal(|ui| {
            self.profile_selector(ui);
            let dirty = self.model.editor.as_ref().is_some_and(Editor::is_dirty);
            let can_save = dirty && error.is_none() && connected;
            if ui.add_enabled(can_save, Button::new("Save")).clicked() {
                self.model.save();
            }
            if ui.add_enabled(dirty, Button::new("Revert")).clicked() {
                self.model.revert();
            }
            if dirty && error.is_none() {
                ui.weak("Trying out unsaved changes");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let failed = matches!(
                    self.model.snapshot().map(|s| &s.state.device),
                    Some(DeviceStatus::Failed { .. })
                );
                let palette = theme::palette(ui);
                let color = if failed {
                    palette.warning
                } else {
                    palette.text_weak
                };
                let status = egui::RichText::new(status_text(&self.model)).color(color);
                ui.add(egui::Label::new(status).truncate());
            });
        });
        if let Some(error) = error {
            ui.colored_label(theme::palette(ui).warning, format!("Cannot save: {error}"));
        }
    }

    fn profile_selector(&mut self, ui: &mut Ui) {
        let Some(editor) = &self.model.editor else {
            return;
        };
        let dirty = editor.is_dirty();
        let (current, name) = (editor.id.clone(), editor.draft.name.clone());
        ui.label("Editing");
        let mut chosen = None;
        let response = ui.add_enabled_ui(!dirty, |ui| {
            ComboBox::from_id_salt("profile")
                .width(170.0)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (id, name) in self.profile_names() {
                        if ui.selectable_label(id == current, name).clicked() {
                            chosen = Some(id);
                        }
                    }
                });
        });
        response
            .response
            .on_disabled_hover_text("Save or revert your changes first");
        if let Some(id) = chosen {
            self.model.edit(&id);
        }
    }

    fn message(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Dismiss").clicked() {
                self.model.message = None;
            }
            if let Some(message) = &self.model.message {
                let text = egui::RichText::new(message).color(theme::palette(ui).warning);
                ui.add(egui::Label::new(text).wrap());
            }
        });
    }
}

pub fn status_text(model: &Model) -> String {
    let Some(snapshot) = model.snapshot() else {
        return "Driver not running".into();
    };
    match &snapshot.state.device {
        DeviceStatus::Connected { firmware } => format!("Tablet connected ({firmware})"),
        DeviceStatus::Disconnected => "Tablet not connected".into(),
        DeviceStatus::Released => "Tablet released".into(),
        DeviceStatus::Replaying => "Replaying a capture".into(),
        DeviceStatus::Failed { message } => format!("Tablet not working: {message}"),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.receive(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}

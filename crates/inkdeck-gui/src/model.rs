//! What the app knows, and the profile being edited.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use inkdeck_core::config::{ConfigError, Profile, is_valid_profile_id};
use inkdeck_core::device::DeviceDescription;
use inkdeck_ipc::{Event, PenEvent, Request};

use crate::backend::{Snapshot, Task, Update};

const MAX_RAW_LINES: usize = 200;
const MAX_INK_POINTS: usize = 20_000;

pub struct Model {
    pub device: Arc<DeviceDescription>,
    pub connection: Connection,
    pub editor: Option<Editor>,
    pub live: Live,
    /// The latest problem, until it is dismissed.
    pub message: Option<String>,
    /// Work for the backend, sent after each frame.
    pub tasks: Vec<Task>,
}

pub enum Connection {
    Connecting,
    Lost(String),
    Ready(Box<Snapshot>),
}

/// A profile and the unsaved changes to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Editor {
    pub id: String,
    pub saved: Profile,
    pub draft: Profile,
    /// The draft that the driver is trying out.
    previewed: Option<Profile>,
}

/// What the tablet is doing right now.
#[derive(Debug, Default)]
pub struct Live {
    pub pressed: BTreeSet<String>,
    pub strip: Option<u8>,
    pub pen: Option<PenEvent>,
    pub rate: Option<u32>,
    pub raw: VecDeque<String>,
    /// Strokes on the test canvas.
    pub ink: VecDeque<InkPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkPoint {
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
    /// True for the first point of a stroke.
    pub starts: bool,
}

impl Editor {
    fn new(id: String, saved: Profile) -> Self {
        Self {
            id,
            draft: saved.clone(),
            saved,
            previewed: None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != self.draft
    }
}

impl Model {
    pub fn new(device: Arc<DeviceDescription>) -> Self {
        Self {
            device,
            connection: Connection::Connecting,
            editor: None,
            live: Live::default(),
            message: None,
            tasks: Vec::new(),
        }
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        match &self.connection {
            Connection::Ready(snapshot) => Some(snapshot),
            _ => None,
        }
    }

    pub fn update(&mut self, update: Update) {
        match update {
            Update::Snapshot(snapshot) => {
                self.refresh_editor(&snapshot);
                self.connection = Connection::Ready(snapshot);
            }
            Update::Disconnected(reason) => {
                self.connection = Connection::Lost(reason);
                self.live = Live {
                    ink: std::mem::take(&mut self.live.ink),
                    ..Live::default()
                };
                // A new connection starts without a preview. The draft itself is kept.
                if let Some(editor) = &mut self.editor {
                    editor.previewed = None;
                }
            }
            Update::Event(event) => self.live.event(event, &mut self.message),
            Update::Error(message) => self.message = Some(message),
        }
    }

    /// Takes over changes made elsewhere, but never at the cost of unsaved ones.
    fn refresh_editor(&mut self, snapshot: &Snapshot) {
        if let Some(editor) = &mut self.editor {
            match snapshot.profiles.get(&editor.id) {
                Some(profile) => {
                    if !editor.is_dirty() {
                        editor.draft = profile.clone();
                    }
                    editor.saved = profile.clone();
                    return;
                }
                // It was deleted elsewhere. Saving would bring it back.
                None if editor.is_dirty() => return,
                None => {}
            }
        }
        let current = &snapshot.state.current_profile;
        let profile = snapshot.profiles.get_key_value(current);
        self.editor = profile
            .or_else(|| snapshot.profiles.first_key_value())
            .map(|(id, profile)| Editor::new(id.clone(), profile.clone()));
    }

    /// Opens another profile for editing. Ignored while there are unsaved changes.
    pub fn edit(&mut self, id: &str) {
        if self.editor.as_ref().is_some_and(Editor::is_dirty) {
            return;
        }
        let profile = self
            .snapshot()
            .and_then(|snapshot| snapshot.profiles.get(id))
            .cloned();
        if let Some(profile) = profile {
            self.end_preview();
            self.editor = Some(Editor::new(id.to_owned(), profile));
        }
    }

    /// Whether every option is shown. Without a driver to ask, the simple view.
    pub fn advanced(&self) -> bool {
        self.snapshot().is_some_and(|s| s.settings.advanced)
    }

    /// The problem that keeps the draft from being saved.
    pub fn draft_error(&self) -> Option<ConfigError> {
        self.editor.as_ref()?.draft.validate(&self.device).err()
    }

    /// Lets the driver try out the draft if it has changed. Invalid drafts are skipped, so the
    /// last valid one stays in use while a value is being typed.
    pub fn sync_preview(&mut self) {
        if self.snapshot().is_none() {
            return;
        }
        let Some(editor) = &mut self.editor else {
            return;
        };
        if !editor.is_dirty() {
            self.end_preview();
        } else if editor.previewed.as_ref() != Some(&editor.draft)
            && editor.draft.validate(&self.device).is_ok()
        {
            editor.previewed = Some(editor.draft.clone());
            let profile = Box::new(editor.draft.clone());
            self.tasks
                .push(Task::Preview(Request::PreviewProfile { profile }));
        }
    }

    fn end_preview(&mut self) {
        if self
            .editor
            .as_mut()
            .is_some_and(|editor| editor.previewed.take().is_some())
        {
            self.tasks.push(Task::Preview(Request::EndPreview));
        }
    }

    pub fn save(&mut self) {
        if self.draft_error().is_some() {
            return;
        }
        if let Some(editor) = &self.editor {
            let profile = Box::new(editor.draft.clone());
            self.request(Request::SetProfile {
                id: editor.id.clone(),
                profile,
            });
        }
    }

    pub fn revert(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.draft = editor.saved.clone();
        }
    }

    pub fn request(&mut self, request: Request) {
        self.tasks.push(Task::Request(request));
    }

    /// Creates a profile and returns its ID.
    pub fn create_profile(&mut self, profile: Profile) -> String {
        let taken = |id: &str| self.snapshot().is_some_and(|s| s.profiles.contains_key(id));
        let id = new_profile_id(&profile.name, taken);
        self.request(Request::SetProfile {
            id: id.clone(),
            profile: Box::new(profile),
        });
        id
    }
}

impl Live {
    fn event(&mut self, event: Event, message: &mut Option<String>) {
        match event {
            Event::Control { id, pressed: true } => {
                self.pressed.insert(id);
            }
            Event::Control { id, pressed: false } => {
                self.pressed.remove(&id);
            }
            Event::Strip { position } => self.strip = position,
            Event::Pen { pen } => self.pen(pen),
            Event::ReportRate { per_second } => self.rate = Some(per_second),
            Event::Raw { data } => {
                if self.raw.len() == MAX_RAW_LINES {
                    self.raw.pop_front();
                }
                self.raw.push_back(data);
            }
            Event::Warning { message: text } => *message = Some(text),
            // These reach the app as a new snapshot instead.
            Event::Device { .. }
            | Event::ProfileChanged { .. }
            | Event::ProfilesChanged
            | Event::SettingsChanged
            | Event::OutputsChanged => {}
        }
    }

    fn pen(&mut self, pen: PenEvent) {
        let was_drawing = self.pen.is_some_and(|pen| pen.touching && pen.in_range);
        if pen.touching && pen.in_range {
            if self.ink.len() == MAX_INK_POINTS {
                self.ink.pop_front();
            }
            let PenEvent { x, y, pressure, .. } = pen;
            self.ink.push_back(InkPoint {
                x,
                y,
                pressure,
                starts: !was_drawing,
            });
        }
        self.pen = Some(pen);
    }
}

/// Turns a name into an unused profile ID.
fn new_profile_id(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut base = words.join("-");
    // All ASCII by now, and this leaves room for a number.
    base.truncate(48);
    if !is_valid_profile_id(&base) {
        base = "profile".into();
    }
    let numbered = (2..).map(|n: u32| format!("{base}-{n}"));
    std::iter::once(base.clone())
        .chain(numbered)
        .find(|id| !taken(id))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdeck_core::config::Settings;
    use inkdeck_ipc::{DeviceStatus, State};

    fn snapshot(profiles: &[(&str, Profile)]) -> Update {
        Update::Snapshot(Box::new(Snapshot {
            state: State {
                device: DeviceStatus::Disconnected,
                current_profile: "default".into(),
                focused_app: None,
                seen_apps: Vec::new(),
            },
            profiles: profiles
                .iter()
                .map(|(id, p)| ((*id).to_owned(), p.clone()))
                .collect(),
            settings: Settings::default(),
            outputs: Vec::new(),
        }))
    }

    fn model() -> Model {
        let mut model = Model::new(DeviceDescription::hs611());
        model.update(snapshot(&[
            ("default", Profile::new("Default")),
            ("other", Profile::new("Other")),
        ]));
        model
    }

    fn draft(model: &mut Model) -> &mut Profile {
        &mut model.editor.as_mut().unwrap().draft
    }

    fn previews(model: &mut Model) -> Vec<Task> {
        model.sync_preview();
        std::mem::take(&mut model.tasks)
    }

    #[test]
    fn each_change_is_previewed_once_and_reverting_ends_the_preview() {
        let mut model = model();
        assert!(previews(&mut model).is_empty());
        draft(&mut model).pen.smoothing = 0.5;
        let tasks = previews(&mut model);
        assert!(matches!(
            tasks[..],
            [Task::Preview(Request::PreviewProfile { .. })]
        ));
        assert!(previews(&mut model).is_empty());
        model.revert();
        let tasks = previews(&mut model);
        assert!(matches!(tasks[..], [Task::Preview(Request::EndPreview)]));
        assert!(previews(&mut model).is_empty());
    }

    #[test]
    fn an_invalid_draft_is_neither_previewed_nor_saved() {
        let mut model = model();
        draft(&mut model).pen.smoothing = 5.0;
        assert_eq!(model.draft_error().unwrap().path, "pen.smoothing");
        model.save();
        assert!(previews(&mut model).is_empty());
    }

    #[test]
    fn changes_made_elsewhere_never_replace_unsaved_ones() {
        let mut model = model();
        let update = || snapshot(&[("default", Profile::new("Renamed"))]);
        model.update(update());
        assert_eq!(draft(&mut model).name, "Renamed");

        draft(&mut model).name = "Mine".into();
        model.update(snapshot(&[("default", Profile::new("Theirs"))]));
        assert_eq!(draft(&mut model).name, "Mine");
        assert_eq!(model.editor.as_ref().unwrap().saved.name, "Theirs");
        model.edit("other");
        assert_eq!(model.editor.as_ref().unwrap().id, "default");

        model.update(snapshot(&[("other", Profile::new("Other"))]));
        assert_eq!(draft(&mut model).name, "Mine");
    }

    #[test]
    fn saving_leaves_nothing_unsaved() {
        let mut model = model();
        draft(&mut model).name = "Mine".into();
        model.save();
        assert!(matches!(
            model.tasks[..],
            [Task::Request(Request::SetProfile { ref id, .. })] if id == "default"
        ));
        model.update(snapshot(&[("default", Profile::new("Mine"))]));
        assert!(!model.editor.as_ref().unwrap().is_dirty());
    }

    #[test]
    fn a_draft_survives_a_lost_connection_and_is_previewed_again() {
        let mut model = model();
        draft(&mut model).name = "Mine".into();
        assert_eq!(previews(&mut model).len(), 1);
        model.update(Update::Disconnected("gone".into()));
        assert!(previews(&mut model).is_empty());
        model.update(snapshot(&[("default", Profile::new("Default"))]));
        assert_eq!(draft(&mut model).name, "Mine");
        assert_eq!(previews(&mut model).len(), 1);
    }

    #[test]
    fn strokes_start_when_the_pen_touches() {
        let mut model = model();
        for touching in [true, true, false, true] {
            let pen = PenEvent {
                x: 0.5,
                y: 0.5,
                raw_pressure: 0.5,
                pressure: 0.5,
                tilt_x: 0,
                tilt_y: 0,
                in_range: true,
                touching,
            };
            model.update(Update::Event(Event::Pen { pen }));
        }
        let starts: Vec<bool> = model.live.ink.iter().map(|point| point.starts).collect();
        assert_eq!(starts, [true, false, true]);
    }

    #[test]
    fn profile_names_become_valid_unused_ids() {
        let free = |_: &str| false;
        assert_eq!(
            new_profile_id("Krita (big brushes)", free),
            "krita-big-brushes"
        );
        assert_eq!(new_profile_id("चित्र", free), "profile");
        assert_eq!(new_profile_id("Next", free), "profile");
        assert_eq!(new_profile_id("Krita", |id| id == "krita"), "krita-2");
        assert!(is_valid_profile_id(&new_profile_id(
            &"long ".repeat(50),
            free
        )));
    }
}

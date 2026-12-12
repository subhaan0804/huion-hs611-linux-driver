//! Drives the real app off-screen, with a made-up connection. No window is opened.
//!
//! Set `INKDECK_SCREENSHOTS` to a directory to save a picture of every page in both themes.

#![allow(clippy::unwrap_used, reason = "helpers in integration tests may panic")]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{Theme, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use inkdeck_core::actions::{Action, Gesture};
use inkdeck_core::config::{self, AppRule, Mapping, Profile, Settings};
use inkdeck_core::device::DeviceDescription;
use inkdeck_core::geometry::Rect;
use inkdeck_gui::app::App;
use inkdeck_gui::backend::{Backend, Snapshot, Task, Update};
use inkdeck_gui::pages::Page;
use inkdeck_ipc::{DeviceStatus, Event, OutputInfo, PenEvent, Request, State};

struct Rig {
    harness: Harness<'static, Option<App>>,
    updates: Sender<Update>,
    tasks: Receiver<Task>,
}

fn snapshot(theme: config::Theme) -> Snapshot {
    let mut profile = Profile::starter();
    // The tests below rely on these two.
    profile.set_binding("key1", Action::key("ctrl+z").unwrap());
    profile.set_binding("key3", Action::key("b").unwrap());
    profile.layers.insert("Brushes".into(), BTreeMap::new());
    profile.set_binding(
        "key2",
        Action::Layer {
            name: "Brushes".into(),
            hold: true,
        },
    );
    profile.set_binding(
        "key4",
        Action::Gesture(Box::new(Gesture {
            tap: Action::key("e").unwrap(),
            hold: Action::Eraser { hold: true },
            ..Gesture::default()
        })),
    );
    profile.mapping = Mapping::Region {
        monitor: "HDMI-A-1".into(),
        region: Rect::new(0.1, 0.15, 0.6, 0.7),
    };
    profile.area.set_rect(Rect::new(0.1, 0.1, 0.8, 0.7));
    let output = |name: &str, x: f64, w: f64, h: f64| OutputInfo {
        name: name.into(),
        rect: Rect::new(x, 0.0, w, h),
    };
    Snapshot {
        state: State {
            device: DeviceStatus::Connected {
                firmware: "TEST_FIRMWARE".into(),
            },
            current_profile: "default".into(),
            focused_app: None,
            seen_apps: vec!["org.kde.krita".into()],
        },
        profiles: [
            ("default".to_owned(), profile),
            ("krita".to_owned(), Profile::new("Krita")),
        ]
        .into(),
        settings: Settings {
            theme,
            // The tests below use every feature; `simple_view_*` turns this off.
            advanced: true,
            app_rules: vec![AppRule {
                app_id: "org.kde.krita".into(),
                profile: "krita".into(),
            }],
            ..Settings::default()
        },
        outputs: vec![
            output("HDMI-A-1", 0.0, 1920.0, 1080.0),
            output("DP-1", 1920.0, 1080.0, 1920.0),
        ],
    }
}

impl Rig {
    /// Starts the app without a connection.
    fn disconnected() -> Self {
        Self::disconnected_with(DeviceDescription::hs611())
    }

    fn disconnected_with(device: Arc<DeviceDescription>) -> Self {
        let (task_sender, tasks) = mpsc::channel();
        let (updates, update_receiver) = mpsc::channel();
        let mut backend = Some(Backend {
            tasks: task_sender,
            updates: update_receiver,
        });
        let harness = Harness::builder()
            .with_size(vec2(1080.0, 720.0))
            .wgpu()
            .build_ui_state(
                move |ui, app: &mut Option<App>| {
                    if let Some(backend) = backend.take() {
                        *app = Some(App::new(ui.ctx(), backend, Arc::clone(&device)));
                    }
                    let app = app.as_mut().unwrap();
                    app.receive(ui.ctx());
                    app.draw(ui);
                },
                None,
            );
        Self {
            harness,
            updates,
            tasks,
        }
    }

    fn new(theme: config::Theme) -> Self {
        Self::with_device(theme, DeviceDescription::hs611())
    }

    fn with_device(theme: config::Theme, device: Arc<DeviceDescription>) -> Self {
        let mut rig = Self::disconnected_with(device);
        rig.update(Update::Snapshot(Box::new(snapshot(theme))));
        rig
    }

    fn update(&mut self, update: Update) {
        self.updates.send(update).unwrap();
        self.run();
    }

    fn run(&mut self) {
        // A fixed number of frames, because a text cursor never stops blinking.
        self.harness.run_steps(6);
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut().as_mut().unwrap()
    }

    fn draft(&mut self) -> Profile {
        self.app().model.editor.as_ref().unwrap().draft.clone()
    }

    fn click(&mut self, label: &str) {
        self.harness.get_by_label(label).click();
        self.run();
    }

    fn click_containing(&mut self, label: &str) {
        self.harness.get_by_label_contains(label).click();
        self.run();
    }

    fn requests(&self) -> Vec<Request> {
        let request = |task| match task {
            Task::Request(request) | Task::Preview(request) => Some(request),
            _ => None,
        };
        self.tasks.try_iter().filter_map(request).collect()
    }
}

#[test]
fn looking_at_every_page_changes_nothing() {
    let mut rig = Rig::new(config::Theme::Dark);
    let before = rig.draft();
    for page in Page::ALL {
        rig.app().page = page;
        rig.run();
    }
    rig.app().page = Page::Tablet;
    let device = DeviceDescription::hs611();
    let ids = device.controls.iter().map(|control| control.id.clone());
    for id in ids.chain(["strip".to_owned()]) {
        rig.app().tablet.selected = id;
        rig.run();
    }
    assert_eq!(rig.draft(), before);
    assert_eq!(rig.requests(), []);
}

#[test]
fn the_simple_view_hides_advanced_pages_and_layers() {
    let mut rig = Rig::new(config::Theme::Light);
    let mut simple = snapshot(config::Theme::Light);
    simple.settings.advanced = false;
    simple.profiles.get_mut("default").unwrap().layers.clear();
    rig.update(Update::Snapshot(Box::new(simple)));
    rig.app().page = Page::Profiles;
    rig.run();
    assert_eq!(
        rig.app().page,
        Page::Tablet,
        "a hidden page falls back to the tablet"
    );
    for hidden in ["Profiles", "Diagnostics", "Add layer"] {
        assert!(
            rig.harness.query_by_label(hidden).is_none(),
            "{hidden} is shown"
        );
    }
    for shown in ["Tablet", "Pen", "Mapping", "Settings"] {
        assert!(
            rig.harness.query_by_label(shown).is_some(),
            "{shown} is missing"
        );
    }
}

#[test]
fn a_key_can_be_chosen_changed_and_saved() {
    let mut rig = Rig::new(config::Theme::Dark);
    rig.click_containing("Key 3: B");
    assert_eq!(rig.app().tablet.selected, "key3");
    rig.click("Ctrl");
    assert_eq!(rig.draft().binding("key3"), Action::key("ctrl+b").as_ref());
    assert!(matches!(
        rig.requests()[..],
        [Request::PreviewProfile { .. }]
    ));

    rig.click("Save");
    let requests = rig.requests();
    let [Request::SetProfile { id, profile }] = &requests[..] else {
        panic!("{requests:?}")
    };
    assert_eq!(id, "default");
    assert_eq!(profile.binding("key3"), Action::key("ctrl+b").as_ref());

    rig.click("Revert");
    assert_eq!(rig.draft().binding("key3"), Action::key("b").as_ref());
    assert!(matches!(rig.requests()[..], [Request::EndPreview]));
}

#[test]
fn a_control_shows_what_it_did_before_inkdeck() {
    let mut rig = Rig::new(config::Theme::Dark);
    rig.click_containing("Media 1:");
    assert_eq!(rig.app().tablet.selected, "media1");
    rig.harness.get_by_label("Without Inkdeck: Mute");
}

#[test]
fn a_control_that_is_not_understood_yet_says_so() {
    let mut device = DeviceDescription::clone(&DeviceDescription::hs611());
    let media = device.control("media1").unwrap();
    device.controls[media.0].source = inkdeck_core::device::ControlSource::Unmapped;
    let mut rig = Rig::with_device(config::Theme::Dark, Arc::new(device));
    rig.click_containing("Media 1:");
    rig.harness
        .get_by_label_contains("does not know yet how this key reports");
}

#[test]
fn a_shortcut_can_be_recorded() {
    use eframe::egui::{Key, Modifiers};
    let mut rig = Rig::new(config::Theme::Dark);
    rig.click_containing("Key 1: Ctrl + Z");
    rig.click("Record");
    rig.harness
        .key_press_modifiers(Modifiers::SHIFT | Modifiers::ALT, Key::K);
    rig.run();
    assert_eq!(
        rig.draft().binding("key1"),
        Action::key("shift+alt+k").as_ref()
    );
    rig.harness.get_by_label("Record");
}

#[test]
fn layers_change_only_their_own_actions() {
    let mut rig = Rig::new(config::Theme::Dark);
    rig.click_containing("Key 1: Ctrl + Z");
    rig.click("Brushes");
    rig.click("Same as normal");
    rig.click("Shift");
    let draft = rig.draft();
    assert_eq!(draft.binding("key1"), Action::key("ctrl+z").as_ref());
    assert_eq!(
        draft.layers["Brushes"].get("key1"),
        Action::key("ctrl+shift+z").as_ref()
    );
}

#[test]
fn deleting_a_layer_in_use_is_explained_and_blocks_saving() {
    let mut rig = Rig::new(config::Theme::Dark);
    rig.click("Brushes");
    rig.click("Delete layer");
    rig.harness
        .get_by_label_contains("Cannot save: keys.key2.name");
    rig.click("Save");
    assert_eq!(rig.requests(), []);
}

#[test]
fn locking_the_shape_fits_the_area_to_the_screen() {
    let mut rig = Rig::new(config::Theme::Dark);
    rig.app().page = Page::Mapping;
    rig.run();
    rig.click("All monitors");
    rig.click("Keep screen shape");
    let area = rig.draft().area;
    let shape = (area.w * 258.4) / (area.h * 161.5);
    assert!((shape - 3000.0 / 1920.0).abs() < 1e-6, "{area:?}");
}

#[test]
fn only_live_pages_ask_for_live_events() {
    let mut rig = Rig::new(config::Theme::Dark);
    let live = |rig: &Rig| -> Vec<bool> {
        let live = |task| {
            if let Task::Live(live) = task {
                Some(live)
            } else {
                None
            }
        };
        rig.tasks.try_iter().filter_map(live).collect()
    };
    assert!(live(&rig).is_empty());
    rig.app().page = Page::Pen;
    rig.run();
    assert_eq!(live(&rig), [true]);
    rig.app().page = Page::Mapping;
    rig.run();
    assert_eq!(live(&rig), [false]);
}

#[test]
fn the_app_works_without_a_driver() {
    let mut rig = Rig::disconnected();
    rig.run();
    rig.update(Update::Disconnected(
        "the Inkdeck service is not running".into(),
    ));
    rig.harness.get_by_label("The driver is not running");
    rig.click("Start the driver");
    assert!(
        rig.tasks
            .try_iter()
            .any(|task| matches!(task, Task::StartService))
    );
}

/// Makes every page show something: a stroke, pressed controls and raw reports.
fn use_tablet(rig: &mut Rig) {
    for id in ["key5", "pen_upper"] {
        rig.update(Update::Event(Event::Control {
            id: id.into(),
            pressed: true,
        }));
    }
    rig.update(Update::Event(Event::Strip { position: Some(5) }));
    rig.update(Update::Event(Event::ReportRate { per_second: 233 }));
    for i in 0..120 {
        let t = f64::from(i) / 120.0;
        let pressure = (t * std::f64::consts::PI).sin();
        let pen = PenEvent {
            x: 0.1 + 0.8 * t,
            y: 0.5 + 0.3 * (t * 12.0).sin(),
            raw_pressure: pressure.min(0.6),
            pressure,
            tilt_x: 12,
            tilt_y: -8,
            in_range: true,
            touching: true,
        };
        rig.updates.send(Update::Event(Event::Pen { pen })).unwrap();
        if i % 8 == 0 {
            let data = format!("08 81 e0 {i:02x} 2c 7e ff 0f 00 00 0c f8");
            rig.updates
                .send(Update::Event(Event::Raw { data }))
                .unwrap();
        }
    }
    rig.run();
}

#[test]
fn screenshots() {
    let Some(dir) = std::env::var_os("INKDECK_SCREENSHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (theme, name) in [
        (config::Theme::Dark, "dark"),
        (config::Theme::Light, "light"),
    ] {
        let mut rig = Rig::new(theme);
        use_tablet(&mut rig);
        assert_eq!(
            rig.harness.ctx.theme() == Theme::Dark,
            theme == config::Theme::Dark
        );
        let save = |rig: &mut Rig, page: &str| {
            let image = rig.harness.render().unwrap();
            image.save(dir.join(format!("{name}-{page}.png"))).unwrap();
        };
        for page in Page::ALL {
            rig.app().page = page;
            rig.run();
            save(&mut rig, &page.label().to_lowercase());
        }
        rig.app().page = Page::Tablet;
        for selected in ["key4", "strip", "media1"] {
            rig.app().tablet.selected = selected.into();
            rig.run();
            save(&mut rig, &format!("tablet-{selected}"));
        }
    }
}

#[test]
fn settings_wait_for_the_pen_to_lift_before_reaching_the_driver() {
    let mut rig = Rig::new(config::Theme::Dark);
    // As during a drag on a slider: the button is down while the draft changes.
    rig.harness.drag_at(eframe::egui::pos2(600.0, 700.0));
    rig.run();
    rig.app().model.editor.as_mut().unwrap().draft.pen.smoothing = 0.5;
    rig.run();
    assert_eq!(rig.requests(), []);
    rig.harness.drop_at(eframe::egui::pos2(600.0, 700.0));
    rig.run();
    assert!(matches!(
        rig.requests()[..],
        [Request::PreviewProfile { .. }]
    ));
}

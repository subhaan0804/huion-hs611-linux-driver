//! Connects the app's backend to the real driver code.
//!
//! The driver runs inside the test as a dry run. It never touches the tablet, uinput or the
//! desktop.

#![allow(clippy::unwrap_used, reason = "helpers in integration tests may panic")]

use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use inkdeck_core::config::Profile;
use inkdeck_core::device::DeviceDescription;
use inkdeck_daemon::control::{self, Control};
use inkdeck_daemon::device::{DeviceThread, Source};
use inkdeck_daemon::link::{self, Goal, Message, Sender, Shared};
use inkdeck_daemon::server::Server;
use inkdeck_daemon::store::Store;
use inkdeck_gui::backend::{Backend, Snapshot, Task, Update};
use inkdeck_hw::capture::Record;
use inkdeck_ipc::{DeviceStatus, Event, Request};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Driver {
    sender: Sender,
    thread: JoinHandle<()>,
}

impl Driver {
    /// Starts a driver that keeps replaying one pen report and a key press.
    fn start(dir: &Path) -> Self {
        let record = |ms, data: [u8; 12]| Record {
            at: Duration::from_millis(ms),
            interface: 0,
            data: data.to_vec(),
        };
        let records = vec![
            record(0, [8, 0x81, 0, 50, 0, 50, 0, 10, 0, 0, 0, 0]),
            record(10, [8, 0xe0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0]),
            record(20, [8, 0xe0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
        ];
        let device = DeviceDescription::hs611();
        let server = Server::bind(&dir.join("sock")).unwrap();
        let (store, problems) = Store::open(dir.join("config"), Arc::clone(&device)).unwrap();
        assert_eq!(problems, Vec::<String>::new());
        let (sender, receiver) = link::channel().unwrap();
        let profile = control::initial_profile(&store, &device).unwrap();
        let shared = Arc::new(Shared::new(profile).unwrap());
        let device_thread = DeviceThread {
            device: Arc::clone(&device),
            shared: Arc::clone(&shared),
            sender: sender.clone(),
            dry_run: true,
            stats: false,
        };
        let thread = thread::spawn(move || {
            let shared_by_control = Arc::clone(&shared);
            let mut control = Control::new(device, store, server, shared_by_control, None, true);
            let device_thread = device_thread
                .spawn(Source::Replay {
                    records,
                    repeat: true,
                })
                .unwrap();
            control.run(&receiver).unwrap();
            shared.set_goal(Goal::Stop);
            device_thread.join().unwrap();
        });
        Self { sender, thread }
    }

    fn stop(self) {
        self.sender.send(Message::Stop);
        self.thread.join().unwrap();
    }
}

/// Waits for an update that `check` accepts, skipping the others.
fn wait<T>(backend: &Backend, check: impl Fn(Update) -> Option<T>) -> T {
    let end = Instant::now() + TIMEOUT;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if let Some(found) = check(backend.updates.recv_timeout(left).unwrap()) {
            return found;
        }
    }
}

fn wait_for_snapshot(backend: &Backend, check: impl Fn(&Snapshot) -> bool) -> Box<Snapshot> {
    wait(backend, |update| match update {
        Update::Snapshot(snapshot) if check(&snapshot) => Some(snapshot),
        _ => None,
    })
}

fn is_pen(update: Update) -> Option<()> {
    matches!(update, Update::Event(Event::Pen { .. })).then_some(())
}

#[test]
fn the_backend_works_with_the_real_driver() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Backend::start(dir.path().join("sock"), || {});
    wait(&backend, |u| {
        matches!(u, Update::Disconnected(_)).then_some(())
    });

    // It connects by itself once the driver is there.
    let driver = Driver::start(dir.path());
    let replaying = |s: &Snapshot| s.state.device == DeviceStatus::Replaying;
    let snapshot = wait_for_snapshot(&backend, replaying);
    assert_eq!(snapshot.profiles["default"], Profile::starter());
    wait(&backend, |update| match update {
        Update::Event(Event::Control { id, pressed: true }) => {
            assert_eq!(id, "key1");
            Some(())
        }
        other => {
            assert!(is_pen(other).is_none(), "live events were not asked for");
            None
        }
    });

    // Changes show up in a new snapshot, and refusals as an error.
    let profile = Box::new(Profile::new("Krita"));
    backend.send(Task::Request(Request::SetProfile {
        id: "krita".into(),
        profile,
    }));
    wait_for_snapshot(&backend, |snapshot| snapshot.profiles.contains_key("krita"));
    backend.send(Task::Request(Request::ActivateProfile {
        id: "missing".into(),
    }));
    let error = wait(&backend, |update| match update {
        Update::Error(error) => Some(error),
        _ => None,
    });
    assert!(error.contains("missing"), "{error}");

    // Turning live events on replaces the event connection, which must not look like a loss.
    backend.send(Task::Live(true));
    for _ in 0..3 {
        wait(&backend, |update| {
            assert!(!matches!(update, Update::Disconnected(_)), "{update:?}");
            is_pen(update)
        });
    }

    // A restart of the driver is noticed, and live events come back with it.
    driver.stop();
    wait(&backend, |u| {
        matches!(u, Update::Disconnected(_)).then_some(())
    });
    let driver = Driver::start(dir.path());
    wait_for_snapshot(&backend, |snapshot| snapshot.profiles.contains_key("krita"));
    wait(&backend, is_pen);
    driver.stop();
}

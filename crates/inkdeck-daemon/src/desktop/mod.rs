//! Everything that talks to the desktop. All of it is optional: if a service is missing, the
//! feature that needs it is logged as unavailable, and the driver carries on.

mod kwin;
pub mod layout;
mod notify;
mod outputs;
mod sleep;
mod tray;

use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use inkdeck_ipc::ProfileEntry;
use tracing::info;
use zbus::blocking::Connection;

use crate::link::Sender;

/// What the tray icon shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrayState {
    pub visible: bool,
    pub connected: bool,
    pub profiles: Vec<ProfileEntry>,
    pub current: String,
}

enum Command {
    Notify(String),
    ConfigurePen(String),
    Tray(TrayState),
    Stop,
}

/// The connection to the desktop threads. Dropping it undoes their changes to the desktop.
pub struct Desktop {
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Desktop {
    pub fn start(sender: Sender) -> io::Result<Self> {
        // These two block in their libraries for good, so they simply end with the process.
        let outputs = sender.clone();
        thread::Builder::new()
            .name("outputs".into())
            .spawn(move || {
                if let Err(error) = outputs::watch(&outputs) {
                    info!("cannot list monitors, so the pen covers the whole desktop: {error:#}");
                }
            })?;
        let resumed = sender.clone();
        thread::Builder::new().name("sleep".into()).spawn(move || {
            if let Err(error) = sleep::watch(&resumed) {
                info!("cannot watch for the computer waking up: {error}");
            }
        })?;

        let (commands, queue) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("desktop".into())
            .spawn(move || {
                run(&sender, &queue);
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }

    pub fn notify(&self, text: String) {
        self.send(Command::Notify(text));
    }

    /// Prepares the compositor for a new virtual pen, given its kernel name.
    pub fn configure_pen(&self, name: String) {
        self.send(Command::ConfigurePen(name));
    }

    pub fn update_tray(&self, state: TrayState) {
        self.send(Command::Tray(state));
    }

    fn send(&self, command: Command) {
        // This only fails if the desktop thread has ended, and nothing depends on it.
        let _ = self.commands.send(command);
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(sender: &Sender, queue: &mpsc::Receiver<Command>) {
    let connection = match Connection::session() {
        Ok(connection) => connection,
        Err(error) => return info!("desktop features are unavailable: {error}"),
    };
    let focus = match kwin::FocusScript::load(&connection, sender.clone()) {
        Ok(script) => Some(script),
        Err(error) => {
            info!("profiles will not follow the focused app: {error:#}");
            None
        }
    };
    let mut notifier = notify::Notifier::default();
    let mut tray = tray::TrayIcon::new(sender.clone());
    while let Ok(command) = queue.recv() {
        match command {
            Command::Notify(text) => notifier.show(&connection, &text),
            // KWin can take a couple of seconds to see the pen, and notifications and the tray
            // should not wait for it.
            Command::ConfigurePen(name) => {
                let connection = connection.clone();
                let spawned = thread::Builder::new()
                    .name("kwin-pen".into())
                    .spawn(move || kwin::configure_pen(&connection, &name));
                if let Err(error) = spawned {
                    info!("cannot set up the pen in KWin: {error}");
                }
            }
            Command::Tray(state) => tray.update(state),
            Command::Stop => break,
        }
    }
    if let Some(focus) = focus {
        focus.unload(&connection);
    }
}

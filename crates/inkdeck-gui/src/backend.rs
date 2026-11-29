//! The connection to the driver. It runs on background threads, so it never delays drawing.

use std::collections::BTreeMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use inkdeck_core::config::{Profile, Settings};
use inkdeck_ipc::client::{Client, ClientError};
use inkdeck_ipc::{Event, OutputInfo, Request, Response, State};

const RETRY: Duration = Duration::from_secs(1);
const SERVICE: &str = "inkdeck.service";

/// Everything the app shows that is not live.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub state: State,
    pub profiles: BTreeMap<String, Profile>,
    pub settings: Settings,
    pub outputs: Vec<OutputInfo>,
}

#[derive(Debug)]
pub enum Task {
    /// Sends a request and then refreshes the snapshot.
    Request(Request),
    /// Sends a request that does not change the snapshot.
    Preview(Request),
    /// Turns pen and raw report events on or off.
    Live(bool),
    StartService,
    Refresh,
    /// An event connection ended. The number tells the current one from older ones.
    EventsEnded(u64),
}

#[derive(Debug)]
pub enum Update {
    Snapshot(Box<Snapshot>),
    Disconnected(String),
    Event(Event),
    Error(String),
}

/// The app's end of the connection.
pub struct Backend {
    pub tasks: Sender<Task>,
    pub updates: Receiver<Update>,
}

impl Backend {
    /// Starts connecting. `wake` is called after each update so that the app draws again.
    pub fn start(socket: PathBuf, wake: impl Fn() + Clone + Send + 'static) -> Self {
        let (tasks, queue) = mpsc::channel();
        let (sender, updates) = mpsc::channel();
        let worker = Worker {
            socket,
            tasks: tasks.clone(),
            updates: Updates { sender, wake },
            live: false,
            connection: 0,
        };
        thread::spawn(move || worker.run(&queue));
        Self { tasks, updates }
    }

    pub fn send(&self, task: Task) {
        // This only fails if the worker has crashed, and then the app shows its last state.
        let _ = self.tasks.send(task);
    }
}

#[derive(Clone)]
struct Updates<W> {
    sender: Sender<Update>,
    wake: W,
}

impl<W: Fn()> Updates<W> {
    /// Returns false once the app has closed.
    fn send(&self, update: Update) -> bool {
        let sent = self.sender.send(update).is_ok();
        (self.wake)();
        sent
    }
}

struct Worker<W> {
    socket: PathBuf,
    /// For the event threads.
    tasks: Sender<Task>,
    updates: Updates<W>,
    live: bool,
    /// Number of the current event connection.
    connection: u64,
}

impl<W: Fn() + Clone + Send + 'static> Worker<W> {
    fn run(mut self, queue: &Receiver<Task>) {
        loop {
            let result = self.session(queue);
            let reason = match result {
                Ok(()) => return,
                Err(error) => error.to_string(),
            };
            if !self.updates.send(Update::Disconnected(reason)) || !self.wait_to_retry(queue) {
                return;
            }
        }
    }

    /// Returns false once the app has closed.
    fn wait_to_retry(&mut self, queue: &Receiver<Task>) -> bool {
        match queue.recv_timeout(RETRY) {
            Ok(Task::StartService) => self.start_service(),
            Ok(Task::Live(live)) => self.live = live,
            // Anything else needs a connection. The app does not offer it without one.
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
        true
    }

    /// Runs until the connection is lost, or returns `Ok` once the app has closed.
    fn session(&mut self, queue: &Receiver<Task>) -> Result<(), ClientError> {
        let mut client = Client::connect(&self.socket)?;
        // Events come first, so that a change during the first refresh is not missed.
        let mut events = self.listen()?;
        self.updates
            .send(Update::Snapshot(Box::new(snapshot(&mut client)?)));
        while let Ok(task) = queue.recv() {
            let refresh = match task {
                Task::Request(request) => {
                    self.check(client.request(request))?;
                    true
                }
                Task::Preview(request) => {
                    self.check(client.request(request))?;
                    false
                }
                Task::Live(live) => {
                    if self.live != live {
                        self.live = live;
                        events = self.listen()?;
                    }
                    false
                }
                Task::StartService => false,
                Task::Refresh => true,
                Task::EventsEnded(connection) if connection == self.connection => {
                    return Err(ClientError::Io(std::io::ErrorKind::UnexpectedEof.into()));
                }
                Task::EventsEnded(_) => false,
            };
            if refresh {
                let snapshot = snapshot(&mut client)?;
                if !self.updates.send(Update::Snapshot(Box::new(snapshot))) {
                    break;
                }
            }
        }
        drop(events);
        Ok(())
    }

    /// Shows a refusal to the user, and passes on errors that end the connection.
    fn check(&self, result: Result<Response, ClientError>) -> Result<(), ClientError> {
        match result {
            Err(ClientError::Refused(message)) => {
                self.updates.send(Update::Error(message));
                Ok(())
            }
            result => result.map(drop),
        }
    }

    /// Opens an event connection, which ends when the returned guard is dropped.
    fn listen(&mut self) -> Result<CloseOnDrop, ClientError> {
        let events = Client::connect(&self.socket)?.subscribe(self.live)?;
        let guard = CloseOnDrop(events.handle()?);
        self.connection += 1;
        let connection = self.connection;
        let (tasks, updates) = (self.tasks.clone(), self.updates.clone());
        thread::spawn(move || {
            for event in events {
                let changes_snapshot = matches!(
                    event,
                    Event::Device { .. }
                        | Event::ProfileChanged { .. }
                        | Event::ProfilesChanged
                        | Event::SettingsChanged
                        | Event::OutputsChanged
                );
                if changes_snapshot {
                    let _ = tasks.send(Task::Refresh);
                } else if !updates.send(Update::Event(event)) {
                    break;
                }
            }
            let _ = tasks.send(Task::EventsEnded(connection));
        });
        Ok(guard)
    }

    fn start_service(&self) {
        let output = Command::new("systemctl")
            .args(["--user", "start", SERVICE])
            .output();
        let error = match output {
            Ok(output) if output.status.success() => return,
            Ok(output) => String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            Err(error) => error.to_string(),
        };
        self.updates
            .send(Update::Error(format!("Cannot start the service: {error}")));
    }
}

/// Closes a connection that another thread is reading.
struct CloseOnDrop(UnixStream);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

fn snapshot(client: &mut Client) -> Result<Snapshot, ClientError> {
    let unexpected = |response| ClientError::Protocol(format!("{response:?}"));
    let state = match client.request(Request::GetState)? {
        Response::State { state } => state,
        other => return Err(unexpected(other)),
    };
    let settings = match client.request(Request::GetSettings)? {
        Response::Settings { settings } => settings,
        other => return Err(unexpected(other)),
    };
    let outputs = match client.request(Request::ListOutputs)? {
        Response::Outputs { outputs } => outputs,
        other => return Err(unexpected(other)),
    };
    let entries = match client.request(Request::ListProfiles)? {
        Response::Profiles { profiles } => profiles,
        other => return Err(unexpected(other)),
    };
    let mut profiles = BTreeMap::new();
    for entry in entries {
        match client.request(Request::GetProfile {
            id: entry.id.clone(),
        }) {
            Ok(Response::Profile { profile }) => {
                profiles.insert(entry.id, *profile);
            }
            Ok(other) => return Err(unexpected(other)),
            // It was deleted just now, so another refresh is already on its way.
            Err(ClientError::Refused(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Snapshot {
        state,
        profiles,
        settings,
        outputs,
    })
}

/// Where to find the driver: the given socket or the standard one.
pub fn socket_or_default(socket: Option<PathBuf>) -> PathBuf {
    // Outside a login session there is no driver. Connecting to this path fails, and the app
    // then says so.
    socket
        .or_else(inkdeck_ipc::socket_path)
        .unwrap_or_else(|| Path::new("/run/user/inkdeck.sock").to_owned())
}

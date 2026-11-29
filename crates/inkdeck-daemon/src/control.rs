//! The control thread: owns the configuration and makes every decision that is not about a
//! single report.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use inkdeck_core::config::{Mapping, Profile};
use inkdeck_core::device::{DeviceDescription, Limits};
use inkdeck_core::geometry::Rect;
use inkdeck_core::output::{Notice, Request as Action};
use inkdeck_core::profile::CompiledProfile;
use inkdeck_ipc::{
    DeviceStatus, Event, OutputInfo, ProfileEntry, ReplyResult, Request, Response, State,
};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;
use std::os::unix::process::CommandExt;
use tracing::{debug, info, warn};

use crate::desktop::{Desktop, TrayState, layout};
use crate::device::to_timespec;
use crate::link::{Goal, Message, Receiver, Shared};
use crate::selection::{self, Selection};
use crate::server::{ClientId, Incoming, Server};
use crate::store::{Reload, Store};

/// Editors write files in several steps, so wait for them to finish before reloading.
const RELOAD_DELAY: Duration = Duration::from_millis(100);
const MAX_SEEN_APPS: usize = 200;

pub struct Control {
    device: Arc<DeviceDescription>,
    store: Store,
    server: Server,
    shared: Arc<Shared>,
    desktop: Option<Desktop>,
    selection: Selection,
    /// A profile that a client is trying out.
    preview: Option<(ClientId, Profile)>,
    /// The monitor chosen with the "next monitor" action, until the profile changes.
    monitor: Option<String>,
    outputs: Vec<OutputInfo>,
    limits: Limits,
    status: DeviceStatus,
    seen_apps: BTreeSet<String>,
    current: String,
    tray: TrayState,
    /// Never start programs.
    dry_run: bool,
}

/// Compiles the first profile, so that the device thread always has one.
pub fn initial_profile(store: &Store, device: &DeviceDescription) -> Result<Arc<CompiledProfile>> {
    let exists = |id: &str| store.profile(id).is_some();
    let selection = Selection::default();
    let chosen = selection
        .current(store.settings(), exists)
        .and_then(|id| store.profile(id));
    let profile = chosen
        .or_else(|| store.profiles().next().map(|(_, profile)| profile))
        .context("there are no profiles")?;
    let compiled = CompiledProfile::compile(profile, device, device.limits, Rect::UNIT)?;
    Ok(Arc::new(compiled))
}

impl Control {
    pub fn new(
        device: Arc<DeviceDescription>,
        store: Store,
        server: Server,
        shared: Arc<Shared>,
        desktop: Option<Desktop>,
        dry_run: bool,
    ) -> Self {
        let limits = device.limits;
        let mut control = Self {
            device,
            store,
            server,
            shared,
            desktop,
            selection: Selection::default(),
            preview: None,
            monitor: None,
            outputs: Vec::new(),
            limits,
            status: DeviceStatus::default(),
            seen_apps: BTreeSet::new(),
            current: String::new(),
            tray: TrayState::default(),
            dry_run,
        };
        control.current = control.choose_current();
        control.apply();
        control
    }

    /// Runs until told to stop. Fails if the device thread ends unexpectedly.
    pub fn run(&mut self, receiver: &Receiver) -> Result<()> {
        let watcher = match self.store.watch() {
            Ok(watcher) => Some(watcher),
            Err(error) => {
                warn!("changes to the config files need a restart: {error}");
                None
            }
        };
        let mut reload_at: Option<Instant> = None;
        loop {
            let ready: Vec<PollFlags> = {
                let mut fds = vec![PollFd::new(&receiver.waker, PollFlags::IN)];
                fds.extend(self.server.poll_fds());
                fds.extend(watcher.as_ref().map(|w| PollFd::new(w, PollFlags::IN)));
                let timeout = reload_at.map(|at| at.saturating_duration_since(Instant::now()));
                match poll(&mut fds, timeout.map(to_timespec).as_ref()) {
                    Ok(_) => {}
                    Err(Errno::INTR) => continue,
                    Err(error) => return Err(error).context("cannot wait for events"),
                }
                fds.iter().map(PollFd::revents).collect()
            };
            receiver.waker.clear();

            // Must match the order above: waker, server, watcher.
            let (server, watched) =
                ready[1..].split_at(ready.len() - 1 - usize::from(watcher.is_some()));
            if let Some(watcher) = &watcher
                && watched.iter().any(|flags| !flags.is_empty())
            {
                watcher.clear();
                reload_at = Some(Instant::now() + RELOAD_DELAY);
            }
            let incoming = self.server.service(server);
            incoming
                .into_iter()
                .for_each(|incoming| self.handle_incoming(incoming));

            while let Ok(message) = receiver.queue.try_recv() {
                match message {
                    Message::Stop => return Ok(()),
                    Message::DeviceThreadEnded if self.shared.goal() != Goal::Stop => {
                        bail!("the device thread ended unexpectedly");
                    }
                    message => self.handle_message(message),
                }
            }
            if reload_at.is_some_and(|at| at <= Instant::now()) {
                reload_at = None;
                let reload = self.store.reload();
                self.after_reload(reload);
            }
            let closed = self.server.remove_closed();
            closed
                .into_iter()
                .for_each(|incoming| self.handle_incoming(incoming));
            self.shared.set_interest(self.server.interest());
            self.update_tray();
        }
    }

    fn handle_message(&mut self, message: Message) {
        match message {
            Message::DeviceStatus(status) => {
                if status != self.status {
                    match &status {
                        DeviceStatus::Failed { message } => warn!("{message}"),
                        status => info!("tablet: {status:?}"),
                    }
                    self.status = status.clone();
                    self.server.broadcast(Event::Device { device: status });
                }
            }
            Message::Limits(limits) => {
                if limits != self.limits {
                    self.limits = limits;
                    self.apply();
                }
            }
            Message::PenCreated(name) => {
                if let Some(desktop) = &self.desktop {
                    desktop.configure_pen(name);
                }
            }
            Message::Outputs(outputs) => {
                debug!(?outputs, "monitors changed");
                self.outputs = outputs;
                self.apply();
                self.server.broadcast(Event::OutputsChanged);
            }
            Message::FocusChanged(app_id) => {
                if !app_id.is_empty() && self.seen_apps.len() < MAX_SEEN_APPS {
                    self.seen_apps.insert(app_id.clone());
                }
                self.selection.focus(app_id);
                self.update_current();
            }
            Message::Resumed => {
                if self.shared.goal() == Goal::Run {
                    info!("the computer woke up, so setting the tablet up again");
                    self.shared.restart_session();
                }
            }
            Message::Action(action) => self.handle_action(action),
            Message::Event(event) => self.server.broadcast(event),
            // `run` handles these.
            Message::Stop | Message::DeviceThreadEnded => {}
        }
    }

    // --- Actions ------------------------------------------------------------------------------

    fn handle_action(&mut self, action: Action) {
        match action {
            Action::Run(argv) => self.start(&argv),
            Action::OpenSettings => self.start(&["inkdeck".to_owned()]),
            Action::SwitchProfile(target) => self.switch_profile(&target),
            Action::NextMonitor => self.next_monitor(),
            Action::Notify(notice) => self.notify(describe(&notice)),
        }
    }

    fn switch_profile(&mut self, target: &str) {
        let ids: Vec<&str> = self.store.profiles().map(|(id, _)| id).collect();
        let Some(id) = selection::resolve(target, &self.current, &ids).map(str::to_owned) else {
            return self.warn(format!("There is no profile `{target}`"));
        };
        if let Err(error) = self.activate(&id) {
            self.warn(format!("{error:#}"));
        }
    }

    fn activate(&mut self, id: &str) -> Result<()> {
        if self.store.profile(id).is_none() {
            bail!("there is no profile `{id}`");
        }
        let mut settings = self.store.settings().clone();
        let store = &self.store;
        let save = self
            .selection
            .choose(id, &mut settings, |id| store.profile(id).is_some());
        // The switch still happens if saving fails. It just will not survive a restart.
        let saved = if save {
            self.store.save_settings(settings.clone())
        } else {
            Ok(())
        };
        if save && saved.is_ok() {
            self.server.broadcast(Event::SettingsChanged);
        }
        self.preview = None;
        self.update_current();
        self.apply();
        saved
    }

    fn next_monitor(&mut self) {
        match layout::next_monitor(&self.mapping(), &self.outputs) {
            Some(monitor) => {
                self.notify(format!("Pen mapped to {monitor}"));
                self.monitor = Some(monitor);
                self.apply();
            }
            None => self.warn("The monitors are not known, so the pen cannot switch".into()),
        }
    }

    fn start(&self, argv: &[String]) {
        let Some((program, arguments)) = argv.split_first() else {
            return;
        };
        if self.dry_run {
            return info!("dry run, so not starting {program}");
        }
        // A process group of its own keeps the program apart from signals meant for the daemon.
        let child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        match child {
            // Waiting for the program keeps it from becoming a zombie when it ends.
            Ok(mut child) => {
                thread::spawn(move || child.wait());
            }
            Err(error) => {
                warn!("cannot start `{program}`: {error}");
                self.notify(format!("Cannot start {program}"));
            }
        }
    }

    fn notify(&self, text: String) {
        if let Some(desktop) = self
            .desktop
            .as_ref()
            .filter(|_| self.store.settings().notifications)
        {
            desktop.notify(text);
        }
    }

    fn warn(&mut self, message: String) {
        warn!("{message}");
        self.notify(message.clone());
        self.server.broadcast(Event::Warning { message });
    }

    // --- Profiles -----------------------------------------------------------------------------

    fn choose_current(&self) -> String {
        let exists = |id: &str| self.store.profile(id).is_some();
        let chosen = self.selection.current(self.store.settings(), exists);
        let first = || self.store.profiles().next().map(|(id, _)| id);
        chosen.or_else(first).unwrap_or_default().to_owned()
    }

    /// Works out the current profile again, after anything that can change it.
    fn update_current(&mut self) {
        let id = self.choose_current();
        if id == self.current {
            return;
        }
        info!("using profile `{id}`");
        self.current = id.clone();
        self.monitor = None;
        self.apply();
        if let Some(profile) = self.store.profile(&id) {
            self.notify(format!("Profile: {}", profile.name));
        }
        self.server.broadcast(Event::ProfileChanged { id });
    }

    fn profile(&self) -> Option<&Profile> {
        let preview = self.preview.as_ref().map(|(_, profile)| profile);
        preview.or_else(|| self.store.profile(&self.current))
    }

    fn mapping(&self) -> Mapping {
        match &self.monitor {
            Some(monitor) => Mapping::Monitor {
                monitor: monitor.clone(),
            },
            None => self
                .profile()
                .map(|profile| profile.mapping.clone())
                .unwrap_or_default(),
        }
    }

    /// Gives the device thread the current profile.
    fn apply(&mut self) {
        let Some(profile) = self.profile() else {
            return;
        };
        let mapping = self.mapping();
        let target = layout::target(&mapping, &self.outputs).unwrap_or_else(|| {
            // Normal while starting up, before the monitors are known.
            if !self.outputs.is_empty() {
                warn!(
                    ?mapping,
                    "that monitor is not connected, so using the whole desktop"
                );
            }
            Rect::UNIT
        });
        match CompiledProfile::compile(profile, &self.device, self.limits, target) {
            Ok(compiled) => self.shared.set_profile(Arc::new(compiled)),
            // Profiles are validated before they get here, so this is a bug.
            Err(error) => warn!("cannot use the profile: {error}"),
        }
    }

    fn after_reload(&mut self, reload: Reload) {
        for problem in reload.problems {
            self.warn(format!("Keeping the previous settings. {problem}"));
        }
        if reload.settings_changed {
            self.server.broadcast(Event::SettingsChanged);
        }
        if reload.profiles_changed {
            self.server.broadcast(Event::ProfilesChanged);
        }
        if reload.settings_changed || reload.profiles_changed {
            self.config_changed();
        }
    }

    fn config_changed(&mut self) {
        self.update_current();
        self.apply();
        self.server.broadcast(Event::ProfileChanged {
            id: self.current.clone(),
        });
    }

    fn profile_entries(&self) -> Vec<ProfileEntry> {
        let entry = |(id, profile): (&str, &Profile)| ProfileEntry {
            id: id.to_owned(),
            name: profile.name.clone(),
        };
        self.store.profiles().map(entry).collect()
    }

    fn update_tray(&mut self) {
        let Some(desktop) = &self.desktop else { return };
        let state = TrayState {
            visible: self.store.settings().tray,
            connected: matches!(self.status, DeviceStatus::Connected { .. }),
            profiles: self.profile_entries(),
            current: self.current.clone(),
        };
        if state != self.tray {
            desktop.update_tray(state.clone());
            self.tray = state;
        }
    }

    // --- Clients ------------------------------------------------------------------------------

    fn handle_incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Request {
                client,
                id,
                request,
            } => {
                let result = match self.handle_request(client, request) {
                    Ok(response) => ReplyResult::Ok(response),
                    Err(error) => ReplyResult::Error(format!("{error:#}")),
                };
                self.server.reply(client, id, result);
            }
            Incoming::Gone(client) => self.end_preview(client),
        }
    }

    fn handle_request(&mut self, client: ClientId, request: Request) -> Result<Response> {
        match request {
            Request::GetState => {
                return Ok(Response::State {
                    state: State {
                        device: self.status.clone(),
                        current_profile: self.current.clone(),
                        focused_app: self.selection.focused().map(str::to_owned),
                        seen_apps: self.seen_apps.iter().cloned().collect(),
                    },
                });
            }
            Request::ListProfiles => {
                return Ok(Response::Profiles {
                    profiles: self.profile_entries(),
                });
            }
            Request::GetProfile { id } => {
                let profile = self.store.profile(&id);
                let profile = profile.with_context(|| format!("there is no profile `{id}`"))?;
                return Ok(Response::Profile {
                    profile: Box::new(profile.clone()),
                });
            }
            Request::GetSettings => {
                return Ok(Response::Settings {
                    settings: self.store.settings().clone(),
                });
            }
            Request::ListOutputs => {
                return Ok(Response::Outputs {
                    outputs: self.outputs.clone(),
                });
            }
            Request::SetProfile { id, profile } => {
                self.store.save_profile(&id, *profile)?;
                self.preview = None;
                self.server.broadcast(Event::ProfilesChanged);
                self.config_changed();
            }
            Request::DeleteProfile { id } => {
                self.store.delete_profile(&id)?;
                self.server.broadcast(Event::ProfilesChanged);
                self.config_changed();
            }
            Request::PreviewProfile { profile } => {
                profile.validate(&self.device)?;
                self.preview = Some((client, *profile));
                self.monitor = None;
                self.apply();
            }
            Request::EndPreview => self.end_preview(client),
            Request::ActivateProfile { id } => self.activate(&id)?,
            Request::SetSettings { settings } => {
                if self.store.profile(&settings.active_profile).is_none() {
                    bail!("there is no profile `{}`", settings.active_profile);
                }
                self.store.save_settings(settings)?;
                self.server.broadcast(Event::SettingsChanged);
                self.update_current();
            }
            Request::ReleaseDevice => self.shared.set_goal(Goal::Release),
            Request::ReconnectDevice => self.shared.restart_session(),
            // The server answers these itself.
            Request::Hello { .. } | Request::Subscribe { .. } => {}
        }
        Ok(Response::Done)
    }

    fn end_preview(&mut self, client: ClientId) {
        if self
            .preview
            .as_ref()
            .is_some_and(|(owner, _)| *owner == client)
        {
            self.preview = None;
            self.apply();
        }
    }
}

fn describe(notice: &Notice) -> String {
    let state = |on: &bool| if *on { "on" } else { "off" };
    match notice {
        Notice::StripMode(name) => format!("Touch strip: {name}"),
        Notice::Precision(on) => format!("Precision mode {}", state(on)),
        Notice::Relative(on) => format!("Mouse mode {}", state(on)),
        Notice::Eraser(on) => format!("Eraser {}", state(on)),
        Notice::Layer { name, active } => format!("Layer {name} {}", state(active)),
    }
}

/// `$XDG_CONFIG_HOME/inkdeck`, or `~/.config/inkdeck`.
pub fn default_config_dir() -> Result<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_CONFIG_HOME")
        .or_else(|| Some(absolute("HOME")?.join(".config")))
        .map(|dir| dir.join("inkdeck"))
        .context("neither XDG_CONFIG_HOME nor HOME is set")
}

//! The device thread: waits for the tablet, reads it and writes to the virtual devices.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use inkdeck_core::device::{DeviceDescription, Limits};
use inkdeck_core::driver::{Driver, OUTPUT_CAPACITY};
use inkdeck_core::output::Output;
use inkdeck_hw::capture::Record;
use inkdeck_hw::nodes::{self, InterfaceNode};
use inkdeck_hw::usb::{Tablet, VendorMode};
use inkdeck_ipc::DeviceStatus;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::OFlags;
use rustix::io::Errno;
use tracing::{info, warn};

use crate::link::{Goal, Message, Sender, Shared};
#[cfg(feature = "pen-diagnostics")]
use crate::penwatch::PenWatch;
use crate::stats::Stats;
use crate::telemetry::Telemetry;
use crate::uinput::{LogSink, Sink, UinputSink};

/// How long to wait before trying again after a failure. Permissions, for example, can be
/// fixed without a udev event that would tell us.
const RETRY: Duration = Duration::from_secs(2);
/// Covers the moment after a reset when the tablet's nodes are gone.
const SETTLE: Duration = Duration::from_millis(500);
const MAX_REPORT_LEN: usize = 64;
/// Reports handled before checking for other work.
const MAX_BURST: usize = 32;

pub enum Source {
    Tablet,
    /// Plays back a capture. The tablet is never touched.
    Replay {
        records: Vec<Record>,
        repeat: bool,
    },
}

pub struct DeviceThread {
    pub device: Arc<DeviceDescription>,
    pub shared: Arc<Shared>,
    pub sender: Sender,
    /// Log the output instead of creating virtual devices.
    pub dry_run: bool,
    /// Measure how long reports take, and log it.
    pub stats: bool,
}

impl DeviceThread {
    pub fn spawn(self, source: Source) -> io::Result<JoinHandle<()>> {
        thread::Builder::new().name("device".into()).spawn(move || {
            let _ended = NotifyEnd(self.sender.clone());
            match source {
                Source::Tablet => self.run_tablet(),
                Source::Replay { records, repeat } => self.run_replay(&records, repeat),
            }
        })
    }

    fn status(&self, status: DeviceStatus) {
        self.sender.send(Message::DeviceStatus(status));
    }

    fn pump(&self, limits: Limits) -> Result<Pump> {
        let mut sink: Box<dyn Sink> = if self.dry_run {
            Box::new(LogSink)
        } else {
            Box::new(UinputSink::create(&self.device, limits)?)
        };
        if let Some(name) = sink.pen_name() {
            self.sender.send(Message::PenCreated(name));
        }
        let (device, shared) = (Arc::clone(&self.device), Arc::clone(&self.shared));
        Ok(Pump {
            driver: Driver::new(Arc::clone(&device), shared.profile.load_full()),
            #[cfg(feature = "pen-diagnostics")]
            watch: PenWatch::new(&device, limits),
            #[cfg(feature = "pen-diagnostics")]
            notes: Vec::new(),
            telemetry: Telemetry::new(device, Arc::clone(&shared), self.sender.clone()),
            sender: self.sender.clone(),
            out: Vec::with_capacity(OUTPUT_CAPACITY),
            start: Instant::now(),
            stats: self.stats.then(Stats::default),
            last_stats_log: Instant::now(),
            shared,
            sink,
        })
    }

    fn run_tablet(&self) {
        // Listening starts before the first search, so a tablet plugged in meanwhile is seen.
        let monitor = match watch_hidraw() {
            Ok(monitor) => Some(monitor),
            Err(error) => {
                warn!("cannot watch for the tablet, so checking for it regularly: {error}");
                None
            }
        };
        loop {
            self.shared.device_waker.clear();
            let retry = match self.shared.goal() {
                Goal::Stop => return,
                Goal::Release => {
                    self.status(DeviceStatus::Released);
                    None
                }
                Goal::Run => self.run_once(),
            };
            let retry = if monitor.is_none() {
                retry.or(Some(RETRY))
            } else {
                retry
            };
            self.wait(monitor.as_ref(), retry);
        }
    }

    /// Uses the tablet for as long as possible. Returns when to try again, or `None` to wait
    /// until something changes.
    fn run_once(&self) -> Option<Duration> {
        match self.session() {
            Ok(Some(())) => {
                self.status(DeviceStatus::Disconnected);
                Some(SETTLE)
            }
            Ok(None) => {
                self.status(DeviceStatus::Disconnected);
                None
            }
            Err(error) => {
                self.status(DeviceStatus::Failed {
                    message: format!("{error:#}"),
                });
                Some(RETRY)
            }
        }
    }

    fn wait(&self, monitor: Option<&udev::MonitorSocket>, timeout: Option<Duration>) {
        let mut fds = vec![PollFd::new(&self.shared.device_waker, PollFlags::IN)];
        fds.extend(monitor.map(|monitor| PollFd::new(monitor, PollFlags::IN)));
        // After an error or an interruption, the caller simply looks again.
        let _ = poll(&mut fds, timeout.map(to_timespec).as_ref());
        if let Some(monitor) = monitor {
            monitor.iter().for_each(drop);
        }
    }

    /// Returns `None` if there is no tablet, and `Some` once the session has ended.
    fn session(&self) -> Result<Option<()>> {
        let session = self.shared.session();
        let nodes = nodes::find(&self.device.usb).context("cannot read sysfs")?;
        if nodes.is_empty() {
            return Ok(None);
        }
        // Everything that can fail without changing the tablet's mode comes first.
        let vendor = find_interface(&nodes, self.device.usb.vendor_interface)?;
        check_kernel_driver(vendor)?;
        let hidraw = open_hidraw(vendor)?;
        let mut aux = self.open_aux(&nodes)?;
        let tablet = Tablet::open(&self.device.usb)?;
        let firmware = tablet.firmware_id()?;
        // Huion uses the same USB ID for many models, and their reports differ.
        let expected = &self.device.usb.firmware_prefix;
        if !firmware.starts_with(expected) {
            bail!("this tablet's firmware is `{firmware}`, but `{expected}…` was expected");
        }

        let mode = tablet.enter_vendor_mode()?;
        let limits = self.limits(&mode);
        info!(%firmware, ?limits, "tablet ready");
        self.sender.send(Message::Limits(limits));
        let mut pump = self.pump(limits)?;
        self.status(DeviceStatus::Connected { firmware });

        let result = self.read_reports(&mut pump, session, &hidraw, &mut aux);
        let released = pump.disconnect();
        drop(pump);
        // The reset makes the kernel rebind the tablet, so nothing of ours may hold it open.
        drop(hidraw);
        drop(aux);
        if let Err(error) = mode.restore() {
            // Expected after an unplug.
            info!("{error:#}");
        }
        if let Err(error) = result {
            info!("the tablet stopped responding: {error}");
        }
        released.context("cannot release the virtual devices")?;
        Ok(Some(()))
    }

    fn limits(&self, mode: &VendorMode) -> Limits {
        let expected = self.device.limits;
        match mode.params() {
            Ok(params) => {
                let found = Limits {
                    max_x: params.max_x,
                    max_y: params.max_y,
                    max_pressure: params.max_pressure,
                    ..expected
                };
                if found != expected {
                    warn!(
                        ?found,
                        ?expected,
                        "the tablet's limits differ from its description"
                    );
                }
                found
            }
            Err(error) => {
                warn!("using the limits from the description: {error:#}");
                expected
            }
        }
    }

    /// Opens the auxiliary interface and takes sole control of it, so that the compositor does
    /// not act on the same keys. Does nothing unless a control needs it.
    fn open_aux(&self, nodes: &[InterfaceNode]) -> Result<Vec<evdev::Device>> {
        if !self.device.needs_aux_interface() {
            return Ok(Vec::new());
        }
        let node = find_interface(nodes, self.device.usb.aux_interface)?;
        let open = |path| -> io::Result<evdev::Device> {
            let mut device = evdev::Device::open(path)?;
            device.set_nonblocking(true)?;
            device.grab()?;
            Ok(device)
        };
        let devices = node
            .events
            .iter()
            .map(|path| open(path).with_context(|| format!("cannot take over {}", path.display())));
        devices.collect()
    }

    /// Runs until the tablet is gone or the control thread wants something else.
    fn read_reports(
        &self,
        pump: &mut Pump,
        session: u32,
        hidraw: &File,
        aux: &mut [evdev::Device],
    ) -> io::Result<()> {
        let mut buffer = [0; MAX_REPORT_LEN];
        let mut aux_events = Vec::new();
        // Duplicates leave `aux` free to be read while these are in the poll set, so the set
        // only has to be built once.
        let aux_fds: Vec<OwnedFd> = aux
            .iter()
            .map(|device| device.as_fd().try_clone_to_owned())
            .collect::<Result<_, _>>()?;
        let mut fds = vec![
            PollFd::new(hidraw, PollFlags::IN),
            PollFd::new(&self.shared.device_waker, PollFlags::IN),
        ];
        fds.extend(aux_fds.iter().map(|fd| PollFd::new(fd, PollFlags::IN)));
        loop {
            wait_readable(&mut fds, pump.timeout())?;
            if is_ready(&fds[1]) {
                self.shared.device_waker.clear();
                if self.shared.goal() != Goal::Run || self.shared.session() != session {
                    return Ok(());
                }
            }
            pump.update_profile()?;
            if is_ready(&fds[0]) {
                for _ in 0..MAX_BURST {
                    match rustix::io::read(hidraw, &mut buffer) {
                        Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                        Ok(length) => pump.report(&buffer[..length])?,
                        Err(Errno::AGAIN) => break,
                        Err(Errno::INTR) => {}
                        Err(error) => return Err(error.into()),
                    }
                }
            }
            for (device, fd) in aux.iter_mut().zip(&fds[2..]) {
                if is_ready(fd) {
                    let keys = match device.fetch_events() {
                        Ok(keys) => keys,
                        // Nothing to read after all, or a signal came first. Poll will say
                        // when there is more.
                        Err(error)
                            if matches!(
                                error.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                            ) =>
                        {
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    aux_events.extend(
                        keys.filter(|event| event.event_type() == evdev::EventType::KEY)
                            .map(|event| (event.code(), event.value())),
                    );
                }
            }
            for (code, value) in aux_events.drain(..) {
                pump.aux_key(code, value)?;
            }
            pump.tick()?;
        }
    }

    fn run_replay(&self, records: &[Record], repeat: bool) {
        self.status(DeviceStatus::Replaying);
        self.sender.send(Message::Limits(self.device.limits));
        let result = self.pump(self.device.limits).and_then(|mut pump| {
            loop {
                let finished = self.replay(&mut pump, records)?;
                pump.disconnect()?;
                if !finished || !repeat {
                    return Ok(());
                }
            }
        });
        if let Err(error) = result {
            warn!("the replay failed: {error:#}");
        }
        self.sender.send(Message::Stop);
    }

    /// Plays every report at its recorded time. Returns false if it was told to stop.
    fn replay(&self, pump: &mut Pump, records: &[Record]) -> Result<bool> {
        let start = pump.now();
        let mut fds = [PollFd::new(&self.shared.device_waker, PollFlags::IN)];
        let mut pending = records
            .iter()
            .filter(|record| record.interface == self.device.usb.vendor_interface)
            .peekable();
        loop {
            let now = pump.now();
            let next = pending.peek().map(|record| start + record.at);
            // A short pause at the end lets gestures and macros finish. It also keeps an empty
            // capture from spinning when it repeats.
            let end = start + records.last().map_or(Duration::ZERO, |r| r.at) + SETTLE;
            if next.is_none() && now >= end {
                return Ok(true);
            }
            let wait = next.unwrap_or(end).saturating_sub(now);
            let timeout = pump.timeout().map_or(wait, |timeout| timeout.min(wait));
            wait_readable(&mut fds, Some(timeout))?;
            self.shared.device_waker.clear();
            if self.shared.goal() == Goal::Stop {
                return Ok(false);
            }
            pump.update_profile()?;
            let now = pump.now();
            if let Some(record) = pending.next_if(|record| start + record.at <= now) {
                pump.record_lateness(now - (start + record.at));
                pump.report(&record.data)?;
            }
            pump.tick()?;
        }
    }
}

/// Moves reports from the core driver to the virtual devices.
struct Pump {
    driver: Driver,
    /// Notices strokes that break while writing. A development aid: it logs every stroke.
    #[cfg(feature = "pen-diagnostics")]
    watch: PenWatch,
    #[cfg(feature = "pen-diagnostics")]
    notes: Vec<String>,
    telemetry: Telemetry,
    sink: Box<dyn Sink>,
    shared: Arc<Shared>,
    sender: Sender,
    /// Reused for every report, so that drawing does not allocate.
    out: Vec<Output>,
    start: Instant,
    stats: Option<Stats>,
    last_stats_log: Instant,
}

impl Pump {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    /// Time until the driver has something to do.
    fn timeout(&self) -> Option<Duration> {
        self.driver
            .next_deadline()
            .map(|deadline| deadline.saturating_sub(self.now()))
    }

    fn report(&mut self, data: &[u8]) -> io::Result<()> {
        let began = self.stats.is_some().then(Instant::now);
        let now = self.now();
        let report = self.driver.handle_raw(data, now, &mut self.out);
        let handled = self.stats.is_some().then(Instant::now);
        // The virtual devices come first, because clients can wait but the pen cannot.
        self.sink.emit(&self.out)?;
        if let (Some(began), Some(handled), Some(stats)) = (began, handled, &mut self.stats) {
            let written = Instant::now();
            stats.processing.record(written - began);
            stats.writing.record(written - handled);
            self.log_stats(written);
        }
        #[cfg(feature = "pen-diagnostics")]
        {
            self.watch.report(now, &report, &mut self.notes);
            self.log_notes();
        }
        self.telemetry
            .report(data, &report, &self.out, self.driver.profile(), now);
        self.forward_requests();
        Ok(())
    }

    /// Logs what has been measured, at most every ten seconds.
    fn log_stats(&mut self, now: Instant) {
        const EVERY: Duration = Duration::from_secs(10);
        if let Some(stats) = &self.stats
            && now.duration_since(self.last_stats_log) >= EVERY
        {
            self.last_stats_log = now;
            info!("latency\n  {}", stats.summary());
        }
    }

    fn record_lateness(&mut self, lateness: Duration) {
        if let Some(stats) = &mut self.stats {
            stats.lateness.record(lateness);
        }
    }

    fn aux_key(&mut self, code: u16, value: i32) -> io::Result<()> {
        // 2 is autorepeat.
        if value == 2 {
            return Ok(());
        }
        let now = self.now();
        let pressed = value != 0;
        let changed = self.driver.handle_evdev(code, pressed, now, &mut self.out);
        self.flush()?;
        if let Some(control) = changed {
            self.telemetry.control(control, pressed);
        }
        Ok(())
    }

    fn tick(&mut self) -> io::Result<()> {
        let now = self.now();
        self.driver.tick(now, &mut self.out);
        self.flush()?;
        #[cfg(feature = "pen-diagnostics")]
        {
            self.watch.tick(now, &mut self.notes);
            self.log_notes();
        }
        Ok(())
    }

    #[cfg(feature = "pen-diagnostics")]
    fn log_notes(&mut self) {
        for note in self.notes.drain(..) {
            info!(target: "pen", "{note}");
        }
    }

    fn update_profile(&mut self) -> io::Result<()> {
        let current = self.shared.profile.load();
        if Arc::ptr_eq(&current, self.driver.profile()) {
            return Ok(());
        }
        self.driver.set_profile(Arc::clone(&current), &mut self.out);
        drop(current);
        self.flush()
    }

    fn disconnect(&mut self) -> io::Result<()> {
        self.driver.disconnect(&mut self.out);
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.out.is_empty() {
            self.sink.emit(&self.out)?;
            self.forward_requests();
        }
        Ok(())
    }

    /// Hands requests to the control thread and empties the buffer.
    fn forward_requests(&mut self) {
        for output in self.out.drain(..) {
            if let Output::Request(request) = output {
                self.sender.send(Message::Action(request));
            }
        }
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        if let Some(stats) = &self.stats {
            info!("latency, final\n  {}", stats.summary());
        }
    }
}

/// Reports the end of the thread even if it panics.
struct NotifyEnd(Sender);

impl Drop for NotifyEnd {
    fn drop(&mut self) {
        self.0.send(Message::DeviceThreadEnded);
    }
}

fn watch_hidraw() -> io::Result<udev::MonitorSocket> {
    udev::MonitorBuilder::new()?
        .match_subsystem("hidraw")?
        .listen()
}

fn find_interface(nodes: &[InterfaceNode], number: u8) -> Result<&InterfaceNode> {
    let node = nodes.iter().find(|node| node.interface == number);
    node.with_context(|| format!("the tablet's interface {number} is not available yet"))
}

fn check_kernel_driver(node: &InterfaceNode) -> Result<()> {
    match node.driver.as_deref() {
        Some("hid-generic") => Ok(()),
        driver => bail!(
            "the kernel driver `{}` is using the tablet and may change its reports. Inkdeck \
             needs `hid-generic`; see the README",
            driver.unwrap_or("none"),
        ),
    }
}

fn open_hidraw(node: &InterfaceNode) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open(&node.hidraw)
        .with_context(|| {
            format!(
                "cannot open {}. If this is a permission error, install the udev rule with \
                 dist/install-udev.sh and plug the tablet in again",
                node.hidraw.display()
            )
        })
}

/// Waits for input. Afterwards, [`is_ready`] tells which descriptors have some.
fn wait_readable(fds: &mut [PollFd<'_>], timeout: Option<Duration>) -> io::Result<()> {
    match poll(fds, timeout.map(to_timespec).as_ref()) {
        Ok(_) => Ok(()),
        Err(Errno::INTR) => {
            fds.iter_mut().for_each(PollFd::clear_revents);
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

/// A descriptor with an error counts as ready, so that reading it reports the error.
fn is_ready(fd: &PollFd<'_>) -> bool {
    !fd.revents().is_empty()
}

pub(crate) fn to_timespec(duration: Duration) -> Timespec {
    Timespec {
        tv_sec: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: duration.subsec_nanos().into(),
    }
}

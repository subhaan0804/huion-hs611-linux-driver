//! `inkdeckd`, the Inkdeck driver. See the library documentation for how it works.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use anyhow::{Context, Result};
use clap::Parser;
use inkdeck_core::device::DeviceDescription;
use inkdeck_daemon::control::{self, Control};
use inkdeck_daemon::desktop::Desktop;
use inkdeck_daemon::device::{DeviceThread, Source};
use inkdeck_daemon::link::{self, Goal, Message, Shared};
use inkdeck_daemon::server::Server;
use inkdeck_daemon::store::Store;
use inkdeck_hw::capture;
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use tracing::warn;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "inkdeckd",
    version,
    about = "The Inkdeck driver for the Huion HS611"
)]
struct Args {
    /// Play back a capture instead of using the tablet.
    #[arg(long, value_name = "FILE")]
    replay: Option<PathBuf>,
    /// Repeat the replay until stopped.
    #[arg(long, requires = "replay")]
    repeat: bool,
    /// Log the output of a replay. No virtual devices are created, no programs are started,
    /// and the desktop is left alone.
    #[arg(long, requires = "replay")]
    dry_run: bool,
    /// Use this directory instead of ~/.config/inkdeck.
    #[arg(long, value_name = "DIR")]
    config: Option<PathBuf>,
    /// Use this socket instead of $XDG_RUNTIME_DIR/inkdeck.sock.
    #[arg(long, value_name = "FILE")]
    socket: Option<PathBuf>,
    /// Measure how long each report takes from being read to being written, and log it.
    #[arg(long)]
    stats: bool,
    /// Do not use any desktop integration.
    #[arg(long)]
    no_desktop: bool,
    /// Log more. Repeat for even more.
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,
}

fn main() -> Result<()> {
    let args = Args::parse();
    init_logging(args.verbose);

    let source = match &args.replay {
        None => Source::Tablet,
        Some(path) => {
            let read = || -> Result<_> { Ok(capture::read(BufReader::new(File::open(path)?))?) };
            let records = read().with_context(|| format!("cannot replay {}", path.display()))?;
            Source::Replay {
                records,
                repeat: args.repeat,
            }
        }
    };
    let socket = args.socket.or_else(inkdeck_ipc::socket_path);
    // Taking the lock comes first, so that a second daemon changes nothing.
    let server = Server::bind(&socket.context("XDG_RUNTIME_DIR is not set")?)?;

    let device = DeviceDescription::hs611();
    if device.provisional {
        warn!(
            "the {} description has not been checked against real hardware yet",
            device.name
        );
    }
    let config = args.config.map_or_else(control::default_config_dir, Ok)?;
    let (store, problems) = Store::open(config, Arc::clone(&device))?;
    for problem in problems {
        warn!("{problem}");
    }

    let (sender, receiver) = link::channel()?;
    let shared = Arc::new(Shared::new(control::initial_profile(&store, &device)?)?);
    let mut signals = Signals::new([SIGINT, SIGTERM]).context("cannot handle signals")?;
    let stop = sender.clone();
    thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            for _ in signals.forever() {
                stop.send(Message::Stop);
            }
        })?;
    let desktop = if args.dry_run || args.no_desktop {
        None
    } else {
        Some(Desktop::start(sender.clone())?)
    };

    let mut control = Control::new(
        Arc::clone(&device),
        store,
        server,
        Arc::clone(&shared),
        desktop,
        args.dry_run,
    );
    let thread = DeviceThread {
        device,
        shared: Arc::clone(&shared),
        sender,
        dry_run: args.dry_run,
        stats: args.stats,
    };
    let thread = thread.spawn(source)?;

    let result = control.run(&receiver);
    // The device thread releases every key and restores the tablet before it ends.
    shared.set_goal(Goal::Stop);
    if thread.join().is_err() {
        warn!("the device thread crashed. If the pen does not work, plug the tablet in again");
    }
    result
}

fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => "info,zbus=warn",
        1 => "debug,zbus=info",
        _ => "trace",
    };
    let filter = EnvFilter::try_from_env("INKDECK_LOG").unwrap_or_else(|_| level.into());
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()));
    // Under systemd the journal already stamps every line, and keeps its size in check.
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        builder.without_time().init();
    } else {
        builder.init();
    }
}

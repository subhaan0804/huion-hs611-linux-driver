//! Records every interface of the tablet at the same time.

use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use inkdeck_core::device::DeviceDescription;
use inkdeck_hw::grab::KeyGrab;
use inkdeck_hw::{capture, nodes};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

/// How long a Ctrl+C can go unnoticed.
pub const POLL_INTERVAL: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 100_000_000,
};
const MAX_REPORT_LEN: usize = 256;

/// A flag that is set on Ctrl+C or when the terminal closes, instead of the process being
/// killed. That lets the caller restore the tablet.
pub fn stop_flag() -> Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, Arc::clone(&stop))
            .context("cannot handle termination signals")?;
    }
    Ok(stop)
}

/// Records until `duration` has passed or `stop` is set, and returns the number of reports. With
/// `hold_keys`, the tablet's keys do not type while recording, which matters in its normal mode.
pub fn run(
    device: &DeviceDescription,
    path: &Path,
    duration: Duration,
    stop: &AtomicBool,
    hold_keys: bool,
) -> Result<usize> {
    let nodes = nodes::find(&device.usb).context("cannot read sysfs")?;
    let _grab = if hold_keys {
        Some(KeyGrab::new(&device.usb, &nodes)?)
    } else {
        None
    };
    let mut interfaces = Vec::new();
    for node in nodes {
        let file = File::open(&node.hidraw)
            .with_context(|| format!("cannot open {}", node.hidraw.display()))?;
        interfaces.push((node.interface, file));
    }
    if interfaces.is_empty() {
        bail!("the tablet is not connected");
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let output = File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
    let mut writer = capture::Writer::new(BufWriter::new(output))?;

    let start = Instant::now();
    let mut count = 0;
    let mut buffer = [0; MAX_REPORT_LEN];
    while start.elapsed() < duration && !stop.load(Ordering::Relaxed) {
        let ready: Vec<bool> = {
            let mut fds: Vec<_> = interfaces
                .iter()
                .map(|(_, file)| PollFd::new(file, PollFlags::IN))
                .collect();
            match poll(&mut fds, Some(&POLL_INTERVAL)) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e).context("cannot wait for reports"),
            }
            fds.iter().map(|fd| !fd.revents().is_empty()).collect()
        };
        for ((interface, file), _) in interfaces
            .iter_mut()
            .zip(ready)
            .filter(|(_, is_ready)| *is_ready)
        {
            // hidraw returns exactly one report per read.
            let length = match file.read(&mut buffer) {
                Ok(length) => length,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e).context("the tablet stopped responding"),
            };
            let at = start.elapsed();
            let data = &buffer[..length];
            writer.write(at, *interface, data)?;
            // Reports are rare, and a recording that is cut short must still be readable.
            writer.flush()?;
            count += 1;
            println!("{:8.3}  if{interface}  {data:02x?}", at.as_secs_f64());
        }
    }
    writer.finish()?;
    Ok(count)
}

//! Discovers how the tablet reports its controls and records the fixtures used by the tests.
//!
//! `list` and `analyse` never touch the tablet. Every command that switches it to vendor mode
//! restores firmware mode when it ends, including on Ctrl+C.

mod analysis;
mod guide;
mod record;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use inkdeck_core::device::DeviceDescription;
use inkdeck_hw::usb::{Tablet, VendorMode};
use inkdeck_hw::{capture, nodes};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the tablet's device nodes, reading only sysfs.
    List,
    /// Read the firmware ID without changing the mode.
    Info,
    /// Enter vendor mode, show the parameter block, then restore firmware mode.
    Switch,
    /// Record all interfaces to <DIR>/<NAME>.bin.
    Capture {
        name: String,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// Stay in firmware mode.
        #[arg(long)]
        firmware: bool,
        #[arg(long, default_value = "fixtures")]
        dir: PathBuf,
    },
    /// Walk through every capture the project needs, one step at a time.
    Guide {
        #[arg(long, default_value = "fixtures")]
        dir: PathBuf,
    },
    /// Reset the tablet to bring back firmware mode.
    Restore,
    /// Summarise recorded captures, without using the tablet.
    Analyse {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
}

fn main() -> Result<()> {
    let device = DeviceDescription::hs611();
    match Args::parse().command {
        Command::List => list(&device),
        Command::Info => {
            let firmware = Tablet::open(&device.usb)?.firmware_id()?;
            let expected = firmware.starts_with(&device.usb.firmware_prefix);
            println!(
                "Firmware: {firmware}{}",
                if expected { "" } else { " (unexpected)" }
            );
            Ok(())
        }
        Command::Switch => {
            let mode = Tablet::open(&device.usb)?.enter_vendor_mode()?;
            print_params(&device, &mode);
            restore(mode)
        }
        Command::Capture {
            name,
            seconds,
            firmware,
            dir,
        } => {
            let stop = record::stop_flag()?;
            let mode = if firmware {
                None
            } else {
                Some(enter(&device)?)
            };
            let path = dir.join(format!("{name}.bin"));
            let result = record::run(
                &device,
                &path,
                Duration::from_secs(seconds),
                &stop,
                firmware,
            );
            // Restore first, so that a failed capture does not leave the pen dead.
            let restored = mode.map_or(Ok(()), restore);
            println!("Saved {} reports to {}", result?, path.display());
            restored
        }
        Command::Guide { dir } => guide::run(&device, &dir),
        Command::Restore => {
            Tablet::open(&device.usb)?.reset()?;
            println!("Reset sent. If the pen does not move the cursor, plug the tablet in again.");
            Ok(())
        }
        Command::Analyse { files } => files.iter().try_for_each(|file| analyse(&device, file)),
    }
}

fn list(device: &DeviceDescription) -> Result<()> {
    let nodes = nodes::find(&device.usb).context("cannot read sysfs")?;
    if nodes.is_empty() {
        println!("The tablet is not connected.");
    }
    for node in nodes {
        println!(
            "Interface {}: {} (driver {}) {:?}",
            node.interface,
            node.hidraw.display(),
            node.driver.as_deref().unwrap_or("none"),
            node.events,
        );
    }
    Ok(())
}

fn enter(device: &DeviceDescription) -> Result<VendorMode> {
    let mode = Tablet::open(&device.usb)?.enter_vendor_mode()?;
    print_params(device, &mode);
    Ok(mode)
}

fn restore(mode: VendorMode) -> Result<()> {
    mode.restore()?;
    println!("Reset sent. If the pen does not move the cursor, plug the tablet in again.");
    Ok(())
}

fn print_params(device: &DeviceDescription, mode: &VendorMode) {
    println!("Parameter block: {:02x?}", mode.raw_params());
    match mode.params() {
        Ok(params) => {
            println!("Decoded: {params:?}");
            let limits = device.limits;
            let found = (params.max_x, params.max_y, params.max_pressure);
            if found != (limits.max_x, limits.max_y, limits.max_pressure) {
                println!("This differs from the device description: {limits:?}");
            }
        }
        Err(error) => println!("It cannot be decoded: {error:#}"),
    }
}

fn analyse(device: &DeviceDescription, path: &Path) -> Result<()> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let records = capture::read(BufReader::new(file))
        .with_context(|| format!("cannot read {}", path.display()))?;
    print!(
        "{}\n{}",
        path.display(),
        analysis::summarise(device, &records)
    );
    Ok(())
}

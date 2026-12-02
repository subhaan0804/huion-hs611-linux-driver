//! Walks the user through every capture the project needs.

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use inkdeck_core::device::DeviceDescription;
use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;

use crate::{analyse, enter, record, restore};

struct Step {
    name: &'static str,
    seconds: u64,
    instructions: &'static str,
}

const fn step(name: &'static str, seconds: u64, instructions: &'static str) -> Step {
    Step {
        name,
        seconds,
        instructions,
    }
}

/// Recorded before switching. This shows each key's factory function, and how the media keys
/// report. The tool holds the keys during these steps, so they type nothing.
const FIRMWARE_STEPS: &[Step] = &[
    step(
        "firmware-keys",
        20,
        "Press each of the 10 side keys once, from top to bottom.",
    ),
    step(
        "firmware-media",
        20,
        "Press each of the 8 media keys once, from left to right.",
    ),
    step(
        "firmware-strip",
        15,
        "Slide along the strip left to right, lift, then right to left.",
    ),
];

const VENDOR_STEPS: &[Step] = &[
    step(
        "pen-hover",
        8,
        "Hover and move the pen without touching, then take it away.",
    ),
    step(
        "pen-pressure",
        15,
        "Press from very light to very hard, three times.",
    ),
    step(
        "pen-corners",
        15,
        "Touch the corners of the active area: top left, top right, bottom right, bottom left.",
    ),
    step(
        "pen-tilt",
        15,
        "Keep the tip touching and tilt the pen left, right, away from you, towards you.",
    ),
    step(
        "pen-buttons",
        10,
        "While hovering, press the lower pen button, then the upper one.",
    ),
    step(
        "keys",
        25,
        "Press each side key once, from top to bottom, then the top two together.",
    ),
    step(
        "media",
        20,
        "Press each media key once, from left to right.",
    ),
    step(
        "strip",
        20,
        "Slide slowly left to right, lift, right to left, lift, then tap the middle.",
    ),
];

pub fn run(device: &DeviceDescription, dir: &Path) -> Result<()> {
    println!(
        "This records {} short captures into {}.\n\
         Press Enter to start each one. Ctrl+C stops and restores the tablet.\n\n\
         Part 1: the tablet's normal mode. The tool holds the tablet's keys while it records,\n\
         so they do not type anything. Each recording starts 2 seconds after Enter.",
        FIRMWARE_STEPS.len() + VENDOR_STEPS.len(),
        dir.display(),
    );
    let stop = record::stop_flag()?;
    record_steps(
        device,
        dir,
        FIRMWARE_STEPS,
        Duration::from_secs(2),
        &stop,
        true,
    )?;

    println!("\nPart 2: vendor mode. The pen will not move the cursor until this is finished.");
    confirm("Press Enter to switch the tablet", &stop)?;
    let mode = enter(device)?;
    let result = record_steps(device, dir, VENDOR_STEPS, Duration::ZERO, &stop, false);
    // Restore first, so that a failed step does not leave the pen dead.
    restore(mode)?;
    result?;

    println!("\nDone. Here is what was recorded:\n");
    for step in FIRMWARE_STEPS.iter().chain(VENDOR_STEPS) {
        analyse(device, &dir.join(format!("{}.bin", step.name)))?;
    }
    println!(
        "\nTwo things these recordings cannot show:\n\
         1. Does the pen move the cursor again now, without plugging the tablet in again?\n\
         2. Which symbol is printed on each media key, from left to right?"
    );
    Ok(())
}

fn record_steps(
    device: &DeviceDescription,
    dir: &Path,
    steps: &[Step],
    delay: Duration,
    stop: &AtomicBool,
    hold_keys: bool,
) -> Result<()> {
    for step in steps {
        println!(
            "\n== {} ({} seconds)\n{}",
            step.name, step.seconds, step.instructions
        );
        confirm("Press Enter to start", stop)?;
        std::thread::sleep(delay);
        check(stop)?;
        println!("Recording...");
        let path = dir.join(format!("{}.bin", step.name));
        let count = record::run(
            device,
            &path,
            Duration::from_secs(step.seconds),
            stop,
            hold_keys,
        )?;
        check(stop)?;
        println!("Recorded {count} reports.");
    }
    Ok(())
}

/// Waits for Enter or Ctrl+C.
///
/// The signal handlers restart an interrupted `read`, so reading directly would not notice
/// Ctrl+C until Enter was pressed. `poll` is never restarted, and it also times out.
fn confirm(prompt: &str, stop: &AtomicBool) -> Result<()> {
    print!("{prompt}: ");
    io::stdout().flush()?;
    let stdin = io::stdin();
    let mut byte = [0; 1];
    loop {
        check(stop)?;
        let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
        match poll(&mut fds, Some(&record::POLL_INTERVAL)) {
            Ok(0) | Err(Errno::INTR) => continue,
            Ok(_) => {}
            Err(e) => return Err(e).context("cannot wait for the terminal"),
        }
        // Unbuffered, so that `poll` sees everything that has not been read yet.
        match rustix::io::read(&stdin, &mut byte).context("cannot read from the terminal")? {
            0 => bail!("the input was closed"),
            _ if byte[0] == b'\n' => return Ok(()),
            _ => {}
        }
    }
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Relaxed) {
        bail!("stopped");
    }
    Ok(())
}

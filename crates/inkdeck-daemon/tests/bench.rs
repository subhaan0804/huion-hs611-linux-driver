//! A benchmark of the work done for each report, on real recordings. It runs only when asked:
//!
//! ```text
//! cargo test --release -p inkdeck-daemon --test bench -- --ignored --nocapture
//! ```

#![allow(clippy::unwrap_used, reason = "helpers in tests may panic")]

use std::fs::{File, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use inkdeck_core::config::Profile;
use inkdeck_core::device::DeviceDescription;
use inkdeck_core::driver::Driver;
use inkdeck_core::geometry::Rect;
use inkdeck_core::output::Output;
use inkdeck_core::profile::CompiledProfile;
use inkdeck_daemon::emit::Translator;
use inkdeck_daemon::stats::Histogram;
use inkdeck_hw::capture;
use rustix::event::{EventfdFlags, PollFd, PollFlags, eventfd, poll};
use rustix::time::Timespec;

const ROUNDS: u32 = 200;

fn reports(name: &str) -> Vec<(Duration, Vec<u8>)> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/{name}.bin"));
    let records = capture::read(File::open(path).unwrap()).unwrap();
    records
        .into_iter()
        .filter(|r| r.interface == 0)
        .map(|r| (r.at, r.data))
        .collect()
}

fn per_call(label: &str, calls: u32, mut each: impl FnMut()) {
    let start = Instant::now();
    for _ in 0..calls {
        each();
    }
    let ns = start.elapsed().as_nanos() as f64 / f64::from(calls);
    println!("  {label:<46} {ns:7.0} ns");
}

#[test]
#[ignore = "a benchmark"]
fn cost_of_one_report() {
    let device = DeviceDescription::hs611();
    let profile =
        CompiledProfile::compile(&Profile::starter(), &device, device.limits, Rect::UNIT).unwrap();
    let mut driver = Driver::new(device.clone(), profile.into());
    let mut translator = Translator::new(device.limits);
    let (mut core, mut translate, mut total) = (
        Histogram::default(),
        Histogram::default(),
        Histogram::default(),
    );
    let mut out: Vec<Output> = Vec::with_capacity(64);
    let (mut reports_seen, mut frames, mut writes) = (0u64, 0u64, 0u64);

    let all: Vec<_> = ["pen-pressure", "pen-tilt", "pen-corners", "keys"]
        .into_iter()
        .flat_map(reports)
        .collect();
    for round in 0..ROUNDS {
        // Every round is later than the one before, so that time never runs backwards.
        let base = Duration::from_secs(u64::from(round) * 100);
        for (at, data) in &all {
            let began = Instant::now();
            driver.handle_raw(data, base + *at, &mut out);
            let handled = Instant::now();
            for output in &out {
                translator
                    .translate(output, |_, events| {
                        writes += 1;
                        std::hint::black_box(events);
                        Ok::<(), io::Error>(())
                    })
                    .unwrap();
                frames += u64::from(matches!(output, Output::Pen(_)));
            }
            out.clear();
            let done = Instant::now();
            core.record(handled - began);
            translate.record(done - handled);
            total.record(done - began);
            reports_seen += 1;
        }
    }
    println!("\n{reports_seen} reports from the recordings, {frames} pen frames, {writes} packets");
    println!("  core driver:     {core}");
    println!("  translation:     {translate}");
    println!("  both:            {total}");

    println!("\nSystem calls on this machine, which the driver makes for each report:");
    let null = OpenOptions::new().write(true).open("/dev/null").unwrap();
    let packet = [0u8; 24 * 8];
    per_call("write of one packet (to /dev/null)", 200_000, || {
        rustix::io::write(&null, std::hint::black_box(&packet)).unwrap();
    });
    let event = eventfd(0, EventfdFlags::NONBLOCK).unwrap();
    per_call("read that finds nothing (EAGAIN)", 200_000, || {
        let _ = rustix::io::read(&event, &mut [0u8; 8]);
    });
    let zero = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    per_call("poll with one ready-less descriptor", 200_000, || {
        let mut fds = [PollFd::new(&event, PollFlags::IN)];
        poll(&mut fds, Some(&zero)).unwrap();
    });
    per_call("Instant::now", 2_000_000, || {
        std::hint::black_box(Instant::now());
    });
}

//! Runs the real daemon on a made-up capture.
//!
//! Every daemon here is a dry run with its own configuration and socket. It never touches the
//! tablet, uinput or the desktop.

#![allow(clippy::unwrap_used, reason = "helpers in integration tests may panic")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use inkdeck_core::actions::Action;
use inkdeck_core::config::{AppRule, Profile, Settings};
use inkdeck_hw::capture::Writer;
use inkdeck_ipc::client::{Client, ClientError};
use inkdeck_ipc::{DeviceStatus, Event, Request, Response};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(10);

struct Daemon {
    child: Child,
    dir: TempDir,
    log: Receiver<String>,
}

fn command(dir: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_inkdeckd"));
    command
        .args(["--dry-run", "--repeat", "--replay"])
        .arg(dir.path().join("capture.bin"))
        .arg("--config")
        .arg(dir.path().join("config"))
        .arg("--socket")
        .arg(dir.path().join("sock"))
        .env_remove("INKDECK_LOG")
        .stderr(Stdio::piped());
    command
}

impl Daemon {
    /// Starts a daemon that keeps replaying `reports`, given with their times in milliseconds.
    fn start(reports: &[(u64, [u8; 12])]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = fs::File::create(dir.path().join("capture.bin")).unwrap();
        let mut writer = Writer::new(file).unwrap();
        for (ms, data) in reports {
            writer.write(Duration::from_millis(*ms), 0, data).unwrap();
        }
        writer.finish().unwrap();

        let mut child = command(&dir).spawn().unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        let (sender, log) = mpsc::channel();
        thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let daemon = Self { child, dir, log };
        daemon.wait_for_log("Replaying");
        daemon
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("sock")
    }

    fn client(&self) -> Client {
        Client::connect(&self.socket()).unwrap()
    }

    fn profile_path(&self) -> PathBuf {
        self.dir.path().join("config/profiles/default.toml")
    }

    /// Waits for a line that has not been read yet. Colour codes split up the `name=value`
    /// fields in the log, so look for text inside the message.
    fn wait_for_log(&self, text: &str) -> String {
        let end = Instant::now() + TIMEOUT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let line = self.log.recv_timeout(left);
            let line = line.unwrap_or_else(|_| panic!("`{text}` never appeared in the log"));
            if line.contains(text) {
                return line;
            }
        }
    }

    fn signal(&self, signal: &str) {
        let pid = self.child.id().to_string();
        assert!(
            Command::new("kill")
                .args([signal, &pid])
                .status()
                .unwrap()
                .success()
        );
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn keys(bits: u8) -> [u8; 12] {
    [8, 0xe0, 1, 1, bits, 0, 0, 0, 0, 0, 0, 0]
}

fn pen(x: u8, pressure: u8) -> [u8; 12] {
    [8, 0x81, 0, x, 0, 50, 0, pressure, 0, 0, 0, 0]
}

/// Presses and releases the first key.
fn key_taps() -> Vec<(u64, [u8; 12])> {
    vec![(0, keys(1)), (20, keys(0))]
}

fn profile(daemon: &Daemon) -> Profile {
    match daemon
        .client()
        .request(Request::GetProfile {
            id: "default".into(),
        })
        .unwrap()
    {
        Response::Profile { profile } => *profile,
        other => panic!("unexpected reply {other:?}"),
    }
}

fn bind_key1(daemon: &Daemon, combo: &str) -> Box<Profile> {
    let mut profile = profile(daemon);
    profile.set_binding("key1", Action::key(combo).unwrap());
    Box::new(profile)
}

// Codes of the keys that the tests bind to key 1.
const Q_DOWN: &str = "Key { code: 16, down: true }";
const W_DOWN: &str = "Key { code: 17, down: true }";
const Z_DOWN: &str = "Key { code: 48, down: true }"; // `b`, key 1 of the starter profile

#[test]
fn reports_become_output_and_events() {
    // Two seconds of pen reports at 250 per second, which is twice the event limit.
    let mut reports: Vec<_> = (0..500u64)
        .map(|i| (i * 4, pen((i % 200) as u8, (i % 31) as u8)))
        .collect();
    reports.push((2000, keys(1)));
    reports.push((2050, keys(0)));
    let daemon = Daemon::start(&reports);

    let start = Instant::now();
    let (mut pens, mut rates, mut raws, mut presses) = (0, 0, 0, 0);
    for event in daemon.client().subscribe(true).unwrap() {
        match event {
            Event::Pen { pen } => {
                assert!(pen.touching && pen.in_range);
                pens += 1;
            }
            Event::ReportRate { per_second } => {
                assert!(per_second > 50, "{per_second}");
                rates += 1;
            }
            Event::Raw { data } => {
                assert_eq!(data.split(' ').count(), 12);
                raws += 1;
            }
            Event::Control { id, pressed: true } if id == "key1" => presses += 1,
            _ => {}
        }
        if presses == 2 {
            break;
        }
        assert!(start.elapsed() < TIMEOUT);
    }
    let seconds = start.elapsed().as_secs_f64();
    assert!(pens > 50 && raws > 10 && rates > 0, "{pens} {raws} {rates}");
    assert!(
        f64::from(pens) <= 120.0 * seconds + 2.0,
        "{pens} pen events in {seconds} s"
    );
    daemon.wait_for_log("Pen(PenFrame");
    daemon.wait_for_log(Z_DOWN);
}

#[test]
fn clients_that_do_not_ask_for_live_events_get_none() {
    let daemon = Daemon::start(&[(0, pen(1, 1)), (5, pen(2, 2)), (10, keys(1)), (20, keys(0))]);
    let events = daemon.client().subscribe(false).unwrap();
    let seen: Vec<Event> = events
        .filter(|e| !matches!(e, Event::Device { .. }))
        .take(8)
        .collect();
    assert!(
        seen.iter()
            .all(|event| matches!(event, Event::Control { .. })),
        "{seen:?}"
    );
}

#[test]
fn saved_profiles_apply_at_once_and_reach_the_disk() {
    let daemon = Daemon::start(&key_taps());
    daemon.wait_for_log(Z_DOWN);
    let profile = bind_key1(&daemon, "q");
    let request = Request::SetProfile {
        id: "default".into(),
        profile: profile.clone(),
    };
    daemon.client().request(request).unwrap();
    daemon.wait_for_log(Q_DOWN);
    assert!(
        fs::read_to_string(daemon.profile_path())
            .unwrap()
            .contains("\"q\"")
    );

    let mut invalid = profile;
    invalid.pen.smoothing = 9.0;
    let request = Request::SetProfile {
        id: "default".into(),
        profile: invalid,
    };
    let error = daemon.client().request(request).unwrap_err();
    assert!(
        matches!(&error, ClientError::Refused(m) if m.contains("pen.smoothing")),
        "{error}"
    );
}

#[test]
fn a_preview_ends_when_its_client_disconnects() {
    let daemon = Daemon::start(&key_taps());
    let mut client = daemon.client();
    let profile = bind_key1(&daemon, "q");
    client.request(Request::PreviewProfile { profile }).unwrap();
    daemon.wait_for_log(Q_DOWN);
    drop(client);
    daemon.wait_for_log(Z_DOWN);
    assert!(
        !fs::read_to_string(daemon.profile_path())
            .unwrap()
            .contains("\"q\"")
    );
}

#[test]
fn edits_made_by_hand_apply_and_mistakes_are_reported() {
    let daemon = Daemon::start(&key_taps());
    let mut events = daemon.client().subscribe(false).unwrap();
    let good = fs::read_to_string(daemon.profile_path()).unwrap();
    assert!(good.contains("\"b\""));

    fs::write(
        daemon.profile_path(),
        good.replace("combo = \"b\"", "combo = \"w\""),
    )
    .unwrap();
    daemon.wait_for_log(W_DOWN);

    fs::write(
        daemon.profile_path(),
        good.replace("combo = \"b\"", "combo = \"nonsense\""),
    )
    .unwrap();
    let warning = events.find_map(|event| match event {
        Event::Warning { message } => Some(message),
        _ => None,
    });
    let warning = warning.unwrap();
    assert!(
        warning.contains("keys.key1") && warning.contains("nonsense"),
        "{warning}"
    );
    daemon.wait_for_log(W_DOWN);
}

#[test]
fn profiles_can_be_switched_and_the_choice_is_saved() {
    let daemon = Daemon::start(&key_taps());
    let mut client = daemon.client();
    let profile = bind_key1(&daemon, "q");
    client
        .request(Request::SetProfile {
            id: "second".into(),
            profile,
        })
        .unwrap();
    client
        .request(Request::ActivateProfile {
            id: "second".into(),
        })
        .unwrap();
    daemon.wait_for_log(Q_DOWN);

    let Response::State { state } = client.request(Request::GetState).unwrap() else {
        panic!("unexpected reply")
    };
    assert_eq!(
        (state.current_profile.as_str(), state.device),
        ("second", DeviceStatus::Replaying)
    );
    let settings = daemon.dir.path().join("config/settings.toml");
    assert!(
        fs::read_to_string(settings)
            .unwrap()
            .contains("active_profile = \"second\"")
    );

    client
        .request(Request::DeleteProfile {
            id: "second".into(),
        })
        .unwrap();
    daemon.wait_for_log(Z_DOWN);
    assert!(
        client
            .request(Request::ActivateProfile {
                id: "second".into()
            })
            .is_err()
    );
    let app_rules = vec![AppRule {
        app_id: "a".into(),
        profile: "../x".into(),
    }];
    let settings = Settings {
        app_rules,
        ..Settings::default()
    };
    assert!(client.request(Request::SetSettings { settings }).is_err());
}

#[test]
fn a_dry_run_starts_no_programs() {
    let daemon = Daemon::start(&key_taps());
    let marker = daemon.dir.path().join("marker");
    let mut profile = profile(&daemon);
    let argv = vec!["touch".into(), marker.to_str().unwrap().into()];
    profile.set_binding("key1", Action::Run { argv });
    let profile = Box::new(profile);
    daemon
        .client()
        .request(Request::SetProfile {
            id: "default".into(),
            profile,
        })
        .unwrap();
    daemon.wait_for_log("not starting touch");
    assert!(!marker.exists());
}

#[test]
fn only_one_daemon_runs_and_it_recovers_from_a_crash() {
    let mut daemon = Daemon::start(&key_taps());
    let second = command(&daemon.dir).output().unwrap();
    assert!(!second.status.success());
    let message = String::from_utf8_lossy(&second.stderr);
    assert!(message.contains("already running"), "{message}");
    daemon.client();

    daemon.child.kill().unwrap();
    daemon.child.wait().unwrap();
    assert!(daemon.socket().exists());
    let mut third = command(&daemon.dir).stderr(Stdio::null()).spawn().unwrap();
    let end = Instant::now() + TIMEOUT;
    while Client::connect(&daemon.socket()).is_err() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(20));
    }
    third.kill().unwrap();
    third.wait().unwrap();
}

#[test]
fn stopping_releases_held_keys_and_removes_the_socket() {
    // The key stays down for a minute, so only stopping can release it. It goes down after the
    // daemon has logged that it is ready, because `start` skips everything before that.
    let mut daemon = Daemon::start(&[(500, keys(1)), (60_000, keys(0))]);
    daemon.wait_for_log(Z_DOWN);
    daemon.signal("-TERM");
    daemon.wait_for_log("Key { code: 48, down: false }");
    assert!(daemon.child.wait().unwrap().success());
    assert!(!daemon.socket().exists());
}

#[test]
fn bad_clients_do_not_disturb_the_daemon() {
    let daemon = Daemon::start(&key_taps());
    let reply = |message: &str| {
        let mut stream = UnixStream::connect(daemon.socket()).unwrap();
        stream.write_all(message.as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    };
    assert!(reply("nonsense\n").contains("cannot understand"));
    let get_state = "{\"id\":1,\"request\":{\"method\":\"get_state\"}}\n";
    assert!(reply(get_state).contains("hello"));
    let hello = "{\"id\":1,\"request\":{\"method\":\"hello\",\"version\":999}}\n";
    assert!(reply(hello).contains("protocol"));

    // A message that never ends gets the client disconnected. Depending on timing, that shows
    // up as an error while writing or while reading.
    let mut stream = UnixStream::connect(daemon.socket()).unwrap();
    let flood = vec![b'x'; 4 * 1024 * 1024];
    if stream.write_all(&flood).is_ok() {
        let ended = stream.read(&mut [0; 16]);
        assert!(matches!(ended, Ok(0) | Err(_)), "{ended:?}");
    }

    // A client that subscribes and never reads, and many that come and go.
    let _idle = daemon.client().subscribe(true).unwrap();
    for _ in 0..20 {
        daemon.client().request(Request::GetState).unwrap();
    }
}

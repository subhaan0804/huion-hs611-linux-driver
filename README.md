# Inkdeck

A Linux driver and settings app for the Huion HS611 graphics tablet. Every side key, the touch strip
and both pen buttons can be given any action, with profiles that follow the focused app.

Works on Wayland and X11. Tested daily on KDE Plasma (Wayland) with a real HS611 since December 2026. Its tests
replay recordings of the tablet (`fixtures/`). How it compares with other Linux drivers for the HS611:
[docs/comparison.md](docs/comparison.md).

## What is here

| Program | What it does |
|---|---|
| `inkdeckd` | The driver. Reads the tablet and writes to virtual input devices. Runs as a user service. |
| `inkdeck` | The settings app. Only a client of the driver: closing it changes nothing. |
| `inkdeckctl` | Command line: `status`, `profile list/show/activate/export/import/delete`, `set <path> <value>`, `monitor`, `device reconnect/release`. |
| `inkdeck-probe` | Finds out how the tablet reports its controls, and records the fixtures. |

What a control can do: key combinations (held or tapped), mouse buttons and double click, scrolling,
media keys, macros, running a program, pen buttons, eraser, precision mode, mouse mode, next monitor,
profile switching, touch strip functions, **layers** (a second set of actions while a key is held or
toggled), and **gestures** (tap, hold and double tap on one key).

## Install

Download the package for your system from the Releases page, then:

| System | Install |
|---|---|
| Ubuntu 22.04+, Debian 12+, Mint, Pop!_OS | `sudo apt install ./inkdeck_*_amd64.deb` |
| Fedora, openSUSE | `sudo dnf install ./inkdeck-*.x86_64.rpm` |
| Arch, CachyOS, Manjaro, EndeavourOS | `paru -S inkdeck` (or `yay -S inkdeck`) |

The driver then starts by itself at every login. To start it right away: `systemctl --user start inkdeck`.
Open **Inkdeck** from the app menu to change what the keys, strip and pen buttons do.

From source: `cd dist && makepkg -si` on Arch, or `cargo build --release` and copy the files as the
PKGBUILD does.

Profiles live in `~/.config/inkdeck/`. They are plain TOML, and edits apply as soon as the file is saved.
A file with a mistake is reported with the exact setting at fault, and the previous version stays in use.

## Safety

* While the driver uses the tablet, the pen works only through the driver. If the driver is killed
  without a chance to clean up, **unplug the tablet and plug it in again.**
* Releasing the tablet (Settings, or `inkdeckctl device release`) gives it back to the system.
* Nothing in the tests touches the tablet, uinput or the desktop.

## Troubleshooting

* *Cannot open /dev/hidraw…*: the udev rule is not installed, or the tablet was not replugged after.
* *The kernel driver `…` is using the tablet*: a future kernel may bind `hid-uclogic` to this ID.
  The driver refuses to run in that case. Blacklist the ID for that module.
* *Profiles do not follow the app*: needs KWin. Other desktops can still switch with a key, the tray or `inkdeckctl`.
* A report for a bug: Diagnostics page, "Copy everything".

## Reporting a problem

Attach the driver's log from this boot to the issue:

```
journalctl --user -u inkdeck -b --no-pager > inkdeck.log
```

If that does not show the problem, record a detailed log while it happens, then start the service again:

```
systemctl --user stop inkdeck
inkdeckd -v 2> inkdeck-debug.log     # make the problem happen, then press Ctrl+C
systemctl --user start inkdeck
```

The driver logs only events such as the tablet connecting, a profile changing, or an error, never each pen movement,
so logging costs nothing while you draw. The journal limits its own size.

## Performance

Measured on the author's machine (8 cores, KDE Plasma) with the real recordings in `fixtures/`:

| What | Result |
|---|---|
| Core driver and translation, per report | 0.1 us on average, 1 us at the 99.9th percentile |
| Reading a report to having its output ready (dry run) | 3.8 us on average, 33 us at the 99th percentile |
| Waking up for a report, idle machine | 66 us median, 131 us at the 99th percentile |
| Waking up for a report, all 8 cores busy | 66 us median, 524 us at the 99th percentile |
| CPU while the pen is in use | about 0.2% of one core |
| CPU and wake-ups while idle | none from the device thread |
| Memory | 9 MB resident, of which 1.2 MB is private |

The tablet itself reports every 4 ms, so the driver adds well under 1% to it. Run `inkdeckd --stats` to
measure the whole path on a live tablet: it logs the time from reading each report to having written the output
(`--replay FILE --dry-run --stats` also logs how late each wake-up was). `cargo test --release -p inkdeck-daemon
--test bench -- --ignored --nocapture` repeats the per-report benchmark.

Two things were tried and not done. The kernel input write is two system calls and an empty `read` follows each
report, which together cost about 0.2 us, so changing them is not worth the risk. Real-time scheduling would
cut the busy-machine tail from 524 us to well below that, but this system has no real-time CPU reserve (a bug could
freeze it), and it would need `unsafe` code.

## Development

```
make check                  # format, lint, tests
cargo run -p inkdeck-gui    # the settings app (needs the driver running)
cargo run -p inkdeck-daemon -- --replay fixtures/keys.bin --dry-run --repeat --config /tmp/cfg --socket /tmp/s
```

`--dry-run` plays a recording through the real code and logs the output without creating devices.
`INKDECK_SCREENSHOTS=dir cargo test -p inkdeck-gui --test app screenshots` saves a picture of every page.

Layout: `inkdeck-core` has no I/O and holds all behaviour (protocol, profiles, pen pipeline, actions).
`inkdeck-hw` talks to the tablet, `inkdeck-daemon` runs three kinds of thread (device, control, desktop),
`inkdeck-ipc` is the line-based JSON protocol between the daemon and its clients.
The device thread never waits for another thread and does not allocate while drawing.

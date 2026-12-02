# Inkdeck

A Linux driver and settings app for the Huion HS611 graphics tablet. Every side key, the touch strip
and both pen buttons can be given any action, with profiles that follow the focused app.

**Status: the report formats were confirmed against recordings of a real HS611 (`fixtures/`), and the
driver is tested by replaying them. The driver has not yet run live, so uinput, KWin and the tray are untested.**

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

```
sudo dist/install-udev.sh     # permissions for the tablet and uinput, once; then replug the tablet
cd dist && makepkg -si        # builds and installs the package
systemctl --user enable --now inkdeck.service
```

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

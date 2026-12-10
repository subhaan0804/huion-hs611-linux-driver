# Inkdeck

**A Linux driver and settings app for the Huion HS611 graphics tablet.**

[![CI](https://github.com/subhaan0804/huion-hs611-linux-driver/actions/workflows/ci.yml/badge.svg)](https://github.com/subhaan0804/huion-hs611-linux-driver/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/subhaan0804/huion-hs611-linux-driver?include_prereleases&sort=semver)](https://github.com/subhaan0804/huion-hs611-linux-driver/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Buy Me a Coffee](https://img.shields.io/badge/Buy_Me_a_Coffee-support-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/subhaan0804)

![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/egui-1E6FB8?style=for-the-badge&logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=for-the-badge&logo=linux&logoColor=black)
![Wayland](https://img.shields.io/badge/Wayland-FFBC00?style=for-the-badge&logo=wayland&logoColor=black)
![KDE Plasma](https://img.shields.io/badge/KDE_Plasma-1D99F3?style=for-the-badge&logo=kde&logoColor=white)
![systemd](https://img.shields.io/badge/systemd-30D475?style=for-the-badge&logo=systemd&logoColor=black)
![GitHub Actions](https://img.shields.io/badge/GitHub_Actions-2088FF?style=for-the-badge&logo=githubactions&logoColor=white)

Every control on the HS611 works and can be changed: the pen with pressure and tilt, both pen buttons,
the ten express keys, the touch strip and the eight media keys. Works on Wayland and X11. Tested daily with a
real HS611 on KDE Plasma (Wayland).

This is an independent project. It is not made or endorsed by Huion.

## Contents

- [Features](#features)
- [How it compares](#how-it-compares)
- [Install](#install)
- [Default controls](#default-controls)
- [Using the settings app](#using-the-settings-app)
- [Troubleshooting](#troubleshooting)
- [Reporting a problem](#reporting-a-problem)
- [Uninstall](#uninstall)
- [Performance](#performance)
- [Development](#development)
- [Support](#support)
- [License](#license)

## Features

- **All 30 controls**: pen tip, two pen buttons, ten express keys, the touch strip and eight media keys.
- **Pressure and tilt**, with an adjustable pressure curve and smoothing.
- **Any action on any control**: keyboard shortcuts, mouse buttons, scrolling, media keys, eraser, and more.
- **Touch strip functions** such as scroll, zoom and brush size, switched with a key.
- **Per-app profiles** that switch when you focus Krita, a browser or a notes app (KDE Plasma).
- **Screen mapping**: whole desktop, one monitor or part of one, rotation, and matching the screen's shape.
- **Simple by default**: the settings app shows only common options. Layers, tap/hold gestures, macros and
  running programs are one switch away.
- **Light on resources**: one native binary, about 9 MB of memory, no runtime to install.

## How it compares

Tested on the same HS611 in December 2026. Details in [docs/comparison.md](docs/comparison.md).

| | Kernel driver | DIGImend | OpenTabletDriver | Huion's Linux driver | **Inkdeck** |
|---|---|---|---|---|---|
| Recognises the HS611 | No | Yes | Yes | Listed | **Yes** |
| Installs on current kernels | – | No (fails to build on 6.15+) | Yes | Yes | **Yes** |
| Pen, pressure, tilt | – | Not tested | Yes | Not tested | **Yes** |
| Express keys | – | – | Yes | Not tested | **Yes** |
| Touch strip | – | – | Misread as keys 9 and 10 | Not tested | **Yes** |
| Remap media keys | – | – | No | Not tested | **Yes** |
| Wayland | – | – | Yes | No (needs X11) | **Yes** |

## Install

Download the package for your system from the
[Releases](https://github.com/subhaan0804/huion-hs611-linux-driver/releases) page.

| System | Command |
|---|---|
| Ubuntu 22.04+, Debian 12+, Linux Mint, Pop!_OS | `sudo apt install ./inkdeck_*_amd64.deb` |
| Fedora, openSUSE | `sudo dnf install ./inkdeck-*.x86_64.rpm` |
| Arch, CachyOS, Manjaro, EndeavourOS | `paru -S inkdeck` or `yay -S inkdeck` |

The driver starts by itself at every login. To start it now without logging out:

```sh
systemctl --user start inkdeck
```

Then open **Inkdeck** from the app menu to change what the controls do.

## Default controls

Out of the box, the express and media keys do what they do on the tablet without a driver.

| Control | Default action |
|---|---|
| Express key 1 | `B` (brush) |
| Express keys 2 and 3 | `]` and `[` (brush size) |
| Express keys 4 and 5 | `Ctrl` + `+` and `Ctrl` + `-` (zoom) |
| Express key 6 | `Space` (pan) |
| Express key 7 | `F6` |
| Express key 8 | `Ctrl` + `Shift` + `Alt` + `N` (new layer) |
| Express key 9 | `Ctrl` + `Alt` + `Z` (step back) |
| Express key 10 | Tap: `Ctrl` + `S` (save). Hold: next touch strip function |
| Media keys 1 to 6 | Mute, volume down, volume up, previous, play/pause, next |
| Media keys 7 and 8 | `Meta` + `Tab`, `Meta` + `D` |
| Touch strip | Scroll. Holding key 10 switches to zoom, then brush size |
| Lower pen button | Right click |
| Upper pen button | Middle click |

## Using the settings app

| Page | What it is for |
|---|---|
| Tablet | Click any key or the strip on the drawing to change what it does. Keys light up when pressed. |
| Pen | Pressure curve, smoothing, tilt, pen buttons, and a canvas to try them. |
| Mapping | Which screen the tablet covers, which part of the tablet is used, and rotation. |
| Settings | Theme, tray icon, notifications, and **Show advanced options**. |
| Profiles | *(advanced)* Several sets of settings, and which app uses which. |
| Diagnostics | *(advanced)* Live values and raw reports from the tablet. |

Changes are tried out on the tablet at once and kept when you press **Save**.

Settings are stored as plain TOML in `~/.config/inkdeck/`. Edits to these files apply when the file is saved.
A file with a mistake is reported with the exact setting at fault, and the previous version stays in use.

`inkdeckctl` does the same from a terminal: `inkdeckctl status`, `inkdeckctl profile list`,
`inkdeckctl set <path> <value>`, `inkdeckctl device release`.

## Troubleshooting

| Problem | Fix |
|---|---|
| The pen does nothing after the driver crashed | Unplug the tablet and plug it in again. |
| *Cannot open /dev/hidraw…* | Unplug the tablet and plug it in again, so the new permissions apply. |
| *The kernel driver `…` is using the tablet* | A newer kernel bound `hid-uclogic` to the HS611. Blacklist that module for this tablet. |
| Profiles do not switch with the app | This needs KDE Plasma. Elsewhere, switch with a key, the tray icon or `inkdeckctl`. |
| In Chrome, VS Code, Teams or other Chromium/Electron apps the pen cannot click and the cursor looks wrong | KDE Plasma 6.3+ sends pen input only to apps that support tablets, and these do not yet on Wayland. Every tablet driver is affected. Add `KWIN_WAYLAND_EMULATE_TABLET=1` to `~/.config/environment.d/tablet.conf` and log in again, so KDE turns the pen into a mouse for such apps. |
| You want the tablet back without Inkdeck | Settings → **Release the tablet**, or `inkdeckctl device release`. |

## Reporting a problem

[Open an issue](https://github.com/subhaan0804/huion-hs611-linux-driver/issues) and attach the driver's log from
this boot:

```sh
journalctl --user -u inkdeck -b --no-pager > inkdeck.log
```

If the problem does not show there, record a detailed log while it happens:

```sh
systemctl --user stop inkdeck
inkdeckd -v 2> inkdeck-debug.log    # make the problem happen, then press Ctrl+C
systemctl --user start inkdeck
```

The driver logs events such as the tablet connecting, a profile changing or an error, never each pen movement,
so logging costs nothing while you draw.

## Uninstall

| System | Command |
|---|---|
| Ubuntu, Debian | `sudo apt remove inkdeck` |
| Fedora, openSUSE | `sudo dnf remove inkdeck` |
| Arch and derivatives | `sudo pacman -R inkdeck` |

Your settings stay in `~/.config/inkdeck/`. Delete that folder to remove them too.

## Performance

Measured with recordings of a real HS611 on an 8-core machine running KDE Plasma:

| Measurement | Result |
|---|---|
| Processing one report | 0.1 µs on average |
| From reading a report to its output being ready | 3.8 µs on average, 33 µs at the 99th percentile |
| Wake-up delay, idle machine | 66 µs median |
| Wake-up delay, all cores busy | 66 µs median, 524 µs at the 99th percentile |
| CPU while drawing | about 0.2% of one core |
| CPU while idle | none |
| Memory | 9 MB |

The tablet sends a report every 4 ms, so the driver adds well under 1% to that.
`inkdeckd --stats` measures it on your own machine.

## Development

```sh
make check                    # format, lint and tests
cargo run -p inkdeck-gui      # the settings app (needs the driver running)
cargo run -p inkdeck-daemon -- --replay fixtures/keys.bin --dry-run --repeat --config /tmp/cfg --socket /tmp/s
```

`--dry-run` plays a recording through the real code and logs the output without creating devices.
`INKDECK_SCREENSHOTS=dir cargo test -p inkdeck-gui --test app screenshots` saves a picture of every page.
`--features pen-diagnostics` builds a driver that logs a summary of every pen stroke, for chasing input bugs.

| Crate | Role |
|---|---|
| `inkdeck-core` | All behaviour, with no I/O: protocol, profiles, pen pipeline, actions |
| `inkdeck-hw` | Access to the tablet over hidraw and USB |
| `inkdeck-daemon` | The driver, `inkdeckd`: device, control and desktop threads |
| `inkdeck-ipc` | The JSON protocol between the driver and its clients |
| `inkdeck-gui` | The settings app, `inkdeck` |
| `inkdeck-cli` | The command line tool, `inkdeckctl` |
| `inkdeck-probe` | Records how a tablet reports its controls |

The tablet's report format is documented in [docs/protocol.md](docs/protocol.md).
Releases are built by GitHub Actions when a `v*` tag is pushed.

## Support

Inkdeck is free and built in spare time. If it helps you, you can
[buy me a coffee](https://buymeacoffee.com/subhaan0804). Bug reports and pull requests are just as welcome.

## License

[MIT](LICENSE)

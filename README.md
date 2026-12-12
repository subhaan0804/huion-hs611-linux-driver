<div align="center">

<img src="dist/io.github.inkdeck.svg" width="96" alt="Inkdeck logo" />

# Inkdeck

**A Linux driver and settings app for the Huion HS611 graphics tablet.**<br />
Pen with pressure and tilt, ten express keys, the touch strip and eight media keys, on Wayland and X11.

[![CI](https://shieldcn.dev/github/ci/subhaan0804/huion-hs611-linux-driver.svg)](https://github.com/subhaan0804/huion-hs611-linux-driver/actions/workflows/ci.yml)
[![License](https://shieldcn.dev/github/license/subhaan0804/huion-hs611-linux-driver.svg?logo=lu:Scale)](LICENSE)
[![Platform](https://shieldcn.dev/badge/platform-Linux.svg?logo=linux)](#install)
[![Built with Rust](https://shieldcn.dev/badge/built_with-Rust.svg?logo=rust)](#development)
[![Sponsor](https://shieldcn.dev/badge/sponsor-Buy_Me_a_Coffee.svg?logo=buymeacoffee)](https://buymeacoffee.com/subhaan0804)

[**Install**](#install) &nbsp;·&nbsp; [Features](#features) &nbsp;·&nbsp; [Performance](#performance) &nbsp;·&nbsp; [Default controls](#default-controls) &nbsp;·&nbsp; [Troubleshooting](#troubleshooting) &nbsp;·&nbsp; [Report a bug](https://github.com/subhaan0804/huion-hs611-linux-driver/issues)

<img src="docs/screenshots/tablet.png" width="860" alt="The Tablet page: express keys and their actions, with the options for key 4 open" />

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/pen.png" width="420" alt="The Pen page: pressure curve, smoothing and pen buttons" /></td>
    <td align="center"><img src="docs/screenshots/mapping.png" width="420" alt="The Mapping page: screen and tablet area" /></td>
  </tr>
  <tr>
    <td align="center"><sub>Pressure and pen buttons</sub></td>
    <td align="center"><sub>Screen mapping</sub></td>
  </tr>
</table>

</div>

Tested daily with a real HS611 on KDE Plasma (Wayland). This is an independent project, not made or endorsed by
Huion.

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
| Wayland | – | – | Yes | No (X11 only) | **Yes** |

## Performance

Measured in December 2026 on a 4-core, 8-thread desktop (i3-10105) running KDE Plasma:

| Measurement | Result |
|---|---|
| Processing one report | under 0.1 µs |
| From reading a report to its output being ready | 2 to 4 µs on average, at most 33 µs at the 99th percentile |
| Wake-up delay, typical (median) | under 0.14 ms, idle or with all cores busy |
| Wake-up delay, 99th percentile | usually under 5 ms; 17 ms in the worst run |
| CPU while drawing | about 0.2% of one core |
| CPU while idle | too little to measure over 60 s |
| Memory, background driver | 9 MB |
| Memory, settings app while open | about 100 MB |

Timing and drawing CPU come from replaying recordings of a real HS611 without writing to the virtual devices. The
tablet sends a report every 4 ms. `inkdeckd --stats` measures the driver on your own machine.

## Install

Packages for x86_64 are on the [latest release](https://github.com/subhaan0804/huion-hs611-linux-driver/releases/latest) page.
They set up access to the tablet and start the driver at every login.

**Ubuntu 22.04+, Debian 12+, Linux Mint, Pop!_OS:** download the `.deb`, then run this in the folder that holds it:

```sh
sudo apt install ./inkdeck_*.deb
```

**Fedora:** download the `.rpm`, then:

```sh
sudo dnf install ./inkdeck-*.rpm
```

**Arch, CachyOS, Manjaro, EndeavourOS:** there is no AUR package yet, so build it from the checkout. You need Git and
Rust 1.95 or newer.

```sh
git clone https://github.com/subhaan0804/huion-hs611-linux-driver.git
cd huion-hs611-linux-driver/dist
makepkg -si
```

<details>
<summary><b>Other distributions, or building from source by hand</b></summary>
<br />

You need Git, Rust 1.95 or newer and systemd. On Debian and Ubuntu, also install the build libraries:
`sudo apt install build-essential pkg-config libudev-dev`.

```sh
git clone https://github.com/subhaan0804/huion-hs611-linux-driver.git
cd huion-hs611-linux-driver
cargo build --release --locked
sudo install -Dm755 -t /usr/bin target/release/{inkdeck,inkdeckd,inkdeckctl,inkdeck-probe}
sudo install -Dm644 -t /usr/lib/systemd/user dist/inkdeck.service
sudo install -Dm644 -t /usr/share/applications dist/io.github.inkdeck.desktop
sudo install -Dm644 -t /usr/share/icons/hicolor/scalable/apps dist/io.github.inkdeck.svg
sudo sh dist/install-udev.sh    # access to the tablet; unplug and replug it afterwards
systemctl --user daemon-reload
systemctl --user enable inkdeck
```

</details>

### Start it

The driver starts by itself at every login. To start it now:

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

Run the line for your system: `sudo pacman -R inkdeck`, `sudo apt remove inkdeck` or `sudo dnf remove inkdeck`.

<details>
<summary><b>If you installed by hand</b></summary>
<br />

```sh
systemctl --user disable --now inkdeck
sudo rm /usr/bin/{inkdeck,inkdeckd,inkdeckctl,inkdeck-probe} \
  /usr/lib/systemd/user/inkdeck.service \
  /usr/share/applications/io.github.inkdeck.desktop \
  /usr/share/icons/hicolor/scalable/apps/io.github.inkdeck.svg \
  /etc/udev/rules.d/70-inkdeck.rules /etc/modules-load.d/inkdeck.conf
```

</details>

Your settings stay in `~/.config/inkdeck/`. Delete that folder to remove them too.

## Development

<details>
<summary><b>Build, test and crate layout</b></summary>
<br />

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

</details>

## License

[![License: MIT](https://shieldcn.dev/github/license/subhaan0804/huion-hs611-linux-driver.svg?logo=lu:Scale)](LICENSE)

Inkdeck is released under the [MIT License](LICENSE). You can use, change and share it, including in commercial work,
as long as you keep the copyright notice. The settings app includes the Fira Sans font, under the
[SIL Open Font License](crates/inkdeck-gui/fonts/OFL.txt).

## Support

Inkdeck is free and built in spare time. Bug reports and pull requests are always welcome, and if the driver helps you out, you can support the project below:

<p align="center">
  <a href="https://buymeacoffee.com/subhaan0804">
    <img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="60" />
  </a>
</p>

## Star History

<a href="https://www.star-history.com/#subhaan0804/huion-hs611-linux-driver&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=subhaan0804/huion-hs611-linux-driver&type=Date&theme=dark" />
    <img src="https://api.star-history.com/svg?repos=subhaan0804/huion-hs611-linux-driver&type=Date" alt="Star history of this repository" />
  </picture>
</a>

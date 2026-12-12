# Other Linux drivers and the HS611

Tested 2026-12-10 and re-checked 2026-12-12 on CachyOS, kernel 7.3.6, KDE Plasma (Wayland), HS611 firmware `HUION_T19c_260128`
(USB ID `256c:006f`). The other drivers ran or were built in throwaway containers, and none was installed on the host.

| | Kernel `hid-uclogic` | DIGImend | OpenTabletDriver 0.6.8.1 | Inkdeck |
|---|---|---|---|---|
| Recognises the HS611 | No. `256c:006f` is not in the ID table, upstream master included, so the tablet falls back to `hid-generic` | Yes (`HUION_TABLET4`) | Yes (matches `HUION_T19c`) | Yes |
| Installs on a current kernel | built in | **No.** Fails to build on 6.15+ (`del_timer_sync` was removed). Last commit Jan 2025 | yes, needs the .NET runtime | yes, one native binary |
| Pen position, pressure, tilt | — | not tested live (it would mean loading a kernel module) | works | works |
| 2 pen buttons | — | — | works | works, remappable |
| 10 express keys | — | — | work, remappable | work, remappable |
| Touch strip | — | has generic strip code, untested | **misread as express keys 9 and 10** (see below) | works, remappable |
| 8 media keys | fixed functions through `hid-generic` | — | **not handled**: they pass through `hid-generic` with fixed functions and can't be remapped | remappable |
| Per-app profiles | — | — | no (presets only) | yes (KWin) |
| Memory of the background process, idle (resident) | — | — | 70 MB | 9 MB |
| System changes needed | — | DKMS kernel module | udev rule, USB access, blocks `hid_uclogic` and `wacom` through modprobe | udev rule |

Notes from the OpenTabletDriver run (two runs; the second was guided and timestamped, with raw reports recorded):
* Touch strip: the strip sends report `0xF0` with its position (1 to 8, or 0 when the finger lifts) in byte 5. OTD's
  UCLogic parser reads that byte as express-key bits 8 and 9, so positions 1, 3, 5 and 7 press express key 9 and
  positions 2, 3, 6 and 7 press express key 10. Sliding the strip for 12 s pressed key 9 47 times and key 10 25 times.
  Whatever is bound to those keys fires while the strip is in use. A third, focused run confirmed it: express key 9
  sends `e0 … 00 01` and the strip's top end sends `f0 … 00 01`, and OTD gave both the same output (key 9). Tapping
  the strip's top end pressed key 9 five times, the bottom end (position 8) did nothing, and one slide pressed key 9
  four times and key 10 twice.
* Media keys, in order: mute, volume down, volume up, previous, play/pause, next, Meta+Tab, Meta+D. All eight came from
  the kernel's `hid-generic` keyboard (hidraw2), never from OTD, so they keep these fixed functions.
* Its virtual pen sent "pen in range" once and never "out of range" during the whole session.
* It must read USB string descriptors through `/dev/bus/usb`, not only hidraw.

## Re-checks on 2026-12-12

* **Touch strip in OpenTabletDriver.** The parser built from the `v0.6.8.1` release source was given the strip reports
  in `fixtures/strip.bin`. It reported these express keys for strip positions 1 to 8: 9; 10; 9+10; 11; 9+11; 10+11;
  9+10+11; 12. The tablet has ten keys, so only 9 and 10 have any effect.
* **DIGImend** (last commit 2025-01-02) still fails to build, on kernel 7.3.8, at `del_timer_sync`.
* **Kernel.** `hid-uclogic` in the upstream master branch lists Huion IDs `006d` and `006e`, not `006f`.
* **Memory and idle CPU.** With the tablet connected, `inkdeckd` used 9.4 MB resident (6.8 MB proportional) and
  OpenTabletDriver's daemon 69.9 MB (66.4 MB). Neither used measurable CPU over 60 idle seconds. CPU use while drawing
  and latency were not compared.

## Huion's official Linux driver (inspected, not run)

Version 15.0.0.175, the `tar.xz` package from Huion's server, unpacked and read without installing it.

* It includes files for the HS611 (`HUION_T19c`).
* Its install guide lists Ubuntu as the only supported system.
* It ships only Qt's X11 (`xcb`) display plugin, and `install.sh` edits the GDM settings to turn Wayland off and make
  X11 the default session. It does not do this for other login managers.
* `install.sh` also makes `/usr/lib/huiontablet` writable by every user, and its udev rules do the same for
  `/dev/uinput`, `/dev/uhid` and every USB device with Huion's vendor ID.
* How it behaves with the tablet was not tested. It is closed source.

### What its users report

Collected in December 2026 and not checked by this project. None of these reports is about the HS611 itself.

* AUR package `huiontablet`: 15.0.0.162, flagged out of date; Huion's current release is 15.0.0.175. Each release targets
  particular models, and the download page always serves the newest for Linux, so older tablets can get a version that
  does not speak their protocol.
* "Almost totally non-functional" on an Inspiroy 2 S (Jan 2025): mapping and button bindings had no effect. Its udev
  rules break `xsetwacom` until it is uninstalled.
* Closed source; the files under `/usr/lib/huiontablet` need `chown` to the user after install.
* KDE bug 509940: on Wayland, pen right-click emulation and buttons do nothing (H1161).

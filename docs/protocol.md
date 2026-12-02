# Protocol notes

Status: **nothing here has been checked against a real tablet.** The values come from the Linux kernel's
`hid-uclogic` driver, OpenTabletDriver's HS611 configuration and the libwacom description of the HS611.
`docs/capture-session.md` says how to check them.

## What is established on this machine

Read from sysfs and `lsusb` on 2026-11-15.

* USB ID `256c:006f`. `bcdDevice` 1.12. No serial number.
* Three HID interfaces, all bound to `hid-generic`. `hid-uclogic` does not match this ID.
  * 0: vendor page `0xFF00`, report ID `0x08`, 12 bytes.
  * 1: digitizer, report ID `0x0A`, X max 51680, Y max 32300, pressure max 8191, tilt -127..127.
  * 2: keyboard (report ID `0x03`) and consumer control (report ID `0x01`).
* In this normal mode the side keys type fixed shortcuts. This is why the desktop cannot offer more.

## Captured on 2026-12-02

Firmware ID: `HUION_T19c_260128`, which matches the assumed `HUION_T19c_` prefix.

In the tablet's normal mode, each side key sends a keyboard report on interface 2 (report ID `3`, byte 1
modifiers, byte 2 the key). From an interrupted capture, keys pressed top to bottom, so the order is
assumed from the order of pressing:

| Key | Report | Meaning |
|---|---|---|
| 1 | `03 00 05` | B |
| 2 | `03 00 30` | ] |
| 3 | `03 00 2f` | [ |
| 4 | `03 01 57` | Ctrl + Keypad + |
| 5 | `03 01 56` | Ctrl + Keypad - |
| 6 | `03 00 2c` | Space |
| 7 | `03 00 3f` | F6 |
| 8 | `03 07 11` | Ctrl + Shift + Alt + N |
| 9 | `03 05 1d` | Ctrl + Alt + Z |
| 10 | not captured | |

Modifier byte: `01` Ctrl, `02` Shift, `04` Alt. These look like Photoshop's defaults for brush, brush size, zoom, pan, and so on.
That recording was lost when Ctrl + Alt + Z suspended the terminal job, and the tool was changed so that it now holds the keys
while recording in normal mode.

## Assumed, not yet checked

| What | Assumed value | Source | Where it is used |
|---|---|---|---|
| Reading string descriptor 200 switches to vendor mode | yes | kernel, huion-switcher | `usb.rs` |
| Firmware ID, string 201 | starts with `HUION_T19c_` | OpenTabletDriver | `usb.rs`, refuses other firmware |
| Parameter block layout | X max at byte 2, Y at 5 (24-bit), pressure at 8, resolution at 10 | kernel | `protocol::decode_params` |
| Report type is byte 1 | `0xE0` keys, `0xF0` strip, other pen | kernel | `devices/hs611.toml` |
| Pen fields | X: bytes 2-3 and 8; Y: bytes 4-5 and 9; pressure 6-7; tilt 10-11 | OpenTabletDriver | `protocol::parse_report` |
| Pen flags (byte 1) | `0x80` in range, `0x01` tip, `0x02` lower, `0x04` upper | OpenTabletDriver | `devices/hs611.toml` |
| Tilt Y is flipped | yes | kernel | `devices/hs611.toml` |
| Press key bitmap | bytes 4-6, key 1 at the top is bit 0 | kernel reads 20 bits | `devices/hs611.toml` |
| Strip | byte 5, 1 to 8, 0 when lifted | kernel | `devices/hs611.toml` |
| The pen never reports leaving | a 100 ms timeout stands in | kernel `inrange = NONE` | `Driver::tick` |
| Media keys | **unknown** | none | all `media*` are `unmapped` |
| Physical positions of the media keys | estimated | none | drawing only |

Positions of the ten side keys and the strip come from libwacom's drawing of this model.
The tablet's own description says the side keys are lettered A to J from top to bottom.

## If the capture disagrees

The capture wins. Change the value in `devices/hs611.toml`. Anything that changes the layout of
a report needs a change to `protocol::parse_report` as well, and a new test with a real report.

## Open questions

1. How do the media keys report in vendor mode?
   * In the key bitmap: set `source = { type = "bit", bit = N }` for each one.
   * As key events on interface 2: set `source = { type = "evdev", code = N }`. The driver then
     opens that interface exclusively, so the desktop does not also act on them. That code path has not
     run on a real device.
2. Does a USB reset bring back the normal mode, or does the tablet have to be replugged?
3. What does each key do in the tablet's normal mode? The starter profile uses common drawing shortcuts until this is known.
4. Does libinput accept the virtual pen when it carries the tablet's own USB IDs?
   If it does not, change `BusType` and the IDs in `uinput.rs::create_pen`.
5. Does KWin's `mapToWorkspace` make the pen cover the whole desktop? If not, the fallback is
   `outputName` and `outputArea`, set when the mapping changes (`desktop/kwin.rs`).

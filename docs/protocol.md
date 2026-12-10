# Protocol notes

Everything below marked **confirmed** was checked against recordings of a real HS611 made on 2026-12-02
(firmware `HUION_T19c_260128`). The recordings are in `fixtures/`, and `crates/inkdeck-hw/tests/fixtures.rs`
fails if the description or the code drifts from them. The rest comes from other drivers' source code.

## Modes

* **Normal mode** (after plugging in): three HID interfaces, all bound to `hid-generic`. Interface 1 is the pen.
  Interface 2 is a keyboard (report ID `3`) and a consumer control (report ID `1`). The side keys type fixed
  shortcuts. The touch strip sends nothing. *Confirmed.*
* **Vendor mode** (after reading USB string descriptor 200): the pen, the ten side keys and the strip all report on
  interface 0 as 12-byte reports with ID `8`. Interface 1 is silent and the side keys no longer appear on interface 2.
  *Confirmed.*
* The **eight media keys** are unchanged in vendor mode: they still arrive on interface 2. They are not
  programmable on the tablet, so the daemon grabs interface 2 and turns them into controls. *Confirmed.*

## The parameter block (confirmed)

String descriptor 200 returns `13 03 e0 c9 00 2c 7e 00 ff 1f d8 13 03 0a 00 01 04 3c 3e`. X max is `0x00c9e0` = 51680, Y max is
`0x007e2c` = 32300, pressure max is `0x1fff` = 8191 and the resolution is `0x13d8` = 5080 lines per inch. These equal the values
in the device file. The recordings' pen X stayed below about 41000 only because the right part of the tablet was not used.

## Reports on interface 0 (confirmed)

Byte 0 is the report ID `8`. Byte 1 is the type.

| Type (byte 1) | Meaning | Fields |
|---|---|---|
| `0xE0` | Side keys | bytes 4 to 6: one bit per key. Key 1 (top) is bit 0, key 10 (bottom) is bit 9. |
| `0xF0` | Touch strip | byte 5: position 1 (left) to 8 (right), `0` when the finger lifts. |
| otherwise | Pen | see below |

Pen, byte 1 as flags: `0x80` in range, `0x01` tip, `0x02` lower button, `0x04` upper button. Seen: `0x00` (left range),
`0x80`, `0x81`, `0x82`, `0x83`, `0x84`, `0x85`. X is bytes 2 and 3 (and 8 as the high byte), Y is bytes 4 and 5
(and 9), pressure is bytes 6 and 7, tilt X and Y are bytes 10 and 11 as signed values. Byte 8 and 9 were always `0`.

With the pen hovering near the touch strip, the tablet sometimes sends a pen report (flags `0x80`) whose
bytes 2 to 9 are the strip's `01 01 00 <position> 00 00 00 00` instead of coordinates, e.g.
`08 80 01 01 00 08 00 00 00 00 1e 05` (recorded 2026-12-10, 3 in about 5700 pen reports). Read as a pen it puts the cursor
in the top-left corner, so the parser drops it.

The pen reports about 250 times a second, and sends a report when it leaves range, so the daemon's 100 ms
timeout is only a backstop. Pressure reached 7683 of 8191, tilt reached about ±60.

## Normal-mode shortcuts (confirmed)

Interface 2, report ID `3`, byte 1 the modifiers (`01` Ctrl, `02` Shift, `04` Alt, `08` Meta), byte 2 the key.
These look like Photoshop's defaults.

| Key | Shortcut | | Key | Shortcut |
|---|---|---|---|---|
| 1 | B | | 6 | Space |
| 2 | ] | | 7 | F6 |
| 3 | [ | | 8 | Ctrl + Shift + Alt + N |
| 4 | Ctrl + Keypad + | | 9 | Ctrl + Alt + Z |
| 5 | Ctrl + Keypad - | | 10 | Ctrl + S |

Key 10 is Ctrl + S by elimination and from the second recording. The starter profile gives each key this function.

## Media keys, left to right (confirmed)

Consumer-control reports (ID `1`): mute `0xE2`, volume down `0xEA`, volume up `0xE9`, previous `0xB6`,
play/pause `0xCD`, next `0xB5`. The last two send keyboard reports (ID `3`): Meta + Tab (`08 2B`) and
Meta + D (`08 07`). The device file maps them by the Linux key code that the kernel makes of these:
`KEY_MUTE`, `KEY_VOLUMEDOWN`, `KEY_VOLUMEUP`, `KEY_PREVIOUSSONG`, `KEY_PLAYPAUSE`, `KEY_NEXTSONG`, and `KEY_TAB` and
`KEY_D` for the last two (the Meta key is ignored, because the control already stands for the pair).
The mapping of usages to key codes is the kernel's standard one but has not been read from a live device.

## Still open

1. **Whether a USB reset brings back normal mode** without replugging. The tool sends one at the end; the pen working
   afterwards has not been confirmed yet.
2. **Tilt Y direction.** The kernel flips it; the description does the same. It can only be checked by drawing.
3. **Whether libinput accepts the virtual pen** with the tablet's own USB IDs. If not, change `uinput.rs::create_pen`.
4. **Whether KWin's `mapToWorkspace`** makes the pen cover the whole desktop. If not, set `outputName` and
   `outputArea` when the mapping changes (`desktop/kwin.rs`).
5. **Positions of the media keys** in the drawing are estimated, and the labels printed on them are unknown.

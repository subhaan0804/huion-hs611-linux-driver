# Capture session

About ten minutes with the tablet. It answers the questions that no document answers, and
it turns `devices/hs611.toml` from provisional to checked.

The session was run on 2026-12-02, and its results are in `docs/protocol.md`. Only the parameter block and
the reset behaviour are still open: run `cargo run -p inkdeck-probe -- switch` and note what it prints.

## Before you start

1. Install the permission rule, once: `sudo dist/install-udev.sh`. Then unplug the tablet and plug it in again.
2. Check access: `cargo run -p inkdeck-probe -- list` shows three interfaces, and
   `cargo run -p inkdeck-probe -- info` prints a firmware ID that starts with `HUION_T19c_`.
   If the ID is different, stop and send it: the report layout may differ too.
3. Stop the driver if it is running: `systemctl --user stop inkdeck`.

## The session

```
cargo run -p inkdeck-probe -- guide
```

It asks you to press Enter before each recording and says what to do. Part 1 records the
tablet in its normal mode. The tool holds the tablet's keys while it records, so they type nothing.
Part 2 switches the tablet to vendor mode. The pen does not move the cursor until the
session ends, because the tool restores the normal mode when it finishes, fails or is
stopped with Ctrl+C. If it ever does not, unplug the tablet and plug it in again.

When it is done it prints a summary of every recording, and two questions it cannot answer itself:

* Does the pen move the cursor again right after the session, without replugging?
* Which symbol is printed on each media key, from left to right?

## What to send back

The files in `fixtures/` and the answers to those two questions. With them:

| Unknown | Where the answer shows |
|---|---|
| Which bit is each press key | `keys.bin`: "key bits in the order pressed" |
| How the media keys report | `media.bin` (and `firmware-media.bin`): bits on interface 0, or events on interface 2 |
| Strip range and direction | `strip.bin`: the positions of each touch |
| Whether interfaces 1 and 2 go silent | `pen-*.bin`: report counts per interface |
| The report rate | `pen-pressure.bin`: reports per second |
| What each key does in normal mode | `firmware-keys.bin`, interface 2 |

Then fill in `devices/hs611.toml`, write the results into `docs/protocol.md`, and set `provisional = false`.

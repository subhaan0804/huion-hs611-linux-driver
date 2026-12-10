#!/bin/sh
# Runs as root after the package is installed or upgraded. Makes the tablet usable without a replug
# or a restart, and starts the driver for every user at their next login.

modprobe uinput 2>/dev/null || true
if command -v udevadm >/dev/null; then
    udevadm control --reload || true
    udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput || true
    udevadm trigger --action=change --subsystem-match=hidraw || true
    udevadm trigger --action=change --subsystem-match=usb --attr-match=idVendor=256c || true
fi
systemctl --global enable inkdeck.service >/dev/null 2>&1 || true

cat <<'EOF'
Inkdeck is installed. It starts by itself at your next login.
To start it now:  systemctl --user start inkdeck
EOF
exit 0

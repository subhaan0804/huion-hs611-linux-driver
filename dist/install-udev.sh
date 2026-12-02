#!/bin/sh
# Gives the user at the computer access to the tablet and to uinput. Run it with sudo.
#
# To undo it, delete the two files it installs and restart the computer.
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Run this with sudo: sudo $0" >&2
    exit 1
fi

dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)

install -Dm644 "$dir/70-inkdeck.rules" /etc/udev/rules.d/70-inkdeck.rules
install -Dm644 "$dir/inkdeck-modules.conf" /etc/modules-load.d/inkdeck.conf

modprobe uinput
udevadm control --reload
# Only the devices that the rules are about.
udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput
udevadm settle

echo "Installed. Now unplug the tablet and plug it in again."

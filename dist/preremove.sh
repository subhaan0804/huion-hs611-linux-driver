#!/bin/sh
# Runs as root before the package is removed. Upgrades also call it on some systems, and enabling
# again afterwards is harmless, so it only stops future automatic starts.
case "${1:-}" in
    upgrade|1) exit 0 ;; # deb passes "upgrade", rpm passes the number of versions left
esac
systemctl --global disable inkdeck.service >/dev/null 2>&1 || true
exit 0

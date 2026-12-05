#!/bin/sh
# Remove the driver and restart coreaudiod. Run with sudo.
set -eu
if [ "$(id -u)" -ne 0 ]; then
    echo "run with sudo: sudo $0" >&2
    exit 1
fi
HERE=$(cd "$(dirname "$0")" && pwd)
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$HERE/../../../branding.toml" "$1" "$2"; }
rm -rf "/Library/Audio/Plug-Ins/HAL/$(brand identity driver_bundle_name)"
killall coreaudiod || true

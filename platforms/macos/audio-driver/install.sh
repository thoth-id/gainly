#!/bin/sh
# Install the driver and restart coreaudiod. Run with sudo.
# Restarting coreaudiod drops audio for about a second.
set -eu
if [ "$(id -u)" -ne 0 ]; then
    echo "run with sudo: sudo $0" >&2
    exit 1
fi
HERE=$(cd "$(dirname "$0")" && pwd)
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$HERE/../../../branding.toml" "$1" "$2"; }
NAME=$(brand identity driver_bundle_name)
cd "$HERE"
BUNDLE="build/$NAME"
DEST=/Library/Audio/Plug-Ins/HAL
[ -d "$BUNDLE" ] || { echo "$BUNDLE not found: run build.sh first" >&2; exit 1; }
mkdir -p "$DEST"
rm -rf "$DEST/$NAME"
cp -R "$BUNDLE" "$DEST/"
chown -R root:wheel "$DEST/$NAME"
killall coreaudiod || true

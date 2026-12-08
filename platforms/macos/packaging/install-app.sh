#!/bin/sh
# Installs the built app to /Applications and runs it at login. No sudo for an admin user.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
TEMPLATE="$HERE/generated/launchagent.plist"
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$HERE/../../../branding.toml" "$1" "$2"; }
PRODUCT=$(brand display product_name)
ID=$(brand identity app_bundle_id)
SUPPORT=$(brand identity support_dir_name)
SRC="$HERE/build/$PRODUCT.app"
DEST="/Applications/$PRODUCT.app"
OLD_DEST="$HOME/Applications/$PRODUCT.app"
AGENT="$HOME/Library/LaunchAgents/$ID.plist"
LOGDIR="$HOME/Library/Logs/$SUPPORT"
DOMAIN="gui/$(id -u)"

[ -d "$SRC" ] || { echo "missing $SRC, run build-app.sh first" >&2; exit 1; }
if [ -d "$DEST" ] && [ ! -O "$DEST" ]; then
    echo "$DEST belongs to $(stat -f %Su "$DEST") (installed by the pkg): update it with build-pkg.sh and the new pkg" >&2
    exit 1
fi

echo "stop   $DOMAIN/$ID (if loaded)"
launchctl bootout "$DOMAIN/$ID" 2>/dev/null || true
# bootout returns before the old instance is gone; bootstrapping then fails with error 5.
i=0
while launchctl print "$DOMAIN/$ID" >/dev/null 2>&1 && [ "$i" -lt 50 ]; do
    sleep 0.2
    i=$((i + 1))
done

echo "copy   $SRC -> $DEST"
if [ -d "$OLD_DEST" ]; then
    echo "remove $OLD_DEST (moved to /Applications)"
    rm -rf "$OLD_DEST"
fi
rm -rf "$DEST" || { echo "cannot replace $DEST: permission denied" >&2; exit 1; }
cp -R "$SRC" "$DEST" || { echo "cannot copy to /Applications: permission denied" >&2; exit 1; }

echo "create $LOGDIR"
mkdir -p "$LOGDIR"

echo "write  $AGENT"
mkdir -p "$HOME/Library/LaunchAgents"
sed -e "s|__HOME__|$HOME|g" "$TEMPLATE" > "$AGENT"

echo "load   $AGENT"
launchctl bootstrap "$DOMAIN" "$AGENT"
echo "done"

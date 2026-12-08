#!/bin/sh
# Removes the app and its LaunchAgent. Pass --purge to also remove state and logs.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$HERE/../../../branding.toml" "$1" "$2"; }
PRODUCT=$(brand display product_name)
ID=$(brand identity app_bundle_id)
SUPPORT=$(brand identity support_dir_name)
AGENT="$HOME/Library/LaunchAgents/$ID.plist"
DOMAIN="gui/$(id -u)"

echo "stop   $DOMAIN/$ID (if loaded)"
launchctl bootout "$DOMAIN/$ID" 2>/dev/null || true

echo "remove $AGENT"
rm -f "$AGENT"

for app in "/Applications/$PRODUCT.app" "$HOME/Applications/$PRODUCT.app"; do
  [ -d "$app" ] || continue
  echo "remove $app"
  rm -rf "$app"
done

if [ "${1:-}" = "--purge" ]; then
  echo "remove $HOME/Library/Application Support/$SUPPORT"
  rm -rf "$HOME/Library/Application Support/$SUPPORT"
  echo "remove $HOME/Library/Logs/$SUPPORT"
  rm -rf "$HOME/Library/Logs/$SUPPORT"
else
  echo "kept   $HOME/Library/Application Support/$SUPPORT (use --purge to remove state and logs)"
fi
echo "done"

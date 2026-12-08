#!/bin/sh
# Removes what the pkg installed: app, HAL driver, LaunchAgent, Stream Deck plugin
# and the pkg receipt. Pass --purge to also remove state and logs. Run with sudo.
# build-app.sh copies it into the app's Resources and fills the __NAME__ placeholders.
set -eu

ID="__ID__"
SUPPORT="__SUPPORT__"
PLUGIN="__PLUGIN__"
APP="/Applications/__PRODUCT__.app"
DRIVER="/Library/Audio/Plug-Ins/HAL/__DRIVER__"

if [ "$(id -u)" -ne 0 ]; then
    echo "run with sudo: sudo \"$0\"" >&2
    exit 1
fi
USER_NAME=${SUDO_USER:-$(stat -f %Su /dev/console)}
USER_ID=$(id -u "$USER_NAME")
USER_HOME=$(dscl . -read "/Users/$USER_NAME" NFSHomeDirectory | awk '{print $2}')
AGENT="$USER_HOME/Library/LaunchAgents/$ID.plist"

echo "stop   gui/$USER_ID/$ID (if loaded)"
launchctl bootout "gui/$USER_ID/$ID" 2>/dev/null || true
echo "remove $AGENT"
rm -f "$AGENT"

plugin_dir="$USER_HOME/Library/Application Support/com.elgato.StreamDeck/Plugins/$PLUGIN.sdPlugin"
if [ -d "$plugin_dir" ]; then
    echo "remove $plugin_dir (restart Stream Deck to drop its keys)"
    rm -rf "$plugin_dir"
fi

if [ -d "$DRIVER" ]; then
    echo "remove $DRIVER"
    rm -rf "$DRIVER"
    echo "restart coreaudiod"
    killall coreaudiod 2>/dev/null || true
fi

for receipt in "$ID.pkg" "$ID.login.pkg" "$ID.streamdeck.pkg"; do
    if pkgutil --pkg-info "$receipt" >/dev/null 2>&1; then
        echo "forget pkg receipt $receipt"
        pkgutil --forget "$receipt" >/dev/null
    fi
done

if [ "${1:-}" = "--purge" ]; then
    echo "remove $USER_HOME/Library/Application Support/$SUPPORT"
    rm -rf "$USER_HOME/Library/Application Support/$SUPPORT"
    echo "remove $USER_HOME/Library/Logs/$SUPPORT"
    rm -rf "$USER_HOME/Library/Logs/$SUPPORT"
    echo "reset  privacy permissions for $ID"
    sudo -u "$USER_NAME" tccutil reset All "$ID" >/dev/null || true
else
    echo "kept   $USER_HOME/Library/Application Support/$SUPPORT (use --purge to remove state and logs)"
fi

# Last, because this script lives inside the app.
echo "remove $APP"
rm -rf "$APP"
echo "done"

#!/bin/sh
# Builds build/dist/<product_name>-<version>.pkg and the Stream Deck plugin file next to it.
# The installer lets the user pick components: the app and HAL driver (required), "Start at
# login" (the LaunchAgent) and the Stream Deck plugin. The pkg is signed only when a
# "Developer ID Installer" identity is in the keychain; it is not notarized yet (ADR-0012).
# Pass --no-build to reuse the app and driver already built.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$ROOT/branding.toml" "$1" "$2"; }
PRODUCT=$(brand display product_name)
ID=$(brand identity app_bundle_id)
SUPPORT=$(brand identity support_dir_name)
DRIVER=$(brand identity driver_bundle_name)
PLUGIN=$(brand identity streamdeck_plugin_uuid)
VERSION=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$HERE/generated/Info.plist")
MIN_OS=$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' "$HERE/generated/Info.plist")

WORK="$HERE/build/pkg"
DIST="$HERE/build/dist"
PKG="$DIST/$PRODUCT-$VERSION.pkg"
PLUGIN_FILE="$DIST/$PRODUCT.streamDeckPlugin"

if [ "${1:-}" != "--no-build" ]; then
    "$HERE/build-app.sh"
    "$ROOT/platforms/macos/audio-driver/build.sh"
fi

rm -rf "$WORK"
mkdir -p "$WORK/root/Applications" "$WORK/root/Library/Audio/Plug-Ins/HAL" "$WORK/components" "$DIST"

(cd "$ROOT" && mise exec -- pnpm --filter @app/streamdeck build)
rm -f "$DIST/$PLUGIN.streamDeckPlugin" "$PLUGIN_FILE"
(cd "$ROOT/apps/streamdeck" && mise exec -- pnpm exec streamdeck pack "$PLUGIN.sdPlugin" --output "$DIST" --no-update-check --no-file-list)
mv "$DIST/$PLUGIN.streamDeckPlugin" "$PLUGIN_FILE"

scripts() {
    mkdir -p "$WORK/scripts/$1"
    for script in "$HERE/pkg/$1"/*; do
        sed -e "s|__ID__|$ID|g" -e "s|__SUPPORT__|$SUPPORT|g" -e "s|__DRIVER__|$DRIVER|g" \
            -e "s|__PRODUCT__|$PRODUCT|g" "$script" > "$WORK/scripts/$1/$(basename "$script")"
        chmod 755 "$WORK/scripts/$1/$(basename "$script")"
    done
}
scripts app
scripts login
scripts streamdeck
cp "$HERE/generated/launchagent.plist" "$WORK/scripts/login/launchagent.plist"
cp "$PLUGIN_FILE" "$WORK/scripts/streamdeck/"

ditto "$HERE/build/$PRODUCT.app" "$WORK/root/Applications/$PRODUCT.app"
ditto "$ROOT/platforms/macos/audio-driver/build/$DRIVER" "$WORK/root/Library/Audio/Plug-Ins/HAL/$DRIVER"

# Relocatable bundles make Installer update any other copy with the same bundle ID, such as
# the one in build/, instead of writing /Applications. Version checks would skip reinstalling
# a build whose CFBundleVersion did not change.
pkgbuild --analyze --root "$WORK/root" "$WORK/components.plist" >/dev/null
i=0
while /usr/libexec/PlistBuddy -c "Print :$i" "$WORK/components.plist" >/dev/null 2>&1; do
    for key in BundleIsRelocatable BundleIsVersionChecked; do
        /usr/libexec/PlistBuddy -c "Delete :$i:$key" "$WORK/components.plist" 2>/dev/null || true
        /usr/libexec/PlistBuddy -c "Add :$i:$key bool false" "$WORK/components.plist"
    done
    i=$((i + 1))
done

pkgbuild --root "$WORK/root" --component-plist "$WORK/components.plist" --scripts "$WORK/scripts/app" \
    --identifier "$ID.pkg" --version "$VERSION" --install-location / "$WORK/components/app.pkg"
pkgbuild --nopayload --scripts "$WORK/scripts/login" \
    --identifier "$ID.login.pkg" --version "$VERSION" "$WORK/components/login.pkg"
pkgbuild --nopayload --scripts "$WORK/scripts/streamdeck" \
    --identifier "$ID.streamdeck.pkg" --version "$VERSION" "$WORK/components/streamdeck.pkg"

# Shown in the installer's Customize step. The app is required; the Stream Deck plugin
# starts selected only when the Stream Deck app is installed.
cat > "$WORK/distribution.xml" <<EOF
<?xml version="1.0" encoding="utf-8"?>
<installer-gui-script minSpecVersion="2">
    <title>$PRODUCT</title>
    <options customize="always" require-scripts="true" hostArchitectures="arm64"/>
    <domains enable_anywhere="false" enable_currentUserHome="false" enable_localSystem="true"/>
    <allowed-os-versions><os-version min="$MIN_OS"/></allowed-os-versions>
    <script><![CDATA[
function hasStreamDeck() {
    return system.files.fileExistsAtPath('/Applications/Elgato Stream Deck.app');
}
    ]]></script>
    <choices-outline>
        <line choice="app"/>
        <line choice="login"/>
        <line choice="streamdeck"/>
    </choices-outline>
    <choice id="app" title="$PRODUCT" description="The app and its audio driver (Virtual Chat, Virtual Stream, Virtual Output). Required." enabled="false" selected="true">
        <pkg-ref id="$ID.pkg"/>
    </choice>
    <choice id="login" title="Start at login" description="Start $PRODUCT now and every time you log in. Without it, open $PRODUCT from Applications when you need it.">
        <pkg-ref id="$ID.login.pkg"/>
    </choice>
    <choice id="streamdeck" title="Stream Deck plugin" description="Keys and dials for $PRODUCT in the Stream Deck app, which asks you to confirm. Needs the Stream Deck app; you can also install $PRODUCT.streamDeckPlugin later." start_selected="hasStreamDeck()">
        <pkg-ref id="$ID.streamdeck.pkg"/>
    </choice>
    <pkg-ref id="$ID.pkg" version="$VERSION" onConclusion="none">app.pkg</pkg-ref>
    <pkg-ref id="$ID.login.pkg" version="$VERSION" onConclusion="none">login.pkg</pkg-ref>
    <pkg-ref id="$ID.streamdeck.pkg" version="$VERSION" onConclusion="none">streamdeck.pkg</pkg-ref>
</installer-gui-script>
EOF

INSTALLER_ID=$(security find-identity -v -p basic | awk -F'"' '/Developer ID Installer/ { print $2; exit }')
rm -f "$PKG"
if [ -n "$INSTALLER_ID" ]; then
    productbuild --distribution "$WORK/distribution.xml" --package-path "$WORK/components" --sign "$INSTALLER_ID" "$PKG"
else
    echo "no Developer ID Installer identity: the pkg is unsigned" >&2
    productbuild --distribution "$WORK/distribution.xml" --package-path "$WORK/components" "$PKG"
fi

echo "built $PKG"
echo "built $PLUGIN_FILE"

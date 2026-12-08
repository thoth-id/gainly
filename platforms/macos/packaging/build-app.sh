#!/bin/sh
# Builds a signed <product_name>.app into platforms/macos/packaging/build/.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
brand() { python3 -c 'import sys, tomllib; v = tomllib.load(open(sys.argv[1], "rb"))[sys.argv[2]][sys.argv[3]]; print(v)' "$HERE/../../../branding.toml" "$1" "$2"; }
PRODUCT=$(brand display product_name)
APP="$HERE/build/$PRODUCT.app"

cd "$ROOT"
python3 scripts/brand.py --check
IDENTITY=$(python3 scripts/signing.py identity)

# The release build embeds apps/web/dist, so the UI must be built first.
mise exec -- pnpm install --frozen-lockfile
mise exec -- pnpm --filter @app/web build

cargo build --release -p app-macos

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/app-macos "$APP/Contents/MacOS/$PRODUCT"
cp "$HERE/generated/Info.plist" "$APP/Contents/Info.plist"

ICONSET="$HERE/build/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET" "$APP/Contents/Resources"
for size in 16 32 128 256 512; do
  sips -s format png -z "$size" "$size" "$HERE/AppIcon.svg" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -s format png -z "$((size * 2))" "$((size * 2))" "$HERE/AppIcon.svg" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET"

sed -e "s|__ID__|$(brand identity app_bundle_id)|g" \
  -e "s|__SUPPORT__|$(brand identity support_dir_name)|g" \
  -e "s|__PLUGIN__|$(brand identity streamdeck_plugin_uuid)|g" \
  -e "s|__PRODUCT__|$PRODUCT|g" \
  -e "s|__DRIVER__|$(brand identity driver_bundle_name)|g" \
  "$HERE/pkg/uninstall.sh" > "$APP/Contents/Resources/uninstall.sh"
chmod 755 "$APP/Contents/Resources/uninstall.sh"

codesign --force --options runtime --timestamp=none \
  --entitlements "$HERE/entitlements.plist" --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
echo "built $APP"

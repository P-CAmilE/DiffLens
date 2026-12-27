#!/bin/bash
# Build locally. Never install or replace a user's existing application.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked -p difflens
target_dir=${CARGO_TARGET_DIR:-target}
app="$target_dir/release/DiffLens.app"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$target_dir/release/difflens" "$app/Contents/MacOS/DiffLens"
# An incremental build may still contain the retired launcher.
rm -f "$resources/dif"
cp scripts/difflens LICENSE "$resources/"
cp emoji/LICENSE "$resources/gemoji-LICENSE"
cp licenses/CPUI-* "$resources/"
version=$(awk -F'"' '/^version = "/ {print $2; exit}' Cargo.toml)
sed -e "s/@DISPLAY_VERSION@/${version%.0}/g" -e "s/@VERSION@/$version/g" macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
iconset="$target_dir/release/DiffLens.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" assets/icon-macos.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size*2))" "$((size*2))" assets/icon-macos.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$resources/DiffLens.icns"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
printf '%s\n' "$app"

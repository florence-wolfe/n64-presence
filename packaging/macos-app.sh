#!/usr/bin/env bash
# Builds "N64 Presence.app" in dist/ from the release build (cargo build --release first): opened from the
# Finder, an app bundle runs on its own, in the menu bar. Signed ad hoc.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[] | select(.name == "n64-presence") | .version')
app="dist/N64 Presence.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/n64-presence "$app/Contents/MacOS/n64-presence"
sed "s/__VERSION__/$version/g" packaging/Info.plist > "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app (v$version)"

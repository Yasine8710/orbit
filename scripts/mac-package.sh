#!/bin/bash
# Builds the macOS release files from one release binary: Orbit-<version>-<arch>.dmg holding Orbit.app, plus SHA256SUMS.
# Build the binary with MACOSX_DEPLOYMENT_TARGET=13.0 so it runs on macOS 13 and newer.
# The signature is ad-hoc: macOS shows "Open Anyway" on the first start, and permissions are asked again after an update.
# usage: scripts/mac-package.sh <orbit binary> <out dir>     (macOS only)
set -euo pipefail
[ $# = 2 ] || { echo "usage: $0 <orbit binary> <out dir>" >&2; exit 2; }
repo=$(cd "$(dirname "$0")/.." && pwd)
bin=$1
mkdir -p "$2"; out=$(cd "$2" && pwd)
version=$(tr -d '\r' < "$repo/src/crates/orbit-app/Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
[ -n "$version" ] || { echo "no version in orbit-app/Cargo.toml" >&2; exit 1; }
arch=$(lipo -archs "$bin")
case $arch in arm64|x86_64) ;; *) echo "unsupported arch: $arch" >&2; exit 1 ;; esac
minos=$(xcrun vtool -show-build "$bin" | awk '$1 == "minos" || $1 == "version" {print $2; exit}')
[ "$minos" = 13.0 ] || { echo "binary needs macOS $minos, not 13.0: set MACOSX_DEPLOYMENT_TARGET" >&2; exit 1; }
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

# Orbit.app, next to a link to /Applications to drag it to.
app=$work/dmg/Orbit.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$bin" "$app/Contents/MacOS/orbit"
install -m 644 "$repo/LICENSE" "$app/Contents/Resources/LICENSE"
bash "$repo/data/mac/icns.sh" "$app/Contents/Resources/Orbit.icns"
cp -R "$repo"/data/mac/*.lproj "$app/Contents/Resources/"
plist=$app/Contents/Info.plist
install -m 644 "$repo/data/mac/Info.plist" "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
plutil -lint "$plist" "$repo/data/mac/orbit.entitlements" "$app"/Contents/Resources/*.lproj/InfoPlist.strings
ln -s /Applications "$work/dmg/Applications"

# Hardened runtime already now, so the notarized release runs under the same rules.
codesign --force --sign - --options runtime --entitlements "$repo/data/mac/orbit.entitlements" "$app"
codesign --verify --strict --verbose=2 "$app"

dmg=$out/Orbit-$version-$arch.dmg
# hdiutil fails now and then with "Resource busy" while the system still scans the new files.
for try in 1 2 3 4 5; do
    hdiutil create -ov -volname Orbit -srcfolder "$work/dmg" -format UDZO "$dmg" && break
    [ $try != 5 ] || { echo "hdiutil create failed" >&2; exit 1; }
    sleep $((try * 5))
done
hdiutil verify -quiet "$dmg"
cd "$out" && shasum -a 256 "$(basename "$dmg")" > SHA256SUMS
ls -l "$out"; cat SHA256SUMS

#!/bin/bash
# Makes Orbit.icns from media/icon.png (512 px, so there is no 1024 px size).
# usage: data/mac/icns.sh <out.icns>     (macOS: sips, iconutil)
set -euo pipefail
png="$(cd "$(dirname "$0")/../.." && pwd)/media/icon.png"
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
set="$work/Orbit.iconset"; mkdir "$set"
for s in 16 32 128 256 512; do
    sips -z $s $s "$png" --out "$set/icon_${s}x$s.png" >/dev/null
    [ $s = 512 ] || sips -z $((s * 2)) $((s * 2)) "$png" --out "$set/icon_${s}x$s@2x.png" >/dev/null
done
iconutil -c icns "$set" -o "$1"

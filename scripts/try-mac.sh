#!/usr/bin/env bash
# Takes the app out of the disk image, starts it and lets it check its own window.
# Usage: scripts/try-mac.sh FOLDER
set -euo pipefail
work=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$work/image" "$1"/*.dmg
trap 'hdiutil detach "$work/image" >/dev/null || true' EXIT
cp -R "$work/image/iveq.app" "$work/"
# Apple silicon runs nothing without a signature. This one names nobody.
codesign --verify --deep --strict "$work/iveq.app"
lipo -archs "$work/iveq.app/Contents/MacOS/iveq"
# macOS has no `timeout`.
IVEQ_DATA="$work/data" IVEQ_SELFTEST=1 perl -e 'alarm 90; exec @ARGV' "$work/iveq.app/Contents/MacOS/iveq"

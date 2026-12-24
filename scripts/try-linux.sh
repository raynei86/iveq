#!/usr/bin/env bash
# Starts the AppImage and the installed .deb and lets each check its own window.
# For a throwaway machine: it installs the .deb. Usage: scripts/try-linux.sh FOLDER
set -euo pipefail
folder=$(realpath "$1")
export IVEQ_SELFTEST=1 NO_AT_BRIDGE=1
try() {
  echo "== $1"
  IVEQ_DATA=$(mktemp -d) timeout 90 xvfb-run -a dbus-run-session -- "$@"
}
chmod +x "$folder"/*.AppImage
APPIMAGE_EXTRACT_AND_RUN=1 try "$folder"/*.AppImage
sudo apt-get install -y "$folder"/*.deb
try iveq
desktop=$(dpkg -L iveq | grep '\.desktop$')
grep -q 'application/epub+zip' "$desktop"
rpm -qpl "$folder"/*.rpm | grep -q '/usr/bin/iveq$'

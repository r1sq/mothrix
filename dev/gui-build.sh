#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/gui-build.sh: target/release/mothrix-gui, the desktop GUI as one
# program for Linux. It packs nsh's runner and the screens (`nsh package
# --target linux` of desktop/) into itself; started, it unpacks them once
# into ~/.cache/mothrix/gui/ and runs them, and they start it again as
# their engine. Needs nsh (https://nsh.dev) here; where it runs, GTK 4
# and WebKitGTK 6 (Debian/Ubuntu: libgtk-4-1 libwebkitgtk-6.0-4).
set -eu
cd "$(dirname "$0")/.."
(cd desktop && nsh package --target linux App.tsx >/dev/null)
MOTHRIX_GUI_PACKAGE="$PWD/desktop/.nsh/out/mothrix.tar.gz" cargo build --release -p mothrix-gui
ls -la target/release/mothrix-gui

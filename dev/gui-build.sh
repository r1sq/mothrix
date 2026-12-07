#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/gui-build.sh: target/release/mothrix-gui, the desktop GUI as one
# program for Linux. It packs nsh's runner and the screens (`nsh package
# --target linux` of desktop/) into itself; started, it unpacks them once
# into ~/.cache/mothrix/gui/ and runs them, and they start it again as
# their engine. Needs nsh (https://nsh.dev) here (dev/fetch-nsh.sh gets
# the version it is made with); where it runs, GTK 4 and WebKitGTK 6
# (Debian/Ubuntu: libgtk-4-1 libwebkitgtk-6.0-4). What follows the
# script's name goes to cargo (the release workflow: --locked).
#
# The package gets nsh's prebuilt runner, the one that was tried: with a
# cargo on its PATH nsh tries to link a runner of the app's own first
# (which needs GTK 4 and WebKitGTK 6 to link against), so it runs without.
set -eu
cd "$(dirname "$0")/.."
nsh=$(command -v nsh) || { echo "no nsh on PATH (dev/fetch-nsh.sh gets it)" >&2; exit 1; }
rm -f desktop/.nsh/out/mothrix.tar.gz
(cd desktop && PATH="$(dirname "$nsh"):/usr/bin:/bin" "$nsh" package --target linux App.tsx >/dev/null)
MOTHRIX_GUI_PACKAGE="$PWD/desktop/.nsh/out/mothrix.tar.gz" cargo build --release -p mothrix-gui "$@"
ls -la target/release/mothrix-gui

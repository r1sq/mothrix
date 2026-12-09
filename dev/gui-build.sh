#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/gui-build.sh [windows] [cargo arguments]: the desktop GUI as one
# program, target/release/mothrix-gui for Linux, or with `windows`
# target/x86_64-pc-windows-gnu/release/mothrix-gui.exe (cross-compiled
# with MinGW, as the terminal client is). It packs nsh's runner and the
# screens (`nsh package` of desktop/) into itself; started, it unpacks
# them once into the cache folder and runs them, and they start it again
# as their engine. Needs nsh (https://nsh.dev) here (dev/fetch-nsh.sh
# gets the version it is made with; `dev/fetch-nsh.sh windows` also its
# Windows runner); where it runs on Linux, GTK 4 and WebKitGTK 6
# (Debian/Ubuntu: libgtk-4-1 libwebkitgtk-6.0-4). What follows goes to
# cargo (the release workflow: --locked).
#
# The package gets nsh's prebuilt runner, the one that was tried: with a
# cargo on its PATH nsh tries to link a runner of the app's own first
# (which needs GTK 4 and WebKitGTK 6 to link against), so it runs without.
set -eu
cd "$(dirname "$0")/.."
target=linux
if [ "${1:-}" = windows ]; then target=windows; shift; fi
nsh=$(command -v nsh) || { echo "no nsh on PATH (dev/fetch-nsh.sh gets it)" >&2; exit 1; }
out=desktop/.nsh/out
rm -rf "$out/mothrix" "$out/mothrix.tar.gz" "$out/mothrix-windows.tar.gz"
(cd desktop && PATH="$(dirname "$nsh"):/usr/bin:/bin" "$nsh" package --target "$target" App.tsx >/dev/null)
if [ "$target" = windows ]; then
  # nsh makes a folder and a .zip; the program unpacks a .tar.gz.
  tar -czf "$out/mothrix-windows.tar.gz" -C "$out" mothrix
  MOTHRIX_GUI_PACKAGE="$PWD/$out/mothrix-windows.tar.gz" \
    cargo build --release -p mothrix-gui --target x86_64-pc-windows-gnu "$@"
  ls -la target/x86_64-pc-windows-gnu/release/mothrix-gui.exe
else
  MOTHRIX_GUI_PACKAGE="$PWD/$out/mothrix.tar.gz" cargo build --release -p mothrix-gui "$@"
  ls -la target/release/mothrix-gui
fi

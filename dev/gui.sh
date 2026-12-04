#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/gui.sh [linux|windows]: mothrix's desktop GUI from this tree, on a
# desktop with nsh installed (https://nsh.dev; `nsh` on PATH, GTK 4 on
# Linux): builds mothrix-engine (release) and runs desktop/ in nsh's
# development host, which reloads the screens as they change. The engine
# is found on PATH. With . dev/env.sh first, it uses the test account.
set -eu
cd "$(dirname "$0")/.."
cargo build --release -p mothrix-gui
# The screens start the engine by this name (mothrix-gui is it).
ln -sf mothrix-gui target/release/mothrix-engine
export PATH="$PWD/target/release:$PATH"
cd desktop
exec nsh run --target "${1:-linux}" App.tsx

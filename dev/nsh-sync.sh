#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# dev/nsh-sync.sh [start]: the nsh screens (ui/) live in the simulator.
# The simulator reaches the Mac's own address only, so `nsh dev` runs on
# the Mac (~/mothrix/ui, from ios/fetch-nsh.sh's CLI) and this copies ui/
# there; nsh reloads the app on every copy. "start" starts that dev
# server (port 8790) and the app against it (MOTHRIX_SIM in
# dev/local.env; the app is built by dev/sim.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=/dev/null
[ -f dev/local.env ] && . dev/local.env
tar -c --exclude=ui/.nsh ui | dev/mac.sh 'mkdir -p ~/mothrix && tar -x -C ~/mothrix'
if [ "${1:-}" = start ]; then
  sim=${MOTHRIX_SIM:?set MOTHRIX_SIM in dev/local.env}
  dev/mac.sh "pkill -f 'nsh/bin/nsh dev' || true
    cd ~/mothrix/ui && (nohup ~/nsh-sdk/0.8.0/nsh/bin/nsh dev App.tsx --server-only --port 8790 > ~/nsh-dev.log 2>&1 &)
    sleep 3
    xcrun simctl terminate $sim de.tmrk.mothrix >/dev/null 2>&1 || true
    SIMCTL_CHILD_MOTHRIX_NSH_DEV=ws://127.0.0.1:8790/ws xcrun simctl launch $sim de.tmrk.mothrix"
fi

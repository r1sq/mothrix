#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# Screenshots of the desktop GUI (desktop/, nsh's GTK runner) against the
# test server, for a machine without GTK or a screen: it runs in a docker
# container (image mothrix-gui-shot, made once) with a virtual screen and
# software rendering, the test account's folders (target/dev) and
# target/debug/mothrix-gui (as mothrix-engine, a link to it). Needs dev/server.sh up, `cargo build -p
# mothrix-gui`, and nsh in ~/.nsh. Pictures land in target/dev/shots.
#
#   dev/gui-shot.sh wait:20 shot:list click:200,300 wait:3 shot:room
#
# Steps: wait:<seconds>, shot:<name>, click:<x>,<y>, rclick:<x>,<y> (the
# right button), scroll:<x>,<y>,<notches> (the wheel, down), key:<xdotool key>, type:<text>, windows:<label> (the
# visible windows' names into target/dev/gui-windows.log).
# MOTHRIX_GUI=target/release/mothrix-gui: that one program (dev/gui-build.sh)
# instead of nsh's development host.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target/dev/shots
image=mothrix-gui-shot2
if [ "${1:-}" != --inside ]; then
  ln -sf mothrix-gui target/debug/mothrix-engine
  if ! docker image inspect "$image" >/dev/null 2>&1; then
    docker build -q -t "$image" - <<'DOCKERFILE' >/dev/null
FROM debian:trixie
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    libgtk-4-1 libwebkitgtk-6.0-4 libgraphene-1.0-0 xvfb xdotool imagemagick \
    fonts-dejavu-core fonts-noto-color-emoji ca-certificates libgl1-mesa-dri dbus-x11 dunst \
    && rm -rf /var/lib/apt/lists/*
DOCKERFILE
  fi
  exec docker run --rm --network host -u 0 -e HOME=/home/me -e MOTHRIX_GUI -e OWNER="$(id -u):$(id -g)" \
    -v "$PWD:/mothrix" -v "$HOME/.nsh:/home/me/.nsh" -w /mothrix "$image" \
    dev/gui-shot.sh --inside "$@"
fi
shift
# A session bus and a notification daemon, for the GUI's notifications.
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
  exec dbus-run-session -- "$0" --inside "$@"
fi
Xvfb :8 -screen 0 1400x900x24 >/dev/null 2>&1 &
sleep 1
# A left click on a notification invokes it (as a desktop's does).
mkdir -p /tmp/dunst && printf '[global]\nmouse_left_click = do_action, close_current\n[urgency_normal]\ntimeout = 0\n' > /tmp/dunst/dunstrc
DISPLAY=:8 dunst -config /tmp/dunst/dunstrc >/dev/null 2>&1 &
# What runs as root here goes back to its owner.
trap 'chown -R "$OWNER" /mothrix/target/dev /home/me/.nsh 2>/dev/null' EXIT
export DISPLAY=:8 LANG=C.UTF-8 LC_ALL=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo
export XDG_CONFIG_HOME=/mothrix/target/dev/config XDG_DATA_HOME=/mothrix/target/dev/data XDG_CACHE_HOME=/mothrix/target/dev/cache
export PATH="/mothrix/target/debug:$PATH"
if [ -n "${MOTHRIX_GUI:-}" ]; then
  "/mothrix/$MOTHRIX_GUI" > /mothrix/target/dev/gui-run.log 2>&1 &
else
  cd desktop
  "$HOME/.nsh/bin/nsh" run --target linux --port 8795 App.tsx > /mothrix/target/dev/gui-run.log 2>&1 &
fi
for step in "$@"; do
  case "$step" in
    shot:*) import -window root "/mothrix/target/dev/shots/gui-${step#shot:}.png" ;;
    wait:*) sleep "${step#wait:}" ;;
    click:*) xy=${step#click:}; xdotool mousemove "${xy%,*}" "${xy#*,}" click 1 ;;
    rclick:*) xy=${step#rclick:}; xdotool mousemove "${xy%,*}" "${xy#*,}" click 3 ;;
    scroll:*) at=${step#scroll:}; xy=${at%,*}; xdotool mousemove "${xy%,*}" "${xy#*,}" click --repeat "${at##*,}" --delay 30 5 ;;
    windows:*) { echo "== ${step#windows:}"
        for w in $(xdotool search --onlyvisible --name '' 2>/dev/null); do
          echo "$(xdotool getwindowname "$w") pid=$(xdotool getwindowpid "$w" 2>/dev/null)"
        done
        ps -eo pid,ppid,args | grep -v "grep\|ps -eo" | grep -i "mothrix" | cut -c1-150; } >> /mothrix/target/dev/gui-windows.log ;;
    key:*) xdotool key --clearmodifiers "${step#key:}" ;;
    type:*) xdotool type --delay 40 "${step#type:}" ;;
  esac
done

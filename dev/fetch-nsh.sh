#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/fetch-nsh.sh [windows]: the nsh (Native Shell, longbridge/nsh) the
# desktop GUI is packaged with, for Linux x86_64, into
# ~/nsh-sdk/VERSION/nsh; its last line is the folder of its `nsh` (in CI
# the steps after this one find it on PATH). With `windows` also nsh's
# Windows runner, where `nsh package --target windows` looks for it
# (beside nsh's bin/, in x86_64-pc-windows-msvc/bin): the Windows GUI is
# packaged on Linux. Each download is checked against the sha256 written here and
# kept, so a second run fetches nothing. The values are this version's
# files as they were when it was taken up: a release whose file is
# changed later does not get in. With another version, write its values
# here. (The Mac's, for the iPhone app: ios/fetch-nsh.sh, the same
# version.)
set -euo pipefail
version=v0.11.1
sdk=$HOME/nsh-sdk/${version#v}
mkdir -p "$sdk"

# fetch NAME SHA256: the release's file NAME into $sdk, checked.
fetch() {
  local name=$1 want=$2
  if [ ! -f "$sdk/$name" ]; then
    curl -fsSL --max-time 600 -o "$sdk/$name.part" \
      "https://github.com/longbridge/nsh/releases/download/$version/$name"
    local got
    got=$(sha256sum "$sdk/$name.part" | cut -d' ' -f1)
    [ "$want" = "$got" ] || { echo "$name: checksum mismatch" >&2; rm -f "$sdk/$name.part"; exit 1; }
    mv "$sdk/$name.part" "$sdk/$name"
  fi
}

# unpack FOLDER COMMAND…: what an archive holds as $sdk/FOLDER, unpacked
# by COMMAND (run in an empty folder beside it) and moved into place when
# all of it is there: an unpacking that was interrupted is not taken for
# a whole one by the next run.
unpack() {
  local folder=$1
  shift
  local part=${sdk:?}/${folder:?}.part
  rm -rf "${part:?}" "${sdk:?}/${folder:?}"
  mkdir "$part"
  (cd "$part" && "$@")
  mv "$part/$folder" "$sdk/$folder"
  rm -rf "${part:?}"
}

fetch nsh-linux-x86_64.tar.gz 2458511b198e31e2c561a5ca4ac34bc84d0f4bcf3359eff6980d3c23385087b5
[ -x "$sdk/nsh/bin/nsh" ] || unpack nsh tar -xzf "$sdk/nsh-linux-x86_64.tar.gz"

if [ "${1:-}" = windows ]; then
  fetch nsh-windows-x86_64.zip 1fd76c6694523373cdcc0e7fdc9c9c18d3e8d4e8bd88e7c925d0a51134435be6
  runner=$sdk/nsh/x86_64-pc-windows-msvc/bin
  # Beside it first, as above: a runner half written is not left there.
  if [ ! -f "$runner/nsh-windows-app.exe" ]; then
    rm -rf "${sdk:?}/windows.part"
    mkdir "$sdk/windows.part"
    unzip -o -q -j "$sdk/nsh-windows-x86_64.zip" nsh/runtime/windows/nsh-windows-app.exe -d "$sdk/windows.part"
    mkdir -p "$runner"
    mv "$sdk/windows.part/nsh-windows-app.exe" "$runner/nsh-windows-app.exe"
    rm -rf "${sdk:?}/windows.part"
  fi
fi

[ -z "${GITHUB_PATH:-}" ] || echo "$sdk/nsh/bin" >> "$GITHUB_PATH"
echo "$sdk/nsh/bin"

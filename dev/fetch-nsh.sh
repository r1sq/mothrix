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
version=v0.8.0
sdk=$HOME/nsh-sdk/${version#v}
mkdir -p "$sdk"

# fetch NAME SHA256: the release's file NAME into $sdk, checked.
fetch() {
  local name=$1 want=$2
  if [ ! -f "$sdk/$name" ]; then
    curl -fsSL -o "$sdk/$name.part" \
      "https://github.com/longbridge/nsh/releases/download/$version/$name"
    local got
    got=$(sha256sum "$sdk/$name.part" | cut -d' ' -f1)
    [ "$want" = "$got" ] || { echo "$name: checksum mismatch" >&2; rm -f "$sdk/$name.part"; exit 1; }
    mv "$sdk/$name.part" "$sdk/$name"
  fi
}

fetch nsh-linux-x86_64.tar.gz fe6790b05448eae72c31638d998022c11053e5eeca8d01f3a846088e8d266f8c
[ -x "$sdk/nsh/bin/nsh" ] || tar -xzf "$sdk/nsh-linux-x86_64.tar.gz" -C "$sdk"

if [ "${1:-}" = windows ]; then
  fetch nsh-windows-x86_64.zip fb6fcd2b3822572dfbfe55170c3b1013b41209948bc19a164e53e102bd5d5761
  runner=$sdk/nsh/x86_64-pc-windows-msvc/bin
  mkdir -p "$runner"
  unzip -o -q -j "$sdk/nsh-windows-x86_64.zip" nsh/runtime/windows/nsh-windows-app.exe -d "$runner"
fi

[ -z "${GITHUB_PATH:-}" ] || echo "$sdk/nsh/bin" >> "$GITHUB_PATH"
echo "$sdk/nsh/bin"

#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
# dev/fetch-nsh.sh: the nsh (Native Shell, longbridge/nsh) the desktop
# GUI is packaged with, for Linux x86_64, into ~/nsh-sdk/VERSION/nsh; its
# last line is the folder of its `nsh` (in CI the steps after this one
# find it on PATH). The download is checked against the sha256 written
# here and kept, so a second run fetches nothing. The value is this
# version's file as it was when it was taken up: a release whose file is
# changed later does not get in. With another version, write its value
# here. (The Mac's, for the iPhone app: ios/fetch-nsh.sh, the same
# version.)
set -euo pipefail
version=v0.8.0
name=nsh-linux-x86_64.tar.gz
want=fe6790b05448eae72c31638d998022c11053e5eeca8d01f3a846088e8d266f8c
sdk=$HOME/nsh-sdk/${version#v}
mkdir -p "$sdk"
if [ ! -f "$sdk/$name" ]; then
  curl -fsSL -o "$sdk/$name.part" \
    "https://github.com/longbridge/nsh/releases/download/$version/$name"
  got=$(sha256sum "$sdk/$name.part" | cut -d' ' -f1)
  [ "$want" = "$got" ] || { echo "$name: checksum mismatch" >&2; rm -f "$sdk/$name.part"; exit 1; }
  mv "$sdk/$name.part" "$sdk/$name"
fi
[ -x "$sdk/nsh/bin/nsh" ] || tar -xzf "$sdk/$name" -C "$sdk"
[ -z "${GITHUB_PATH:-}" ] || echo "$sdk/nsh/bin" >> "$GITHUB_PATH"
echo "$sdk/nsh/bin"

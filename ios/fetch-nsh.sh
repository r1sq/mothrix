#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# ios/fetch-nsh.sh [dev|release]: the nsh (Native Shell, longbridge/nsh)
# the app's screens are built with, on the Mac: its CLI (to build ui/ into
# a bundle) in ~/nsh-sdk/VERSION/nsh, and its iOS SDK, of which one
# framework is copied to ios/build/NativeShell.xcframework:
# NativeShellDev (dev: connects to `nsh dev` for live reload) or
# NativeShell (release). Downloads are checked against the sha256 values
# written here and kept, so a second run only copies. The values are this
# version's files as they were when it was taken up: a release whose files
# are changed later (and its own sha256 files with them) does not get in.
# With another version, write its files' values here.
set -euo pipefail
version=v0.8.0
sha256_of() {
  case $1 in
    nsh-macos-arm64.tar.gz) echo b1e2c66a6bc33ccfc46d32fddf1ff7c28afa4cb77634524b5e614a0cbb6d2dd9 ;;
    nsh-embed-ios.zip) echo 5a8bb1eaa257a5eaf6ad227092b60bd53b359b9f4d61db777774bdb5063032ec ;;
    *) echo "no sha256 known for $1" >&2; exit 1 ;;
  esac
}
flavour=${1:-release}
cd "$(dirname "$0")"
sdk=$HOME/nsh-sdk/${version#v}
mkdir -p "$sdk"
base=https://github.com/longbridge/nsh/releases/download/$version

fetch() {
  local name=$1
  [ -f "$sdk/$name" ] && return
  local want got
  want=$(sha256_of "$name")
  curl -fsSL -o "$sdk/$name.part" "$base/$name"
  got=$(shasum -a 256 "$sdk/$name.part" | cut -d' ' -f1)
  [ "$want" = "$got" ] || { echo "$name: checksum mismatch" >&2; rm -f "$sdk/$name.part"; exit 1; }
  mv "$sdk/$name.part" "$sdk/$name"
}

fetch nsh-macos-arm64.tar.gz
[ -x "$sdk/nsh/bin/nsh" ] || tar -xzf "$sdk/nsh-macos-arm64.tar.gz" -C "$sdk"
# In CI, the steps after this one find it as `nsh`.
[ -z "${GITHUB_PATH:-}" ] || echo "$sdk/nsh/bin" >> "$GITHUB_PATH"
fetch nsh-embed-ios.zip
[ -d "$sdk/nsh-embed-ios" ] || (cd "$sdk" && unzip -q nsh-embed-ios.zip)

case $flavour in
  dev) framework=NativeShellDev ;;
  release) framework=NativeShell ;;
  *) echo "usage: $0 [dev|release]" >&2; exit 2 ;;
esac
mkdir -p build
rm -rf build/NativeShell.xcframework
cp -R "$sdk/nsh-embed-ios/$framework.xcframework" build/NativeShell.xcframework
echo "$framework $version" > build/NativeShell.flavour

# The screens, built into the app's resources (build/nsh, a folder in
# the app: nsh/bundle.nshc).
rm -rf build/nsh
"$sdk/nsh/bin/nsh" build ../ui/App.tsx --release --out build/nsh

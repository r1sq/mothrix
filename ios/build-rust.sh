#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# The Rust side of the iOS app: mothrix-ffi for the iPhone and the
# simulator as ios/build/MothrixFFI.xcframework, and its Swift bindings in
# ios/Generated. It is a dynamic framework: one copy in the app's
# Frameworks folder, which the app and both extensions load (linked
# statically, each of the three carried the whole Rust side). Runs on a
# Mac with Xcode and rustup; CARGO_PROFILE=dev for a quicker, larger debug
# build, ONLY_SIMULATOR=1 for the simulator alone (trying things out). Honours CARGO_TARGET_DIR (the CI keeps one
# between runs).
set -euo pipefail
cd "$(dirname "$0")/.."

profile=${CARGO_PROFILE:-release}
dir=$([ "$profile" = dev ] && echo debug || echo "$profile")
out=${CARGO_TARGET_DIR:-target}
targets=(aarch64-apple-ios aarch64-apple-ios-sim)
[ -n "${ONLY_SIMULATOR:-}" ] && targets=(aarch64-apple-ios-sim)

if command -v rustup >/dev/null; then
    rustup target add "${targets[@]}" >/dev/null
fi
# Rust and the C inside (sqlite, aws-lc) for the same iOS as the app
# (project.yml); else the linker misses symbols like ___chkstk_darwin.
export IPHONEOS_DEPLOYMENT_TARGET=26.0
# A release keeps its symbols and line numbers until the dSYM is made of
# them below (the profile strips them): a crash report then names the Rust
# function and line, not only an address.
if [ "$profile" = release ]; then
    export CARGO_PROFILE_RELEASE_STRIP=false
    export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
fi
# Only the dynamic library, named as the framework's binary is found.
for target in "${targets[@]}"; do
    cargo rustc -p mothrix-ffi --lib --crate-type cdylib --profile "$profile" --target "$target" -- \
        -C link-arg=-Wl,-install_name,@rpath/MothrixFFI.framework/MothrixFFI \
        -C link-arg=-framework -C link-arg=Security \
        -C link-arg=-framework -C link-arg=SystemConfiguration \
        -C link-arg=-lresolv
done

# The bindings come from the library itself (UniFFI's library mode).
cargo build -p mothrix-ffi --lib
rm -rf ios/Generated ios/build/headers ios/build/MothrixFFI.xcframework ios/build/frameworks
mkdir -p ios/Generated ios/build/headers
# The app's version is the workspace's (Cargo.toml); project.yml takes it
# from here.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
echo "MARKETING_VERSION = $version" > ios/build/Version.xcconfig
cargo run -q -p mothrix-ffi --bin uniffi-bindgen -- generate \
    --library "$out/debug/libmothrix_ffi.dylib" --language swift --out-dir ios/build/bindings
mv ios/build/bindings/mothrix_ffi.swift ios/Generated/
mv ios/build/bindings/MothrixFFI.h ios/build/headers/
rm -rf ios/build/bindings

# One framework per target: the library, its header and module, and the
# Info.plist iOS asks of an embedded framework. A release's symbols go
# into a dSYM beside it (handed to the xcframework, so the archive has
# it), and out of the library.
args=()
for target in "${targets[@]}"; do
    platform=$([ "$target" = aarch64-apple-ios ] && echo iPhoneOS || echo iPhoneSimulator)
    fw=ios/build/frameworks/$target/MothrixFFI.framework
    mkdir -p "$fw/Headers" "$fw/Modules"
    cp "$out/$target/$dir/libmothrix_ffi.dylib" "$fw/MothrixFFI"
    cp ios/build/headers/MothrixFFI.h "$fw/Headers/"
    cat > "$fw/Modules/module.modulemap" <<MODULE
framework module MothrixFFI {
    header "MothrixFFI.h"
    export *
}
MODULE
    cat > "$fw/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleExecutable</key><string>MothrixFFI</string>
  <key>CFBundleIdentifier</key><string>de.tmrk.mothrix.ffi</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>MothrixFFI</string>
  <key>CFBundlePackageType</key><string>FMWK</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
  <key>MinimumOSVersion</key><string>$IPHONEOS_DEPLOYMENT_TARGET</string>
</dict></plist>
PLIST
    args+=(-framework "$PWD/$fw")
    if [ "$profile" = release ]; then
        dsymutil "$fw/MothrixFFI" -o "$fw.dSYM"
        strip -x "$fw/MothrixFFI"
        args+=(-debug-symbols "$PWD/$fw.dSYM")
    fi
done
xcodebuild -create-xcframework "${args[@]}" -output ios/build/MothrixFFI.xcframework
echo "ios/build/MothrixFFI.xcframework and ios/Generated/mothrix_ffi.swift are ready."

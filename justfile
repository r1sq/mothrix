# SPDX-License-Identifier: MPL-2.0
# Run `just` for the list.

default:
    @just --list

# Build the release binary (target/release/mothrix)
build:
    cargo build --release

# Run the tests of all crates, and the nsh screens' against Rust's samples
test:
    cargo test --workspace
    nsh test ui

# Formatting, lints and the nsh screens' types, as checked before a commit; the
# desktop's screens bundled (what they import must lie inside desktop/)
lint:
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    nsh check ui
    nsh check desktop
    cd desktop && nsh build App.tsx >/dev/null

# Build the website (target/site) from site/ and docs/, as GitHub Pages gets it
site:
    cargo run -p mothrix-site

# Check the crates in Cargo.lock against known advisories (asks osv.dev)
audit:
    python3 -I dev/audit.py

# Install for the current user: binary, man page, menu entry
install: build
    install -Dm755 target/release/mothrix ~/.local/bin/mothrix
    install -Dm644 docs/mothrix.1 ~/.local/share/man/man1/mothrix.1
    install -Dm644 packaging/mothrix.desktop ~/.local/share/applications/mothrix.desktop
    install -Dm644 assets/mothrix-512.png ~/.local/share/icons/hicolor/512x512/apps/mothrix.png

# Build a Debian package (target/mothrix_<version>_<arch>.deb); its mothrix
# leaves updating to the package manager
deb:
    MOTHRIX_PACKAGED=1 cargo build --release
    packaging/build-deb.sh

# Build a binary that runs on any Linux of the same architecture (needs musl-tools and cmake)
static:
    rustup target add x86_64-unknown-linux-musl
    CC_x86_64_unknown_linux_musl=musl-gcc CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc cargo build --release --target x86_64-unknown-linux-musl

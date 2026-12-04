// SPDX-License-Identifier: MPL-2.0
//
// Packs nsh's packaged GUI (the runner and the screens, a .tar.gz that
// `nsh package --target linux` makes of desktop/) into the program, when
// MOTHRIX_GUI_PACKAGE names it (dev/gui-build.sh does). Without it the
// program is the engine alone (what `cargo build --workspace` and the
// tests make), and says so when started by hand.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=MOTHRIX_GUI_PACKAGE");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("gui.tar.gz");
    let packed = match env::var("MOTHRIX_GUI_PACKAGE") {
        Ok(path) if !path.is_empty() => {
            println!("cargo:rerun-if-changed={path}");
            fs::read(&path).unwrap_or_else(|error| panic!("MOTHRIX_GUI_PACKAGE {path}: {error}"))
        }
        _ => Vec::new(),
    };
    // A name for this build's unpacked copy (FNV-1a of what is packed).
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in &packed {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    println!("cargo:rustc-env=MOTHRIX_GUI_HASH={hash:016x}");
    fs::write(&out, packed).unwrap();
}

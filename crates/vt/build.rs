//! Finds libghostty-vt, which `tools/ghostty.sh` has built.
use std::path::Path;

/// The release this is written for; `tools/ghostty.sh` names the same one.
const VERSION: &str = "1.1.0";

fn main() {
    println!("cargo:rerun-if-env-changed=RANCOR_GHOSTTY");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let dir = std::env::var_os("RANCOR_GHOSTTY").map_or_else(|| root.join("vendor").join(format!("ghostty-vt-{VERSION}")), Into::into);
    let lib = dir.join("ghostty-vt-static.lib");
    println!("cargo:rerun-if-changed={}", lib.display());
    if !lib.exists() {
        panic!("\n\nGhostty's terminal engine is not here yet. Run this once in Git Bash, it takes a few minutes:\n\n    bash tools/ghostty.sh\n\n");
    }
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt-static");
}

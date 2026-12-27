//! Builds QuickJS-ng 0.19.0 (MIT, see `c/LICENSE`): the one file its release comes with, and our few lines around it.
fn main() {
    println!("cargo:rerun-if-changed=c");
    let mut b = cc::Build::new();
    b.file("c/quickjs-amalgam.c").file("c/rancor.c").include("c").warnings(false).std("c11");
    if b.get_compiler().is_like_msvc() {
        // Small, each function on its own so that the linker drops those nobody calls, and atomics from the C library.
        b.opt_level_str("s").flag("/Gy").flag("/experimental:c11atomics");
    }
    b.compile("rancor-js");
}

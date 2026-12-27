//! Lists that are only needed now and then lie in the program packed.
use std::io::Write;

fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for f in ["cities.bin", "emoji.txt", "help.txt", "help-pl.txt", "pl.txt"] {
        println!("cargo:rerun-if-changed=src/{f}");
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        z.write_all(&std::fs::read(format!("src/{f}")).unwrap()).unwrap();
        std::fs::write(out.join(f), z.finish().unwrap()).unwrap();
    }
}

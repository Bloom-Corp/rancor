//! For whoever publishes Rancor; it is no part of the program. The key lies outside of the repository.
//!
//! `cargo run -p rancor-platform --example sign -- new <key file>` makes a key and says the public part of it.
//! `cargo run -p rancor-platform --example sign -- <key file> <version> <rancor.exe>` writes `rancor.exe.sig` next to the file.
use rancor_platform::{sign, util};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    match a[..] {
        ["new", file] => {
            assert!(!std::path::Path::new(file).exists(), "there is a key already");
            let (key, secret) = sign::make().expect("Windows makes no key");
            std::fs::write(file, format!("{}\n{}\n", sign::hex(&key), sign::hex(&secret))).expect("cannot write there");
            println!("{}", sign::hex(&key));
        }
        [key, version, exe] => {
            let text = std::fs::read_to_string(key).expect("no key there");
            let (public, secret) = text.trim().split_once('\n').expect("not a key");
            let public = sign::pair(public).expect("not a key");
            let secret: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&secret.trim()[i * 2..i * 2 + 2], 16).expect("not a key")).collect();
            let sum = util::sha256(&std::fs::read(exe).expect("no such file"));
            let said = rancor_core::release::signed(version, &sum);
            let s = sign::sign(&public, secret[..].try_into().unwrap(), said.as_bytes()).expect("Windows does not sign");
            assert!(sign::genuine(&public, said.as_bytes(), &s));
            assert_eq!(sign::hex(&public), rancor_core::release::KEY.to_lowercase(), "copies out there would not accept this key");
            std::fs::write(format!("{exe}.sig"), sign::hex(&s) + "\n").expect("cannot write there");
            println!("{said}: signed");
        }
        _ => eprintln!("new <key file>, or <key file> <version> <file>"),
    }
}

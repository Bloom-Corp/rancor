//! Asks Windows' installer from the command line: `find text`, `picks`, `mine`, `more id`, `install id`, `remove id`.
use rancor_core::shop::PICKS;
use rancor_platform::store::*;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let with = a.get(1).cloned().unwrap_or_default();
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let t = Instant::now();
    let shop = open(move |s| drop(tx.lock().unwrap().send(s)));
    let _ = shop.send(match a.first().map(|s| s.as_str()) {
        Some("find") => Cmd::Find(with, 1),
        Some("mine") => Cmd::Mine,
        Some("more") => Cmd::More(with),
        Some("install") => Cmd::Do(Do::Install, with),
        Some("update") => Cmd::Do(Do::Update, with),
        Some("remove") => Cmd::Do(Do::Remove, with),
        _ => Cmd::Look(PICKS.iter().map(|p| p.id.into()).collect()),
    });
    while let Ok(s) = rx.recv_timeout(Duration::from_secs(300)) {
        match s {
            Say::Found(_, v) | Say::Mine(v) => {
                v.iter().for_each(|a| println!("{a:?}"));
                println!("{} in {:?}", v.len(), t.elapsed());
                return;
            }
            Say::Looked(v) => {
                for p in PICKS {
                    match v.iter().find(|a| a.id.eq_ignore_ascii_case(p.id)) {
                        Some(a) => println!("{} {} {:?} {}", a.id, a.newest, a.here, a.update),
                        None => println!("MISSING {}", p.id),
                    }
                }
                println!("{:?}", t.elapsed());
                return;
            }
            Say::Step(i, s) => println!("{:?} {i} {s:?}", t.elapsed()),
            s => {
                println!("{:?} {s:?}", t.elapsed());
                return;
            }
        }
    }
}

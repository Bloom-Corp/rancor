//! What agents would be told about the windows that are open. `look` lists them, `look <part of a title>` reads one.
use rancor_platform::{look::Eyes, util, wins};
use std::time::Instant;
fn main() {
    let what = std::env::args().nth(1);
    let quiet = std::env::args().nth(2).is_some();
    let (tx, rx) = std::sync::mpsc::channel();
    util::thread("look", move || {
        let mut eyes = Eyes::new().unwrap();
        for w in wins::Lister::default().list() {
            if what.as_ref().is_some_and(|t| !w.title.contains(t.as_str())) {
                continue;
            }
            let t = Instant::now();
            let v = eyes.look(w.hwnd);
            let ms = t.elapsed().as_millis();
            match v {
                Ok(v) => {
                    let s = rancor_core::hands::say(&v).join("\n");
                    println!("== {} | {} things, {} letters, {ms} ms", if quiet { w.exe.rsplit('\\').next().unwrap() } else { &w.title }, v.len(), s.len());
                    if what.is_some() && !quiet {
                        println!("{s}");
                    }
                }
                Err(e) => println!("== {}: {e}, {ms} ms", w.exe),
            }
        }
        let _ = tx.send(());
    });
    rx.recv().unwrap();
}

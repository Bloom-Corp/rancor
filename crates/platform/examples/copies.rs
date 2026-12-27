//! Tries the copies of the room: `cargo run --example copies <an empty folder of Windows>`. What is in the room stays in it.
use rancor_platform::room;
use serde_json::json;
use std::time::{Duration, Instant};

fn main() {
    let folder = std::env::args().nth(1).expect("a folder");
    std::fs::write(format!("{folder}\\mine.txt"), "of the user").unwrap();
    let timed = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        println!("{what}: {} in {} ms, {:?}", f(), t.elapsed().as_millis(), room::copies());
    };
    let sh = |p: &mut room::Place, c: &str| p.ask("sh", json!({ "command": c }), Duration::from_secs(40), || false).map_or_else(|e| e, |v| v["text"].as_str().unwrap_or("").to_string());
    let mut p = room::Place::open("one", 2).expect("a place");
    println!("{}", sh(&mut p, "mkdir -p /work/job ~/notes; echo good > /work/job/a; echo good > ~/notes/b; chmod 600 ~/notes/b; ln -sfn /etc /work/job/way; ls -la /work/job"));
    timed("while somebody works", &|| {
        room::keep_after(0);
        true
    });
    drop(p);
    timed("due", &|| {
        room::keep_after(0);
        true
    });
    timed("nothing new", &|| {
        room::keep_after(0);
        true
    });
    let good = room::copies()[0].0;
    std::thread::sleep(Duration::from_millis(1100));
    let mut p = room::Place::open("two", 2).expect("a place");
    let at = room::share(&folder).expect("shared");
    println!("{}", sh(&mut p, &format!("echo bad > /work/job/a; rm -r ~/notes; echo more > /work/job/c; (setsid sleep 500 &) ; ls {at}")));
    timed("back with somebody in it and a folder open", &|| room::back(good));
    println!("the folder of the user: {:?}", std::fs::read_to_string(format!("{folder}\\mine.txt")));
    drop(p);
    // One that nobody has written down, as if something had gone wrong.
    let mut p = room::Place::open("three", 2).expect("a place");
    println!("{}", sh(&mut p, "cat /work/job/a ~/notes/b; stat -c '%U %a' ~/notes/b; ls -A /work /work/job; ls /etc/passwd; pgrep -c sleep"));
    let at = room::share(&folder).expect("shared");
    std::process::Command::new("wsl.exe").args(["-d", room::NAME, "-u", "root", "--exec", "sh", "-c", ": > /run/rancor-shares"]).status().unwrap();
    timed("back with a folder nobody knows of (must be false)", &|| room::back(good));
    println!("the folder of the user: {:?}", std::fs::read_to_string(format!("{folder}\\mine.txt")));
    drop(p);
    let mut p = room::Place::open("four", 2).expect("a place");
    println!("{}", sh(&mut p, "rm -r /work/job ~/notes; ls -A /work"));
    room::unshare(&folder);
    let _ = at;
    drop(p);
    timed("a wrong one", &|| room::back(5));
    room::halt();
}

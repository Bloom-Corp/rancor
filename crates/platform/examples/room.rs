//! Sets up the room for agents and tries what it promises: `cargo run --example room [folder]`.
//! With `RANCOR_HOME` set, the real Rancor hears nothing of it.
use rancor_platform::room;
use serde_json::json;
use std::time::{Duration, Instant};

fn main() {
    let t = Instant::now();
    if room::ready() != Some(room::EDITION) {
        if let Err(e) = room::make(|n, what| println!("{n:>3}% {what}")) {
            return println!("no room: {e}");
        }
        println!("set up in {:.0} s", t.elapsed().as_secs_f32());
    }
    let t = Instant::now();
    let mut p = room::Place::open("example", 2).expect("a place");
    println!("a place on screen {} in {} ms", p.screen, t.elapsed().as_millis());
    let mut sh = |c: &str| {
        let t = Instant::now();
        let v = p.ask("sh", json!({ "command": c, "seconds": 30 }), Duration::from_secs(40), || false);
        println!("\n$ {c}   ({} ms)\n{}", t.elapsed().as_millis(), v.map_or_else(|e| e, |v| v["text"].as_str().unwrap_or("").to_string()));
    };
    sh("id; sudo -n true 2>&1 | head -1; grep -E 'NoNew|CapBnd' /proc/self/status; ls -lA /mnt; ls -A /mnt/wsl; getent hosts example.com | head -1; ls -A /mnt/wslg 2>&1; ls -A /work");
    // The ways out that are known, tried one by one. All must fail.
    sh("mkdir -p /tmp/m; mount -t drvfs C: /tmp/m 2>&1 | head -2; unshare -Urm mount -t drvfs C: /tmp/m 2>&1 | head -2; unshare -Urm mount -t 9p -o trans=virtio C: /tmp/m 2>&1 | head -2; ls -A /tmp/m");
    sh("ls -la /run/WSL 2>&1 | head -3; for s in /run/WSL/1_interop; do WSL_INTEROP=$s timeout 5 /init /mnt/c/Windows/System32/cmd.exe cmd.exe /c echo OUT 2>&1 | head -2; done; ls /proc/sys/fs/binfmt_misc");
    // The browser has a cage of its own inside, which needs what was taken away least.
    sh("(chrome data:text/html,hello >/dev/null 2>&1 &) ; sleep 3; pgrep -af 'type=renderer' | grep -c . ; pgrep -af no-sandbox | head -1; wmctrl -l");
    if let Some(f) = std::env::args().nth(1) {
        let to = room::share(&f).expect("shared");
        sh(&format!("ls -la {to}; echo from the room > {to}/room-was-here.txt; cd {to}/.. && ls; stat -c %U {to}/room-was-here.txt"));
        room::unshare(&f);
        sh(&format!("ls {to} 2>&1; ls -A /work"));
    }
    let t = Instant::now();
    println!("\npackage: {:?} in {} ms", room::install(&["figlet".into()]).map(|s| s.lines().last().unwrap_or("").to_string()), t.elapsed().as_millis());
    let mut sh = |c: &str| println!("{}", p.ask("sh", json!({ "command": c }), Duration::from_secs(40), || false).map_or_else(|e| e, |v| v["text"].as_str().unwrap_or("").to_string()));
    sh("figlet hello");
    let t = Instant::now();
    drop(p);
    println!("left in {} ms", t.elapsed().as_millis());
}

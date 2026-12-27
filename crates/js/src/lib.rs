//! Runs the script of an add-on. This is the inside of the wall: a process of its own that Windows lets do almost
//! nothing. It reads lines from its input and writes lines to its output, and that is all the script can reach.
use serde_json::{json, Value};
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Memory for the script, room for calls within calls, and how long it may go on without a pause.
const MEMORY: usize = 48 << 20;
const STACK: usize = 512 << 10;
const LONGEST: Duration = Duration::from_secs(4);

enum Js {}
type Say = extern "C" fn(*mut c_void, *const c_char, usize);
type Late = extern "C" fn(*mut c_void) -> c_int;
extern "C" {
    fn rjs_open(memory: usize, stack: usize, say: Say, late: Late, me: *mut c_void) -> *mut Js;
    fn rjs_close(j: *mut Js);
    fn rjs_run(j: *mut Js, text: *const c_char, len: usize, name: *const c_char, out: *mut c_char, room: usize) -> c_int;
    fn rjs_hear(j: *mut Js, text: *const c_char, len: usize, out: *mut c_char, room: usize) -> c_int;
}

struct Near {
    said: Vec<String>,
    until: Instant,
}
/// A script and everything it remembers.
pub struct Script {
    js: *mut Js,
    near: Box<Near>,
}
extern "C" fn say(me: *mut c_void, text: *const c_char, len: usize) {
    // SAFETY: `me` is the box of the script that runs right now, and nobody else holds it while it does.
    let (near, text) = unsafe { (&mut *(me as *mut Near), std::slice::from_raw_parts(text as *const u8, len)) };
    near.said.push(String::from_utf8_lossy(text).into_owned());
}
extern "C" fn late(me: *mut c_void) -> c_int {
    // SAFETY: as above.
    (Instant::now() > unsafe { &*(me as *const Near) }.until) as c_int
}
impl Drop for Script {
    fn drop(&mut self) {
        // SAFETY: it came from `rjs_open` and is closed once.
        unsafe { rjs_close(self.js) }
    }
}
impl Script {
    /// `about` is what `rancor.about` says.
    pub fn new(about: &Value) -> Option<Script> {
        let mut near = Box::new(Near { said: vec![], until: Instant::now() });
        // SAFETY: the box stays where it is for as long as the script lives.
        let js = unsafe { rjs_open(MEMORY, STACK, say, late, &mut *near as *mut Near as *mut c_void) };
        if js.is_null() {
            return None;
        }
        let mut s = Script { js, near };
        s.run(&include_str!("before.js").replace("ABOUT", &about.to_string()), "rancor").ok()?;
        Some(s)
    }
    fn with(&mut self, f: impl FnOnce(*mut Js, *mut c_char, usize) -> c_int) -> Result<Vec<String>, String> {
        let mut out = vec![0u8; 2000];
        self.near.until = Instant::now() + LONGEST;
        let r = f(self.js, out.as_mut_ptr() as _, out.len());
        let said = std::mem::take(&mut self.near.said);
        if r == 0 {
            return Ok(said);
        }
        out.truncate(out.iter().position(|b| *b == 0).unwrap_or(0));
        Err(String::from_utf8_lossy(&out).trim().to_string())
    }
    /// Run this text; what it said, line by line.
    pub fn run(&mut self, text: &str, name: &str) -> Result<Vec<String>, String> {
        let (Ok(t), Ok(n)) = (CString::new(text), CString::new(name)) else { return Err("there is a zero in the text".into()) };
        // SAFETY: both texts live until the call is over, and the first ends with a zero.
        self.with(|j, out, room| unsafe { rjs_run(j, t.as_ptr(), text.len(), n.as_ptr(), out, room) })
    }
    pub fn hear(&mut self, line: &str) -> Result<Vec<String>, String> {
        // SAFETY: the text is only read during the call.
        self.with(|j, out, room| unsafe { rjs_hear(j, line.as_ptr() as _, line.len(), out, room) })
    }
}

/// The whole life of such a process: the first line brings the script, each further one something to do or an answer.
/// It ends when nobody speaks to it any more.
pub fn serve(input: impl BufRead + Send + 'static, mut output: impl Write) {
    let (tell, told) = channel::<String>();
    std::thread::spawn(move || {
        for l in input.lines() {
            let Ok(l) = l else { break };
            if tell.send(l).is_err() {
                break;
            }
        }
    });
    let wrong = |out: &mut dyn Write, e: String| {
        let _ = writeln!(out, "{}", json!({ "broken": e }));
        let _ = out.flush();
    };
    let Some(first) = told.recv().ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { return };
    let Some(mut s) = Script::new(&first["about"]) else { return wrong(&mut output, "no room".into()) };
    let mut timers: Vec<(Instant, u64)> = vec![];
    let mut said = s.run(first["code"].as_str().unwrap_or(""), "script");
    if said.is_ok() {
        let _ = writeln!(output, "{}", json!({ "ready": true }));
    }
    loop {
        match said {
            Ok(all) => {
                for l in all {
                    match serde_json::from_str::<Value>(&l) {
                        Ok(v) if v.get("timer").is_some() => {
                            // More than that is nothing anybody needs.
                            if timers.len() < 200 {
                                timers.push((Instant::now() + Duration::from_millis(v["ms"].as_f64().unwrap_or(0.0).clamp(0.0, 3.6e6) as u64), v["timer"].as_u64().unwrap_or(0)));
                            }
                        }
                        Ok(_) => _ = writeln!(output, "{l}"),
                        Err(_) => {}
                    }
                }
            }
            Err(e) => wrong(&mut output, e),
        }
        if output.flush().is_err() {
            return;
        }
        let next = timers.iter().enumerate().min_by_key(|t| t.1 .0).map(|(i, t)| (i, *t));
        let line = match next {
            None => match told.recv() {
                Ok(l) => l,
                Err(_) => return,
            },
            Some((i, (at, n))) => match told.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(l) => l,
                Err(RecvTimeoutError::Timeout) => {
                    timers.remove(i);
                    json!({ "timer": n }).to_string()
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        said = s.hear(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn script() -> Script {
        Script::new(&json!({ "language": "en" })).unwrap()
    }
    fn heard(s: &mut Script, v: Value) -> Vec<Value> {
        s.hear(&v.to_string()).unwrap().iter().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[test]
    fn a_widget_that_asks_the_net() {
        let mut s = script();
        s.run("rancor.widget(async () => { const r = await rancor.fetch('https://a.example/x'); return { big: r.json().n + 1, lang: rancor.about.language }; });", "t").unwrap();
        let v = heard(&mut s, json!({ "do": 1, "what": "widget" }));
        assert_eq!((v[0]["what"].as_str(), v[0]["url"].as_str()), (Some("fetch"), Some("https://a.example/x")));
        let v = heard(&mut s, json!({ "answer": v[0]["ask"], "value": { "status": 200, "text": "{\"n\": 41}" } }));
        assert_eq!(v, [json!({ "done": 1, "value": { "big": 42, "lang": "en" } })]);
        // What is refused comes as an error the script can see.
        let v = heard(&mut s, json!({ "do": 2, "what": "widget" }));
        let v = heard(&mut s, json!({ "answer": v[0]["ask"], "error": "not allowed" }));
        assert_eq!(v, [json!({ "done": 2, "error": "not allowed" })]);
        assert_eq!(heard(&mut s, json!({ "do": 3, "what": "ring" }))[0]["done"], 3);
    }
    #[test]
    fn there_is_nothing_else_in_reach() {
        let mut s = script();
        let names = "__say process require module exports std os Deno Bun fetch XMLHttpRequest WebAssembly WebSocket Worker scriptArgs print load";
        s.run(&format!("console.log({names:?}.split(' ').filter(n => typeof globalThis[n] !== 'undefined').join())"), "t").map(|v| assert_eq!(v, [r#"{"log":""}"#])).unwrap();
        assert!(s.run("import('fs').then(() => console.log('in'), () => console.log('no'))", "t").unwrap().iter().all(|l| !l.contains("in\"")));
    }
    #[test]
    fn it_cannot_go_on_for_ever_or_eat_everything() {
        let mut s = script();
        let t = Instant::now();
        assert!(s.run("for (;;) {}", "t").is_err());
        assert!(t.elapsed() < LONGEST + Duration::from_secs(2));
        assert!(s.run("const a = []; for (;;) a.push(new Array(100000).fill(7))", "t").is_err());
        assert!(s.run("(function f() { f() })()", "t").is_err());
        // It still answers.
        assert_eq!(s.run("console.log(6 * 7)", "t").unwrap(), [r#"{"log":"42"}"#]);
    }
    #[test]
    fn a_whole_life() {
        let lines = [json!({ "code": "rancor.press(id => new Promise(ok => setTimeout(() => ok(id + '!'), 30)));", "about": {} }), json!({ "do": 5, "what": "press", "value": "x" })];
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        // It has to stay open until the timer is over.
        struct Slow(std::io::Cursor<String>);
        impl std::io::Read for Slow {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = std::io::Read::read(&mut self.0, b)?;
                if n == 0 {
                    std::thread::sleep(Duration::from_millis(400));
                }
                Ok(n)
            }
        }
        let mut out = vec![];
        serve(std::io::BufReader::new(Slow(std::io::Cursor::new(input))), &mut out);
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.lines().collect::<Vec<_>>(), [r#"{"ready":true}"#, r#"{"done":5,"value":"x!"}"#]);
    }
}

//! The part of the assistant that speaks with a model and does what it asks for, on a thread of its own. Its window only shows what
//! is told here, and answers whether something may be done.
use crate::mcp::{Agent, Boss, OURS};
use os::wire::{listen_as, Ear, Halt, Line};
use rancor_core::chat::{Bit, Brain, Call, Done, Mind, Plan, Reader, Reply, Shown, Stop, Tongue};
use rancor_core::i18n::tr;
use rancor_core::{chat, mcp};
use rancor_platform as os;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum News {
    /// The answer grows.
    Text(String),
    Note(bool, String),
    /// It has begun with this: which tool, and on what.
    Doing(String, String),
    /// Something that stays in the window.
    Shown(Shown),
    /// To be kept, as it has to be sent again.
    Said(Vec<Value>),
    Used(u64, u64),
    /// What came last was only a beginning; it is said anew.
    Void,
    /// The last question and everything after it is to be forgotten.
    Forget,
    End,
}
/// One question.
pub struct Job {
    pub mind: Mind,
    pub key: String,
    /// The number of the talk, what the model was told at its beginning, and everything said in it.
    pub talk: i64,
    pub told: String,
    pub tools: bool,
    pub said: Vec<Value>,
    pub text: String,
}
type Tell = Arc<dyn Fn(u64, News) + Send + Sync>;

/// What the thread, the line to Claude Code and the window share.
struct Desk {
    /// Counts the questions.
    turn: AtomicU64,
    stop: AtomicBool,
    yes: Mutex<Option<bool>>,
    tell: Tell,
}
impl Desk {
    fn say(&self, n: News) {
        (self.tell)(self.turn.load(SeqCst), n);
    }
    fn stopped(&self) -> bool {
        self.stop.load(SeqCst)
    }
    /// Show it, and wait for the answer for as long as it takes.
    fn agree(&self, p: &Plan, there: &dyn Fn() -> bool) -> Option<bool> {
        *self.yes.lock().unwrap() = None;
        self.say(News::Shown(Shown::Plan(p.clone(), None)));
        while !self.stopped() && there() {
            if let Some(y) = self.yes.lock().unwrap().take() {
                return Some(y);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        None
    }
}
struct Near(Arc<Desk>);
impl Boss for Near {
    fn turn(&mut self) -> u64 {
        self.0.turn.load(SeqCst)
    }
    fn agree(&mut self, p: &Plan) -> Result<bool, String> {
        self.0.agree(p, &|| true).ok_or("the user has stopped this".into())
    }
}

pub struct Talker {
    jobs: Sender<Job>,
    desk: Arc<Desk>,
    /// What the hands are to drop.
    over: Arc<Mutex<HashSet<String>>>,
}
/// By this the hands know the only thing they ever do for us at a time.
const TASK: &str = "chat";
/// So often a model may ask for something before it has to come back to the user.
const MOST: usize = 60;

impl Talker {
    pub fn new(tell: impl Fn(u64, News) + Send + Sync + 'static) -> Talker {
        let desk = Arc::new(Desk { turn: AtomicU64::new(0), stop: AtomicBool::new(false), yes: Mutex::new(None), tell: Arc::new(tell) });
        let over: Arc<Mutex<HashSet<String>>> = Default::default();
        let (jobs, rx) = channel::<Job>();
        let (d, o) = (desk.clone(), over.clone());
        os::util::thread("assistant", move || {
            let (mut hands, mut code) = (None, None);
            for j in rx {
                if !d.stopped() {
                    if j.mind.brain == Brain::Code {
                        with_code(&j, &d, &mut code);
                    } else {
                        with_model(&j, &d, &o, &mut hands);
                    }
                }
                d.say(News::End);
            }
        });
        Talker { jobs, desk, over }
    }
    /// Ask this. Answers the number that its news come with.
    pub fn ask(&self, j: Job) -> u64 {
        let n = self.desk.turn.fetch_add(1, SeqCst) + 1;
        self.desk.stop.store(false, SeqCst);
        self.over.lock().unwrap().clear();
        let _ = self.jobs.send(j);
        n
    }
    pub fn answer(&self, yes: bool) {
        *self.desk.yes.lock().unwrap() = Some(yes);
    }
    pub fn stop(&self) {
        self.desk.stop.store(true, SeqCst);
        self.over.lock().unwrap().insert(TASK.into());
        // The bar may be asking the user something for us at this moment.
        os::util::thread("never", || {
            if let Some(mut l) = Line::call() {
                let _ = l.ask(&serde_json::to_string(&rancor_core::gate::Asked::Never { pid: std::process::id() }).unwrap_or_default());
            }
        });
    }
}
impl Drop for Talker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Collects what comes so quickly that nobody could read it, and hands it on a few times a second.
struct Flow<'a> {
    desk: &'a Desk,
    text: String,
    last: Instant,
}
impl Flow<'_> {
    fn new(desk: &Desk) -> Flow<'_> {
        Flow { desk, text: String::new(), last: Instant::now() }
    }
    fn hear(&mut self, b: Option<Bit>) {
        match b {
            Some(Bit::Text(t)) => self.text += &t,
            Some(Bit::Note(first, t)) => {
                self.flush();
                self.desk.say(News::Note(first, t));
            }
            None => {}
        }
        if self.last.elapsed() > Duration::from_millis(45) {
            self.flush();
        }
    }
    fn flush(&mut self) {
        self.last = Instant::now();
        if !self.text.is_empty() {
            self.desk.say(News::Text(std::mem::take(&mut self.text)));
        }
    }
}

/// `Err`: what to tell the user.
fn once(j: &Job, tools: &[Value], said: &[Value], d: &Desk) -> Result<Reply, String> {
    let body = j.mind.body(&j.told, tools, said).to_string();
    let heads = j.mind.headers(&j.key);
    let heads: Vec<(&str, &str)> = heads.iter().map(|h| (h.0, h.1.as_str())).collect();
    for again in [2, 5, 0] {
        let mut r = Reader::new(j.mind.tongue());
        let mut flow = Flow::new(d);
        let got = os::web::stream(&j.mind.place(), &heads, &body, |l| {
            flow.hear(r.line(l));
            !d.stopped()
        });
        flow.flush();
        if d.stopped() {
            return Ok(Reply::default());
        }
        // Too many at once, or a moment of weakness there: that often passes.
        let busy = match got {
            Err(e) if again == 0 => {
                return Err(format!("{} ({})", if j.mind.brain == Brain::Here { tr("No model answers on this computer. Is its program running?") } else { tr("There is no connection") }, e.code()))
            }
            Err(_) => j.mind.brain != Brain::Here,
            Ok((200, _)) => {
                let r = r.end();
                match &r.wrong {
                    Some(w) if again == 0 || !w.to_lowercase().contains("overloaded") => return Err(w.clone()),
                    Some(_) => true,
                    None => return Ok(r),
                }
            }
            Ok((code, text)) => {
                if again == 0 || !matches!(code, 429 | 500..=599) {
                    return Err(refused(code, &text));
                }
                true
            }
        };
        if !busy {
            return Err(tr("No model answers on this computer. Is its program running?").into());
        }
        d.say(News::Void);
        let until = Instant::now() + Duration::from_secs(again);
        while Instant::now() < until && !d.stopped() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(Reply::default())
}
/// What a server means by that number, and what it said itself.
pub fn refused(code: u32, text: &str) -> String {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let said = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).unwrap_or("").trim();
    let known = match code {
        401 | 403 => tr("The key is not accepted"),
        402 => tr("There is no money left in that account"),
        404 => tr("There is no such model, or no such address"),
        429 => tr("Too much was asked at once. Try again in a minute"),
        500..=599 => tr("The server has a problem at the moment"),
        _ => tr("The server does not accept this"),
    };
    let said = rancor_core::hands::trim(said, 240);
    if said.is_empty() {
        format!("{known} ({code})")
    } else {
        format!("{known}: {said}")
    }
}

fn with_model(j: &Job, d: &Arc<Desk>, over: &Arc<Mutex<HashSet<String>>>, hands: &mut Option<(i64, Agent)>) {
    // The windows have other numbers in another talk.
    if hands.as_ref().is_none_or(|h| h.0 != j.talk) {
        let mut a = Agent::new(Arc::new(Mutex::new(OURS.into())), over.clone());
        a.boss = Some(Box::new(Near(d.clone())));
        *hands = Some((j.talk, a));
    }
    let hands = &mut hands.as_mut().unwrap().1;
    hands.begin(TASK);
    let tools = if j.tools {
        let mut v = vec![chat::plan_tool()];
        v.extend(mcp::tools(crate::mcp::with_room()).as_array().cloned().unwrap_or_default());
        v
    } else {
        vec![]
    };
    let mut said = j.said.clone();
    let add = |said: &mut Vec<Value>, v: Vec<Value>| {
        said.extend(v.iter().cloned());
        d.say(News::Said(v));
    };
    let wrong = |s: &str| d.say(News::Shown(Shown::Wrong(s.into())));
    let halt = Halt::new();
    add(&mut said, vec![j.mind.asked(&j.text)]);
    for _ in 0..MOST {
        let r = match once(j, &tools, &said, d) {
            _ if d.stopped() => return,
            Ok(r) => r,
            Err(e) => return wrong(&e),
        };
        d.say(News::Used(r.used.0, r.used.1));
        match r.stop {
            // Half an answer cannot be sent back, so it only stays in the window.
            Stop::Cut => return wrong(tr("The answer broke off")),
            Stop::Refused => {
                wrong(tr("The model does not want to answer this"));
                return d.say(News::Forget);
            }
            Stop::Long => {
                if r.calls.is_empty() && !r.text.is_empty() {
                    add(&mut said, vec![r.message]);
                }
                return wrong(tr("The answer became too long and stops here"));
            }
            Stop::End => return add(&mut said, vec![r.message]),
            Stop::Tools => {
                add(&mut said, vec![r.message]);
                let mut all = vec![];
                for c in &r.calls {
                    all.push(if d.stopped() {
                        Done { id: c.id.clone(), name: c.name.clone(), text: "The user has stopped this.".into(), picture: None, failed: true }
                    } else {
                        with_hands(c, d, hands)
                    });
                }
                hands.give_back();
                add(&mut said, j.mind.done(&all));
                if halt.is_up() {
                    return wrong(tr("Stopped"));
                }
                if d.stopped() {
                    return;
                }
            }
        }
    }
    wrong(tr("That took very many steps, so it stops here. Say “go on” if it should"));
}
fn with_hands(c: &Call, d: &Desk, hands: &mut Agent) -> Done {
    let on = hands.about(&c.name, &c.args);
    if c.name != "plan" {
        d.say(News::Doing(c.name.clone(), on.clone()));
    }
    let r = if c.broken { Err("the arguments could not be read. Send them again as JSON".to_string()) } else { hands.call(&c.name, &c.args) };
    if c.name != "plan" {
        d.say(News::Shown(Shown::Step(c.name.clone(), on, r.is_ok())));
    }
    let (id, name) = (c.id.clone(), c.name.clone());
    match r {
        Ok((text, picture)) => Done { id, name, text, picture: picture.map(|p| (p.0, p.1.to_string())), failed: false },
        Err(text) => Done { id, name, text, picture: None, failed: true },
    }
}

/// Claude Code, running for one talk. It has none of its own tools here: only ours, over a line to this process, so that everything it
/// does has to be agreed to in the window like everything else.
struct Code {
    talk: i64,
    child: Child,
    to: ChildStdin,
    lines: Receiver<String>,
    _ear: Option<Ear>,
}
impl Drop for Code {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub fn home() -> PathBuf {
    let d = os::util::data_dir().join("assistant");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn start_code(j: &Job, d: &Arc<Desk>) -> Result<Code, String> {
    let program = crate::install::claude().ok_or(tr("Claude Code was not found on this computer"))?;
    let dir = home();
    let mut c = Command::new(program);
    c.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--tools",
        "",
        "--restricted",
        "--strict-mcp-config",
        "--permission-prompts",
        "none",
    ]);
    let write = |name: &str, t: &str| std::fs::write(dir.join(name), t).map_err(|e| e.to_string());
    write("told.txt", &j.told)?;
    c.args(["--system-prompt-file", "told.txt"]);
    let mut ear = None;
    if j.tools {
        let word = format!("-chat-{}", std::process::id());
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        write("line.json", &json!({ "mcpServers": { "rancor": { "command": me.to_string_lossy(), "args": ["--mcp", word] } } }).to_string())?;
        c.args(["--mcp-config", "line.json", "--allowedTools", "mcp__rancor"]);
        let d = d.clone();
        ear = Some(listen_as(&word, move |_, l, there| match l {
            Some("turn") => d.turn.load(SeqCst).to_string(),
            Some(l) => match serde_json::from_str::<Plan>(l).ok().and_then(|p| d.agree(&p, there)) {
                Some(true) => "yes".into(),
                Some(false) => "no".into(),
                None => "gone".into(),
            },
            None => String::new(),
        }));
    }
    if let Some(s) = j.said.iter().rev().find_map(|v| v["session"].as_str()) {
        c.args(["--resume", s]);
    }
    // Started from within another one it would take itself for a part of that.
    for (k, _) in std::env::vars().filter(|(k, _)| k == "CLAUDECODE" || k.starts_with("CLAUDE_CODE_")) {
        c.env_remove(k);
    }
    c.env("MCP_TOOL_TIMEOUT", "3600000").env("MCP_TIMEOUT", "20000");
    c.current_dir(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let (tx, lines) = channel();
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let to = child.stdin.take().unwrap();
    let t = tx.clone();
    os::util::thread("code", move || BufReader::new(out).lines().map_while(Result::ok).for_each(|l| _ = t.send(l)));
    os::util::thread("code errors", move || {
        BufReader::new(err).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).for_each(|l| _ = tx.send(json!({ "type": "grumble", "text": l }).to_string()));
    });
    Ok(Code { talk: j.talk, child, to, lines, _ear: ear })
}
fn with_code(j: &Job, d: &Arc<Desk>, code: &mut Option<Code>) {
    let wrong = |s: &str| d.say(News::Shown(Shown::Wrong(s.into())));
    if code.as_mut().is_none_or(|c| c.talk != j.talk || c.child.try_wait().is_ok_and(|s| s.is_some())) {
        *code = None;
        match start_code(j, d) {
            Ok(c) => *code = Some(c),
            Err(e) => return wrong(&e),
        }
    }
    let c = code.as_mut().unwrap();
    let line = json!({ "type": "user", "session_id": "", "parent_tool_use_id": null, "message": { "role": "user", "content": j.text } });
    let _ = c.to.write_all(format!("{line}\n").as_bytes()).and_then(|_| c.to.flush());
    let mut r = Reader::new(Tongue::Claude);
    let mut flow = Flow::new(d);
    let mut known = j.said.iter().rev().find_map(|v| v["session"].as_str()).unwrap_or("").to_string();
    let mut grumble = String::new();
    // What it is doing: by their numbers there, which tool and on what.
    let mut doing: Vec<(String, String, String)> = vec![];
    let halt = Halt::new();
    let done = loop {
        if d.stopped() {
            break false;
        }
        let l = match c.lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => {
                flow.flush();
                continue;
            }
            Err(_) => {
                wrong(&if grumble.is_empty() { tr("Claude Code has ended").to_string() } else { format!("Claude Code: {}", rancor_core::hands::trim(&grumble, 240)) });
                break false;
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        if let Some(s) = v["session_id"].as_str().filter(|s| !s.is_empty() && *s != known) {
            known = s.into();
            d.say(News::Said(vec![json!({ "session": s })]));
        }
        match v["type"].as_str().unwrap_or("") {
            "grumble" => grumble = v["text"].as_str().unwrap_or("").into(),
            "stream_event" => {
                let e = &v["event"];
                if e["type"] == "message_start" {
                    r = Reader::new(Tongue::Claude);
                }
                flow.hear(r.event(e));
            }
            "assistant" => {
                for t in v["message"]["content"].as_array().into_iter().flatten().filter(|t| t["type"] == "tool_use") {
                    let name = t["name"].as_str().unwrap_or("").rsplit("__").next().unwrap_or("").to_string();
                    if name != "plan" {
                        let on = t["input"].as_object().map(about).unwrap_or_default();
                        flow.flush();
                        d.say(News::Doing(name.clone(), on.clone()));
                        doing.push((t["id"].as_str().unwrap_or("").into(), name, on));
                    }
                }
            }
            "user" => {
                for t in v["message"]["content"].as_array().into_iter().flatten().filter(|t| t["type"] == "tool_result") {
                    if let Some(i) = doing.iter().position(|x| t["tool_use_id"] == x.0.as_str()) {
                        let (_, name, on) = doing.remove(i);
                        d.say(News::Shown(Shown::Step(name, on, t["is_error"] != true)));
                    }
                }
                if halt.is_up() {
                    wrong(tr("Stopped"));
                    break false;
                }
            }
            "result" => {
                flow.flush();
                if v["is_error"] == true {
                    let t = v["result"].as_str().or(v["errors"][0].as_str()).unwrap_or(&grumble);
                    wrong(&format!("Claude Code: {}", rancor_core::hands::trim(t, 240)));
                    break false;
                }
                let u = &v["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                d.say(News::Used(n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens"), n("output_tokens")));
                break true;
            }
            _ => {}
        }
    };
    flow.flush();
    // In the middle of something it is not to be spoken to; the next question finds it again by its number.
    if !done {
        *code = None;
    }
}
/// What a tool is used on, as far as its arguments say.
pub fn about(a: &serde_json::Map<String, Value>) -> String {
    let t = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let all = [t("what"), t("wish"), t("path"), a.get("paths").and_then(|p| p[0].as_str().or(p.as_str())).unwrap_or("").into(), t("name"), t("command"), t("window")];
    let s = all.into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    let s = s.lines().next().unwrap_or("").to_string();
    rancor_core::hands::trim(if t("what").contains("://") { &s } else { s.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(&s) }, 80)
}

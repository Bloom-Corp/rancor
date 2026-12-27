//! Agents that use this computer, as Rancor sees them: who is there, what they may do, what the user is asked, what was done
//! and how it is taken back. The programs they talk to ask here first; see `mcp`.
use crate::acts::At;
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::overlay::Slot;
use crate::ring::Undo;
use crate::state::*;
use crate::views::topic;
use os::folder::{Done, Job};
use os::wire::{Ear, Halt};
use rancor_core::config::Island;
use rancor_core::gate::{Asked, Deed, Files, Question, Told, Verdict, FILES, FOLDER, ROOM};
use rancor_core::hands::{anything, Risk, Way};
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::rect;
use rancor_platform as os;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

/// How long an agent waits for an answer before it is told that there is none yet. Some give up after a minute.
const PATIENCE: Duration = Duration::from_secs(50);
/// A question nobody waits for any more goes after this.
const STALE: Duration = Duration::from_secs(150);
/// An agent that has done nothing for so long is not at work.
pub const REST: Duration = Duration::from_secs(12);
const HALTED: &str = "The user has stopped all agents. Do nothing more on this computer until they say so.";
const DENIED: &str = "The user said no. Do not look for another way to do it; ask them what they want instead.";

/// An agent that is here.
#[derive(Clone, Debug)]
pub struct Guest {
    pub pid: u32,
    pub n: u64,
    pub name: String,
    pub folder: String,
    /// What it does just now, where, and since when.
    pub doing: String,
    pub app: String,
    pub window: isize,
    pub at: Instant,
    /// Its screen in the room.
    pub screen: Option<u32>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Program,
    Thing(Risk),
    Folder(String),
}
/// Something only the user can say.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub id: u64,
    pub n: u64,
    pub agent: String,
    pub app: String,
    pub name: String,
    pub say: String,
    pub what: Ask,
    /// Where, if that is worth a line.
    pub place: String,
    /// What makes it the same question when it comes again.
    pub key: String,
    /// Since when the user can see it.
    pub shown: Option<Instant>,
    /// Whoever may use this can do everything.
    pub anything: bool,
    pub at: Instant,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Den {
    #[default]
    None,
    /// How far it is, and with what.
    Making(u8, String),
    /// How much of the disk it takes.
    There(u64),
    Failed(String),
}
/// T3 Code in the room.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Second {
    #[default]
    Off,
    Starting,
    On,
    Failed(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    No,
    Once,
    Always,
}
/// Programs that agents run in, which can be told about us.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Claude,
    Codex,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// To the question with this number: another one may have taken its place since.
    Answer(Say, u64),
    /// Stop them all, or let them go on.
    Halt(bool),
    Link(Tool, bool),
    MakeRoom,
    DropRoom,
    /// Keep a copy of what is in it, or go back to one.
    KeepRoom,
    BackTo(i64),
    /// T3 Code in it: start and stop, and pair the one on Windows with it.
    Second(bool),
    Pair,
    /// Choose a folder that is open in the room.
    Share,
    Unshare(String),
    /// Look at the screen an agent has in the room.
    Watch(u32),
    CopyLine,
    ShowLog,
}
/// What there is to see of it.
#[derive(Default)]
pub struct Crew {
    pub guests: Vec<Guest>,
    pub wanted: VecDeque<Wanted>,
    pub stopped: bool,
    pub deeds: VecDeque<Deed>,
    pub den: Den,
    pub second: Second,
    /// Copies of the room: when, and how large.
    pub copies: Vec<(i64, u64)>,
    /// How the screen of one of them looks in the room, while somebody looks at it in the island.
    pub sight: Option<(u32, std::rc::Rc<rancor_compose::Bitmap>)>,
    /// Which programs know about us, once it has been looked at.
    pub linked: HashMap<Tool, Option<bool>>,
}
impl Crew {
    /// Those at work, the last one first.
    pub fn busy(&self) -> Vec<&Guest> {
        let mut v: Vec<&Guest> = self.guests.iter().filter(|g| !self.stopped && !g.doing.is_empty() && g.at.elapsed() < REST).collect();
        v.order_key(|g| std::cmp::Reverse(g.at));
        v
    }
}

/// What nobody but this file needs.
#[derive(Default)]
pub struct Gate {
    /// Agents may come. The ear stays once it is there: a line that is open would keep a new one from being made.
    open: bool,
    ear: Option<Ear>,
    asked: u64,
    /// The line to T3 Code in the room. It ends with it.
    second: Option<(std::process::Child, std::process::ChildStdin)>,
    halt: Halt,
    /// The programs an agent was allowed until it leaves, and what it was refused lately.
    given: HashMap<u64, HashSet<String>>,
    refused: Vec<(u64, String, Instant)>,
    /// Who waits for the answer to a question.
    waiting: Option<Sender<Told>>,
    others: Vec<(u64, String, Sender<Told>)>,
    /// Things that were allowed after the agent had stopped waiting.
    passes: Vec<(u64, String, Instant)>,
    undo: Vec<(u64, Back)>,
    /// Which screen in the room is being looked at, and how to stop that.
    peep: Option<(u32, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
}
enum Back {
    Files(Job),
    Acts(Vec<Act>),
    Profile(Option<String>),
    /// Whether it was dark.
    Dark(rancor_core::config::Theme),
}

/// As its makers write it.
fn proper(name: &str) -> String {
    let l = name.to_lowercase();
    for (k, v) in [
        ("claude-code", "Claude Code"),
        ("claude code", "Claude Code"),
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("cursor", "Cursor"),
        ("opencode", "OpenCode"),
        ("gemini", "Gemini"),
        ("t3", "T3 Code"),
    ] {
        if l.starts_with(k) {
            return v.into();
        }
    }
    if name.trim().is_empty() {
        tr("An agent").into()
    } else {
        name.into()
    }
}
fn log() -> std::path::PathBuf {
    file("agents.jsonl")
}

impl App {
    /// Listen for agents, or no longer: whatever the settings say.
    pub fn hands(&mut self) {
        let on = self.st.cfg.hands.on && !self.run.hands_off;
        if on == self.gate.open {
            return;
        }
        self.gate.open = on;
        self.st.crew.stopped = false;
        if !on {
            self.gate.second = None;
            // Those who are here stay on the list, or nothing could stop them; but whatever they were allowed is gone.
            self.gate.halt.set(true);
            self.gate.undo.clear();
            self.gate.given.clear();
            self.gate.passes.clear();
            self.refuse_all(HALTED);
            self.asks();
            self.st.crew.guests.iter_mut().for_each(|g| g.doing.clear());
            if self.run.hands_off {
                self.gate.ear = None;
            } else {
                self.hold_the_room(true);
            }
            self.dirty |= topic::PILL | topic::VIEW;
            return;
        }
        self.gate.halt.set(false);
        self.hold_the_room(false);
        self.read_deeds();
        self.listen_to_keys();
        self.take_over();
        if self.gate.ear.is_some() {
            return;
        }
        let link = std::sync::Mutex::new(self.link.clone());
        self.gate.ear = Some(os::wire::listen(move |n, l, there| {
            let link = link.lock().unwrap().clone();
            let Some(l) = l else {
                link.send(Msg::Hands(n, None, None));
                return String::new();
            };
            let no = |why: &str| Told::No { why: why.into() };
            let told = match serde_json::from_str::<Asked>(l) {
                Ok(a) => {
                    let (tx, rx) = channel();
                    link.send(Msg::Hands(n, Some(a), Some(tx)));
                    let since = Instant::now();
                    loop {
                        match rx.recv_timeout(Duration::from_millis(400)) {
                            Ok(t) => break t,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if since.elapsed() < PATIENCE && there() => {}
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break Told::Wait,
                            Err(_) => break no("Rancor could not do that"),
                        }
                    }
                }
                Err(_) => no("Rancor has been updated. Start the agent again"),
            };
            serde_json::to_string(&told).unwrap_or_default()
        }));
    }
    /// What was done before this start.
    pub fn read_deeds(&mut self) {
        if !self.st.crew.deeds.is_empty() {
            return;
        }
        let t = std::fs::read_to_string(log()).unwrap_or_default();
        let all: Vec<&str> = t.lines().collect();
        if t.len() > 1_000_000 {
            // It does not grow for ever.
            let _ = rancor_core::store::write_atomic(&log(), (all[all.len() - all.len().min(2000)..].join("\n") + "\n").as_bytes());
        }
        self.st.crew.deeds = all.iter().rev().take(200).rev().filter_map(|l| serde_json::from_str(l).ok()).collect();
    }
    fn wrote(&mut self, d: Deed) {
        use std::io::Write;
        if let (Ok(mut f), Ok(s)) = (std::fs::OpenOptions::new().create(true).append(true).open(log()), serde_json::to_string(&d)) {
            let _ = writeln!(f, "{s}");
        }
        self.st.crew.deeds.push_back(d);
        if self.st.crew.deeds.len() > 200 {
            self.st.crew.deeds.pop_front();
        }
        self.dirty |= topic::VIEW;
    }
    fn guest(&mut self, n: u64) -> Option<&mut Guest> {
        self.st.crew.guests.iter_mut().find(|g| g.n == n)
    }
    fn agent(&self, n: u64) -> String {
        self.st.crew.guests.iter().find(|g| g.n == n).map_or_else(|| tr("An agent").into(), |g| g.name.clone())
    }
    /// By which name the settings know a program.
    fn known_as(&self, aumid: &str, exe: &str) -> String {
        let apps: Vec<(&str, &str)> = self.st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        match rancor_core::tasks::match_app(aumid, exe, &apps) {
            Some(i) => self.st.apps[i].id.clone(),
            None if exe.is_empty() => aumid.into(),
            None => exe.into(),
        }
    }

    pub fn handed(&mut self, n: u64, a: Option<Asked>, tx: Option<Sender<Told>>) {
        let Some(a) = a else {
            // What was held still cannot tidy up after itself.
            if let Some(g) = self.st.crew.guests.iter().find(|g| g.n == n && g.screen.is_some() && (self.st.crew.stopped || !self.gate.open)) {
                let unit = g.pid.to_string();
                os::util::thread("end", move || os::room::end(&unit));
            }
            self.st.crew.guests.retain(|g| g.n != n);
            // What was opened in the room for this time only is shut again, unless somebody else has it too.
            for f in self.gate.given.remove(&n).unwrap_or_default().iter().filter_map(|id| id.strip_prefix(FOLDER)) {
                let kept = self.st.cfg.hands.folders.iter().any(|k| k.eq_ignore_ascii_case(f)) || self.gate.given.values().any(|g| g.contains(&format!("{FOLDER}{f}")));
                if !kept {
                    let f = f.to_string();
                    os::util::thread("shut", move || os::room::unshare(&f));
                }
            }
            self.gate.undo.retain(|u| u.0 != n);
            self.gate.others.retain(|o| o.0 != n);
            self.withdraw(|w| w.n == n);
            if self.st.crew.guests.is_empty() {
                // Nobody is left to be stopped.
                self.go_on();
                self.take_over();
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Hands) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
            }
            self.dirty |= topic::PILL | topic::VIEW;
            return;
        };
        let Some(tx) = tx else { return };
        let say = |t: Told| {
            let _ = tx.send(t);
        };
        if !self.st.cfg.hands.on {
            return say(Told::No { why: "The user has switched agents off in Rancor's settings.".into() });
        }
        if self.st.crew.stopped && !matches!(a, Asked::Hello { .. } | Asked::Never { .. } | Asked::Did { .. } | Asked::Room { .. }) {
            return say(Told::No { why: HALTED.into() });
        }
        match a {
            Asked::Hello { name, folder, pid } => {
                self.st.crew.guests.push(Guest { n, pid, name: proper(&name), folder, doing: String::new(), app: String::new(), window: 0, at: Instant::now(), screen: None });
                // From now on there is a key that stops it.
                self.take_over();
                say(Told::Yes);
            }
            Asked::Never { pid } => {
                let of: Vec<u64> = self.st.crew.guests.iter().filter(|g| g.pid == pid).map(|g| g.n).collect();
                self.withdraw(|w| of.contains(&w.n));
                self.gate.others.retain(|o| !of.contains(&o.0));
                say(Told::Yes);
            }
            Asked::Ways { apps } => {
                let given = self.gate.given.get(&n).cloned().unwrap_or_default();
                let ways = apps.iter().map(|(aumid, exe)| self.st.cfg.hands.way(&self.known_as(aumid, exe), exe, &given)).collect();
                say(Told::Ways { ways });
            }
            Asked::May { app, exe, name, window, touch, risk, say, whole } => self.may(n, (app, exe, name), window, touch, risk, (say, whole, String::new()), tx),
            Asked::Room { screen } => {
                if let Some(g) = self.guest(n) {
                    g.screen = Some(screen);
                }
                self.dirty |= topic::VIEW;
                say(Told::Yes);
            }
            Asked::Did { name, say: what, ok } => {
                let app = if name == ROOM { ROOM.into() } else { self.known_as("", &name) };
                self.wrote(Deed { at: os::util::now(), agent: self.agent(n), app, say: what, ok });
                self.seems_busy(n);
                say(Told::Yes);
            }
            Asked::Agreed { apps, files } => {
                let ids: Vec<String> = apps.iter().map(|(aumid, exe)| self.known_as(aumid, exe)).chain(files.then(|| FILES.into())).collect();
                self.gate.given.entry(n).or_default().extend(ids);
                say(Told::Yes);
            }
            Asked::Wish { text } => say(self.wish(n, &text)),
            Asked::Files { what } => self.handle(n, what, tx),
            Asked::Undo => self.unhand(n, tx),
        }
    }
    /// While the island is open there is a small live picture of the screen an agent has in the room.
    pub fn look_into_the_room(&mut self) {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        let open = self.panel() == Some(&What::Live) && self.st.crew.wanted.is_empty();
        let n = self.st.crew.busy().first().filter(|g| open && g.app == ROOM).and_then(|g| g.screen);
        if n == self.gate.peep.as_ref().map(|p| p.0) {
            return;
        }
        if let Some((_, stop)) = self.gate.peep.take() {
            stop.store(true, Relaxed);
            self.st.crew.sight = None;
        }
        let Some(n) = n else { return };
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        self.gate.peep = Some((n, stop.clone()));
        let link = self.link.clone();
        os::util::thread("peep", move || {
            let Some(mut p) = os::room::Peep::at(n) else { return };
            let mut last = vec![];
            while !stop.load(Relaxed) {
                let Some(b) = p.picture() else { return };
                // Nothing is drawn again while nothing moves there.
                if b != last && !stop.load(Relaxed) {
                    if let Ok(x) = os::image::decode(&b, 480) {
                        link.send(Msg::Sight(n, x));
                    }
                    last = b;
                }
                std::thread::sleep(Duration::from_millis(450));
            }
        });
    }
    fn seems_busy(&mut self, n: u64) {
        if let Some(g) = self.guest(n) {
            g.at = Instant::now();
        }
        self.later(Tick::Hands, REST.as_millis() as u64 + 50);
        self.dirty |= topic::PILL | topic::VIEW;
    }

    #[allow(clippy::too_many_arguments)]
    fn may(&mut self, n: u64, (aumid, exe, name): (String, String, String), window: isize, touch: bool, risk: Option<Risk>, (say, whole, place): (String, String, String), tx: Sender<Told>) {
        let told = |t: Told| {
            let _ = tx.send(t);
        };
        let no = |why: &str| Told::No { why: why.into() };
        let id = if aumid == ROOM || aumid.starts_with(FOLDER) { aumid } else { self.known_as(&aumid, &exe) };
        let verdict = if id == ROOM {
            // That is what it is for.
            if self.st.cfg.hands.room {
                Verdict::Yes
            } else {
                Verdict::No("The user has shut the room.".into())
            }
        } else if let Some(f) = id.strip_prefix(FOLDER) {
            let l = f.to_lowercase();
            let open = self.st.cfg.hands.folders.iter().map(|x| x.to_lowercase()).any(|x| l == x || l.starts_with(&format!("{x}\\")));
            if open || self.gate.given.get(&n).is_some_and(|g| g.contains(&id)) {
                Verdict::Yes
            } else {
                Verdict::Ask(Question::Program)
            }
        } else {
            let given = self.gate.given.get(&n).cloned().unwrap_or_default();
            self.st.cfg.hands.may(&id, &exe, &name, touch, risk, &given)
        };
        let q = match verdict {
            Verdict::Yes => {
                if let Some(g) = self.guest(n) {
                    (g.doing, g.app, g.window) = (say, id, window);
                }
                self.seems_busy(n);
                return told(Told::Yes);
            }
            Verdict::No(why) => return told(Told::No { why }),
            Verdict::Ask(q) => q,
        };
        self.gate.refused.retain(|r| r.2.elapsed() < Duration::from_secs(120));
        self.gate.passes.retain(|p| p.2.elapsed() < Duration::from_secs(300));
        let what = match (q, id.strip_prefix(FOLDER), risk) {
            (_, Some(f), _) => Ask::Folder(f.into()),
            (Question::Thing(r), ..) => Ask::Thing(r),
            // Not one question after the other: a yes to the thing is one to the program, until the agent leaves.
            (_, _, Some(r)) if touch => Ask::Thing(r),
            _ => Ask::Program,
        };
        let key = mark(&id, &what, &say, &whole);
        if self.gate.refused.iter().any(|r| r.0 == n && r.1 == key) {
            return told(no(DENIED));
        }
        if let Some(i) = self.gate.passes.iter().position(|p| p.0 == n && p.1 == key) {
            self.gate.passes.remove(i);
            return told(Told::Yes);
        }
        let name = match &what {
            Ask::Folder(f) => f.rsplit('\\').next().unwrap_or(f).to_string(),
            _ if id == FILES => tr("Files").into(),
            _ => self.st.app_name(&id),
        };
        let at = self.st.crew.wanted.iter().position(|w| w.n == n && w.key == key);
        match at {
            // It asks again because it was told to wait.
            Some(i) => {
                self.st.crew.wanted[i].at = Instant::now();
                if i == 0 {
                    self.gate.waiting = Some(tx);
                } else {
                    self.gate.others.push((n, key, tx));
                }
            }
            None => {
                self.gate.asked += 1;
                let agent = self.agent(n);
                self.st.crew.wanted.push_back(Wanted { id: self.gate.asked, n, agent, app: id, name, say, what, place, key: key.clone(), shown: None, anything: anything(&exe), at: Instant::now() });
                if self.st.crew.wanted.len() == 1 {
                    self.gate.waiting = Some(tx);
                    self.ask_user();
                } else {
                    self.gate.others.push((n, key, tx));
                }
            }
        }
        self.later(Tick::Hands, STALE.as_millis() as u64);
        self.dirty |= topic::PILL | topic::VIEW;
    }
    /// The first question comes up where the user looks, without taking the keyboard from them.
    fn ask_user(&mut self) {
        let Some(w) = self.st.crew.wanted.front_mut() else { return };
        w.shown = Some(Instant::now());
        let w = &*w;
        let title = question(w);
        let body = w.say.clone();
        crate::uia::announce(self, &format!("{title} {body}"));
        let m = self.here();
        let isle = self.st.island().then(|| self.screen(m).and_then(|s| s.island(Island::Pill))).flatten();
        match isle {
            Some(r) if self.shown.panel.is_none() && !self.covered.contains(&m) => self.open_soft(What::Live, m, r),
            _ => {
                self.say(&title, &body);
                if let Some(t) = &mut self.st.toast {
                    (t.to, t.until) = (To::Hands, Instant::now() + PATIENCE);
                }
            }
        }
    }
    /// Nobody waits for these any more. If one of them was being asked, the next one comes up.
    fn withdraw(&mut self, gone: impl Fn(&Wanted) -> bool) {
        let first = self.st.crew.wanted.front().is_some_and(&gone);
        self.st.crew.wanted.retain(|w| !gone(w));
        if first {
            self.asks();
        }
    }
    /// After an answer the next question is due, or nothing.
    fn asks(&mut self) {
        self.gate.waiting = None;
        if self.st.toast.as_ref().is_some_and(|t| t.to == To::Hands) {
            self.st.toast = None;
        }
        self.dirty |= topic::PILL | topic::VIEW | topic::NOTES;
        let Some(w) = self.st.crew.wanted.front_mut() else {
            if self.soft && self.panel() == Some(&What::Live) {
                self.close(false);
            }
            return;
        };
        w.shown = Some(Instant::now());
        let (n, key) = (w.n, w.key.clone());
        if let Some(i) = self.gate.others.iter().position(|o| o.0 == n && o.1 == key) {
            self.gate.waiting = Some(self.gate.others.remove(i).2);
        }
        if self.panel() != Some(&What::Live) {
            self.ask_user();
        }
    }
    pub fn answer(&mut self, s: Say, id: u64) {
        // The second half of a double click is no answer to the question that has just come up.
        let read = |w: &Wanted| w.id == id && w.shown.is_some_and(|t| t.elapsed() > Duration::from_millis(450));
        if !self.st.crew.wanted.front().is_some_and(read) {
            return;
        }
        let Some(w) = self.st.crew.wanted.pop_front() else { return };
        let key = w.key.clone();
        if s == Say::No {
            self.gate.refused.push((w.n, key.clone(), Instant::now()));
        } else {
            match &w.what {
                what if s == Say::Once || matches!(what, Ask::Thing(_)) => {
                    self.gate.given.entry(w.n).or_default().insert(w.app.clone());
                }
                Ask::Folder(f) => {
                    let f = f.clone();
                    self.set(move |c| c.hands.folders.push(f));
                }
                _ => {
                    let (app, name) = (w.app.clone(), w.name.clone());
                    self.set(move |c| c.hands.learn(&app, &name, Way::Use));
                }
            }
        }
        let told = if s == Say::No { Told::No { why: DENIED.into() } } else { Told::Yes };
        // One that has stopped waiting finds the answer when it asks again. The line itself only notices after a moment.
        let late = w.at.elapsed() > PATIENCE;
        let heard = self.gate.waiting.take().is_some_and(|t| t.send(told).is_ok()) && !late;
        if s != Say::No {
            if !heard && matches!(w.what, Ask::Thing(_)) {
                self.gate.passes.push((w.n, key, Instant::now()));
            }
            if let Some(g) = self.guest(w.n).filter(|_| heard) {
                (g.doing, g.app) = (w.say.clone(), w.app.clone());
            }
            self.seems_busy(w.n);
        }
        self.asks();
    }
    fn refuse_all(&mut self, why: &str) {
        let no = || Told::No { why: why.into() };
        if let Some(t) = self.gate.waiting.take() {
            let _ = t.send(no());
        }
        for (_, _, t) in self.gate.others.drain(..) {
            let _ = t.send(no());
        }
        self.st.crew.wanted.clear();
    }
    /// Nobody waits for some of these any more, and who works has perhaps stopped.
    pub fn hands_rest(&mut self) {
        self.withdraw(|w| w.at.elapsed() >= STALE);
        if !self.st.crew.wanted.is_empty() {
            self.later(Tick::Hands, 20_000);
        }
        self.dirty |= topic::PILL | topic::VIEW;
    }

    /// The key that stops everything.
    pub fn halt(&mut self) {
        if self.st.crew.guests.is_empty() || self.st.crew.stopped {
            return;
        }
        // The flag first: whoever is pressing something sees it before the next step.
        self.gate.halt.set(true);
        self.st.crew.stopped = true;
        self.hold_the_room(true);
        self.refuse_all(HALTED);
        self.asks();
        self.wrote(Deed { at: os::util::now(), agent: String::new(), app: String::new(), say: tr("You stopped all agents").into(), ok: true });
        self.say(tr("Agents are stopped"), tr("They touch nothing until you let them go on"));
        if let Some(t) = &mut self.st.toast {
            t.to = To::Hands;
        }
    }
    /// What agents have started in the room stands still as well, and nothing of it is lost.
    fn hold_the_room(&self, on: bool) {
        let units: Vec<String> = self.st.crew.guests.iter().filter(|g| g.screen.is_some()).map(|g| g.pid.to_string()).collect();
        if !units.is_empty() {
            os::util::thread("hold", move || os::room::still(&units, on));
        }
    }
    pub fn go_on(&mut self) {
        self.gate.halt.set(false);
        if std::mem::take(&mut self.st.crew.stopped) {
            self.hold_the_room(false);
            self.dirty |= topic::PILL | topic::VIEW;
        }
    }

    pub fn hands_do(&mut self, d: Do, at: At) {
        match d {
            Do::Answer(s, id) => self.answer(s, id),
            Do::Halt(true) => self.halt(),
            Do::Halt(false) => self.go_on(),
            Do::Link(t, on) => {
                self.st.crew.linked.remove(&t);
                let link = self.link.clone();
                os::util::thread("connect", move || {
                    let r = crate::install::tell_agent(t, on);
                    link.send(Msg::Linked(t, r));
                });
            }
            Do::MakeRoom => {
                if matches!(self.st.crew.den, Den::Making(..)) {
                    return;
                }
                self.st.crew.den = Den::Making(0, String::new());
                let (link, end) = (self.link.clone(), self.link.clone());
                os::util::thread("make room", move || {
                    let step = std::sync::Mutex::new(link);
                    let r = os::room::make(|n, what| step.lock().unwrap().send(Msg::Den(Den::Making(n, what.into()))));
                    end.send(Msg::Den(match r {
                        Ok(()) => Den::There(os::room::size()),
                        Err(e) => Den::Failed(e),
                    }));
                });
            }
            Do::DropRoom => {
                self.st.crew.den = Den::Making(0, tr("Removing it…").into());
                let link = self.link.clone();
                os::util::thread("drop room", move || {
                    let ok = os::room::remove();
                    link.send(Msg::Den(if ok { Den::None } else { Den::Failed(String::new()) }));
                });
            }
            Do::KeepRoom | Do::BackTo(_) => {
                self.gate.second = None;
                self.st.crew.den = Den::Making(0, if d == Do::KeepRoom { tr("Keeping a copy…") } else { tr("Going back…") }.into());
                let link = self.link.clone();
                os::util::thread("copy room", move || {
                    let ok = if let Do::BackTo(t) = d { os::room::back(t) } else { os::room::keep() };
                    link.send(Msg::Den(if ok { Den::There(os::room::size()) } else { Den::Failed(tr("The copy could not be used. The room is as it was").into()) }));
                });
            }
            Do::Second(true) => self.second(),
            Do::Second(false) => {
                self.gate.second = None;
                self.st.crew.second = Second::Off;
            }
            Do::Pair => {
                use std::io::Write;
                if self.gate.second.as_mut().is_none_or(|s| writeln!(s.1, "pair").and_then(|_| s.1.flush()).is_err()) {
                    self.say(tr("That did not work"), "");
                }
            }
            Do::Share => {
                let link = self.link.clone();
                os::util::thread("choose", move || {
                    if let Some(f) = crate::pick::folder() {
                        link.send(Msg::Shared(f));
                    }
                });
            }
            Do::Unshare(f) => {
                let gone = f.clone();
                self.set(move |c| c.hands.folders.retain(|x| *x != f));
                if self.st.crew.guests.iter().any(|g| g.screen.is_some()) {
                    os::util::thread("unshare", move || os::room::unshare(&gone));
                }
            }
            Do::Watch(n) => {
                self.close(false);
                crate::screen::show(n);
            }
            Do::CopyLine => {
                self.copy(&crate::install::agent_line());
            }
            Do::ShowLog => {
                let _ = at;
                os::util::edit(&log().to_string_lossy());
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// T3 Code runs in the room for as long as this Rancor does, or until the user stops it.
    fn second(&mut self) {
        use std::io::BufRead;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        if matches!(self.st.crew.second, Second::Starting | Second::On) || self.run.hands_off {
            return;
        }
        let dir = os::util::data_dir().join("room");
        let c = std::env::current_exe().and_then(|e| Command::new(e).arg("--t3").current_dir(dir).creation_flags(0x0800_0000).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn());
        let Ok(mut c) = c else { return };
        let (Some(to), Some(from)) = (c.stdin.take(), c.stdout.take()) else { return };
        let pid = c.id();
        self.gate.second = Some((c, to));
        self.st.crew.second = Second::Starting;
        let link = self.link.clone();
        os::util::thread("second", move || {
            let mut failed = false;
            for l in std::io::BufReader::new(from).lines().map_while(Result::ok) {
                failed = l.starts_with("failed");
                link.send(Msg::Second(pid, Some(l)));
            }
            if !failed {
                link.send(Msg::Second(pid, None));
            }
        });
    }
    /// What it says. `None`: it has gone.
    pub fn seconded(&mut self, pid: u32, l: Option<String>) {
        if self.gate.second.as_ref().is_none_or(|s| s.0.id() != pid) {
            return;
        }
        let l = l.unwrap_or_default();
        let (what, rest) = l.split_once(' ').unwrap_or((&l, ""));
        match what {
            "ready" => {
                self.st.crew.second = Second::On;
                self.say(tr("T3 Code runs in the room"), tr("Pair it with the one on Windows in the settings"));
            }
            "pair" => {
                let mut v = rest.split(' ');
                if let (Some(port), Some(code)) = (v.next().and_then(|p| p.parse::<u16>().ok()), v.next()) {
                    // With the program if there is one here, otherwise in the browser.
                    let to = if os::util::has_scheme("t3code") {
                        format!("t3code://pair?pairingUrl=http%3A%2F%2F127.0.0.1%3A{port}%2Fpair%23token%3D{code}")
                    } else {
                        format!("http://127.0.0.1:{port}/pair#token={code}")
                    };
                    os::util::open(&to);
                }
            }
            "no" => self.say(tr("That did not work"), tr("T3 Code gave no code to pair with")),
            _ => {
                self.gate.second = None;
                self.st.crew.second = if what == "failed" { Second::Failed(rest.into()) } else { Second::Off };
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// A folder has been opened in the room.
    pub fn opened_folder(&mut self, f: &str) {
        use std::io::Write;
        if let Some(s) = &mut self.gate.second {
            let _ = writeln!(s.1, "folder {f}").and_then(|_| s.1.flush());
        }
    }
    /// The settings about agents are opened: see how things are.
    pub fn look_at_hands(&mut self) {
        self.read_deeds();
        self.st.crew.copies = os::room::copies();
        if !matches!(self.st.crew.den, Den::Making(..)) {
            self.st.crew.den = if os::room::ready().is_some() { Den::There(os::room::size()) } else { Den::None };
        }
        if self.run.hands_off {
            return;
        }
        let link = self.link.clone();
        os::util::thread("connected", move || {
            for t in [Tool::Claude, Tool::Codex] {
                link.send(Msg::Linked(t, Ok(crate::install::knows_us(t))));
            }
        });
    }
    pub fn linked(&mut self, t: Tool, r: Result<Option<bool>, String>) {
        match r {
            Ok(v) => {
                self.st.crew.linked.insert(t, v);
            }
            Err(e) => {
                self.say(tr("That did not work"), &e);
                self.look_at_hands();
            }
        }
        self.dirty |= topic::VIEW;
    }

    // What Rancor does for them itself.

    fn wish(&mut self, n: u64, text: &str) -> Told {
        let no = |why: String| Told::No { why };
        if !self.st.cfg.hands.computer {
            return no("The user keeps the settings of the computer to themselves.".into());
        }
        let l = text.trim().to_lowercase();
        use rancor_core::config::Theme;
        let theme = self.st.cfg.look.theme;
        let dark = match l.as_str() {
            "dark" | "dark look" | "dark mode" | "dark theme" => Some(Theme::Dark),
            "light" | "light look" | "light mode" | "light theme" => Some(Theme::Light),
            _ => None,
        };
        let (says, act, back) = if let Some(t) = dark {
            let says = if t == Theme::Dark { tr("Dark look") } else { tr("Light look") };
            (says.to_string(), Act::Set(std::rc::Rc::new(move |c| c.look.theme = t)), Back::Dark(theme))
        } else {
            let l = l.strip_prefix("timer ").map_or(l.clone(), |t| format!("set a timer for {t}"));
            let Some(h) = crate::search::plain(&self.st, &l) else {
                return no(format!("Rancor does not understand \"{text}\", or it is so already. It knows such as: volume 30, brightness 60, quiet until 3 pm, stay awake for 2 hours, timer 10 min, dark look, gaming profile, leave the profile."));
            };
            let bright = self.st.screens.first().map_or(50, |s| (s.level * 100.0).round() as u8);
            let back = match &h.act {
                Act::Loud(_) => Back::Acts(vec![Act::Loud((self.st.sound.volume * 100.0).round() as u8)]),
                Act::Bright(_) => Back::Acts(vec![Act::Bright(bright)]),
                Act::QuietFor(_) | Act::Quiet => Back::Acts(vec![Act::Quiet]),
                Act::Awake(Some(_)) => Back::Acts(vec![Act::Awake(None)]),
                Act::Awake(None) => Back::Acts(vec![Act::Awake(Some(i64::MAX))]),
                Act::Timer(_) => Back::Acts(vec![Act::TimerStop]),
                Act::Dim => Back::Acts(vec![Act::Dim]),
                Act::Profile(_) => Back::Profile(self.st.profile.as_ref().map(|p| p.1.clone())),
                // Files have a tool of their own, and the rest needs somebody sitting here.
                _ => return no("That is for the user to do. For files use the tool `files`.".into()),
            };
            (h.title.clone(), h.act, back)
        };
        self.act(act, self.nowhere());
        self.gate.undo.push((n, back));
        let says = says.trim().to_string();
        if let Some(g) = self.guest(n) {
            (g.doing, g.app, g.window) = (says.clone(), String::new(), 0);
        }
        self.wrote(Deed { at: os::util::now(), agent: self.agent(n), app: String::new(), say: says.clone(), ok: true });
        self.seems_busy(n);
        Told::Text { text: format!("Done: {says}") }
    }
    fn nowhere(&self) -> At {
        At { monitor: self.here(), slot: Slot::Pop, from: rect(0.0, 0.0, 0.0, 0.0), x: 0.0, y: 0.0 }
    }
    fn handle(&mut self, n: u64, f: Files, tx: Sender<Told>) {
        let no = |why: String| {
            let _ = tx.send(Told::No { why });
        };
        // First what is written there, then where it really leads.
        if let Err(why) = f.sound() {
            return no(why);
        }
        let f = f.led(os::util::real);
        if let Err(why) = f.sound() {
            return no(why);
        }
        if let Some(p) = f.paths().into_iter().find(|p| !std::path::Path::new(p).exists()) {
            return no(format!("there is no {p}"));
        }
        if let Files::Zip { to, .. } = &f {
            if std::path::Path::new(to).exists() {
                return no(format!("there is already a {to}"));
            }
        }
        let last = |p: &str| p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p).to_string();
        let what = |p: &[String]| match p {
            [one] => last(one),
            _ => {
                let more = if p.len() > 3 { format!(" +{}", p.len() - 3) } else { String::new() };
                p.iter().take(3).map(|p| last(p)).collect::<Vec<_>>().join(", ") + &more
            }
        };
        let say = match &f {
            Files::Move { paths, to } => format!("{}: {} → {}", tr("Move"), what(paths), last(to)),
            Files::Copy { paths, to } => format!("{}: {} → {}", tr("Copy"), what(paths), last(to)),
            Files::Rename { path, name } => format!("{}: {} → {name}", tr("Rename"), last(path)),
            Files::Folder { to, name } => format!("{}: {name} → {}", tr("New folder"), last(to)),
            Files::Bin { paths } => format!("{}: {}", tr("Into the recycle bin"), what(paths)),
            Files::Zip { paths, to } => format!("{}: {} → {}", tr("Zip"), what(paths), last(to)),
        };
        let risk = matches!(f, Files::Bin { .. }).then_some(Risk::Delete);
        let from = f.paths().first().and_then(|p| p.rsplit_once('\\')).map(|p| p.0.to_string());
        let place = match &f {
            Files::Move { to, .. } | Files::Copy { to, .. } | Files::Zip { to, .. } => format!("{} → {to}", from.unwrap_or_default()),
            Files::Folder { to, .. } => to.clone(),
            Files::Rename { .. } | Files::Bin { .. } => from.unwrap_or_default(),
        };
        // The same way as for a program; the answer comes to us instead of to the agent.
        let (ask, heard) = channel();
        self.may(n, (FILES.into(), String::new(), tr("Files").into()), 0, true, risk, (say.clone(), serde_json::to_string(&f).unwrap_or_default(), place), ask);
        match heard.try_recv() {
            Ok(Told::Yes) => {}
            Ok(t) => {
                let _ = tx.send(t);
                return;
            }
            Err(_) => {
                // Asked. Once there is an answer it comes back with the same request.
                let link = self.link.clone();
                os::util::thread("answer", move || match heard.recv_timeout(PATIENCE - Duration::from_secs(2)) {
                    Ok(Told::Yes) => link.send(Msg::Handle(n, f, say, tx)),
                    Ok(t) => {
                        let _ = tx.send(t);
                    }
                    Err(_) => {
                        let _ = tx.send(Told::Wait);
                    }
                });
                return;
            }
        }
        self.handle_now(n, f, say, tx);
    }
    pub fn handle_now(&mut self, n: u64, f: Files, say: String, tx: Sender<Told>) {
        let job = match f {
            Files::Move { paths, to } => Job::Move(paths, to),
            Files::Copy { paths, to } => Job::Copy(paths, to),
            Files::Rename { path, name } => Job::Rename(path, name),
            Files::Folder { to, name } => Job::NewFolder(to, name),
            Files::Bin { paths } => Job::Bin(paths),
            Files::Zip { paths, to } => Job::Pack(paths, to),
        };
        if self.run.hands_off {
            return;
        }
        let link = self.link.clone();
        os::folder::work(0, job, move |d| link.send(Msg::HandsDone(n, say, d, tx)));
    }
    pub fn hands_done(&mut self, n: u64, say: String, d: Done, tx: Sender<Told>) {
        let ok = !d.failed;
        let text = match (ok, d.made.as_slice()) {
            (false, _) => "Not all of it worked.".to_string(),
            (_, []) => "Done.".into(),
            (_, v) => format!("Done: {}", v.iter().take(10).cloned().collect::<Vec<_>>().join(", ")),
        };
        self.wrote(Deed { at: os::util::now(), agent: self.agent(n), app: FILES.into(), say, ok });
        if let Some(j) = d.undo {
            // The user can take it back as well, from the island.
            self.undo = Some(Undo::Files(j.clone()));
            self.gate.undo.push((n, Back::Files(j)));
            self.flash(Flash::Made(d.made.first().cloned().unwrap_or_default(), d.made.len(), true), 6000);
        }
        self.seems_busy(n);
        let _ = tx.send(if ok { Told::Text { text } } else { Told::No { why: text } });
    }
    fn unhand(&mut self, n: u64, tx: Sender<Told>) {
        let Some(i) = self.gate.undo.iter().rposition(|u| u.0 == n) else {
            let _ = tx.send(Told::No { why: "There is nothing left to take back.".into() });
            return;
        };
        let back = self.gate.undo.remove(i).1;
        self.wrote(Deed { at: os::util::now(), agent: self.agent(n), app: String::new(), say: tr("Undo").into(), ok: true });
        self.seems_busy(n);
        match back {
            Back::Files(j) => {
                // Not twice, if the user wants it back as well.
                self.undo = None;
                if matches!(self.st.flash, Some((Flash::Made(..), _))) {
                    self.st.flash = None;
                    self.dirty |= topic::PILL;
                }
                os::folder::work(0, j, move |d| {
                    let _ = tx.send(if d.failed { Told::No { why: "Not all of it could be put back.".into() } } else { Told::Text { text: "It is as it was.".into() } });
                });
                return;
            }
            Back::Acts(v) => v.into_iter().for_each(|a| self.act(a, self.nowhere())),
            Back::Profile(p) => self.want_profile(crate::profile::Wish { back: true, ..crate::profile::Wish::new(p) }),
            Back::Dark(t) => self.set(move |c| c.look.theme = t),
        }
        let _ = tx.send(Told::Text { text: "It is as it was.".into() });
    }
}
/// What makes a question the same question.
fn mark(app: &str, what: &Ask, say: &str, whole: &str) -> String {
    match what {
        Ask::Thing(r) => format!("{app}\n{r:?}\n{say}\n{whole}"),
        _ => app.into(),
    }
}
/// What the user is asked, in one line.
pub fn question(w: &Wanted) -> String {
    let t = match &w.what {
        Ask::Program => tr("{a} wants to use {b}"),
        Ask::Folder(_) => tr("{a} asks for the folder {b}"),
        Ask::Thing(Risk::Start) => tr("{a} wants to start something in {b}"),
        Ask::Thing(Risk::Send) => tr("{a} wants to send something in {b}"),
        Ask::Thing(Risk::Buy) => tr("{a} wants to buy or pay something in {b}"),
        Ask::Thing(Risk::Delete) => tr("{a} wants to delete something in {b}"),
    };
    t.replace("{a}", &w.agent).replace("{b}", &w.name)
}

/// Somebody is at work, for pictures of it.
pub fn sample(st: &mut State, mode: &str) {
    let g = |n, name: &str, app: &str, doing: &str, screen| Guest {
        n,
        pid: 0,
        name: name.into(),
        folder: r"C:\code\shop".into(),
        doing: doing.into(),
        app: app.into(),
        window: 0,
        at: Instant::now(),
        screen,
    };
    let c = &mut st.crew;
    c.guests = vec![g(1, "Claude Code", "Notes", "Write \"Milk, bread\" → List, Press \"Save\"", None), g(2, "Codex", ROOM, "npm test", Some(10))];
    if mode == "room" {
        c.guests.swap(0, 1);
        c.guests.truncate(1);
    }
    c.stopped = mode == "halt";
    let what = match mode {
        "ask" => Some(Ask::Program),
        "delete" => Some(Ask::Thing(Risk::Delete)),
        "folder" => Some(Ask::Folder(r"C:\code\shop".into())),
        _ => None,
    };
    if let Some(what) = what {
        let say = if mode == "folder" { tr("Open this folder in the room").to_string() } else { format!("{} \"{}\"", tr("Press"), if mode == "delete" { "Delete note" } else { "New note" }) };
        c.wanted.push_back(Wanted {
            id: 0,
            place: String::new(),
            key: String::new(),
            shown: None,
            n: 1,
            agent: "Claude Code".into(),
            app: if mode == "folder" { format!("{FOLDER}x") } else { "Notes".into() },
            name: if mode == "folder" { "shop" } else { "Notes" }.into(),
            say,
            what,
            anything: false,
            at: Instant::now(),
        });
    }
    let d = |ago: i64, agent: &str, app: &str, say: &str, ok| Deed { at: os::util::now() - ago, agent: agent.into(), app: app.into(), say: say.into(), ok };
    c.deeds = VecDeque::from([
        d(9000, "Codex", ROOM, "npm test", false),
        d(700, "Claude Code", FILES, &format!("{}: invoice.pdf → Documents", tr("Move")), true),
        d(20, "Claude Code", "Notes", &format!("{} \"Save\"", tr("Press")), true),
    ]);
    c.linked = HashMap::from([(Tool::Claude, Some(true)), (Tool::Codex, Some(false))]);
    c.den = Den::There(3_600_000_000);
    c.copies = vec![(os::util::now() - 5400, 42_000_000), (os::util::now() - 90_000, 40_000_000)];
    c.second = Second::On;
    st.cfg.hands.on = true;
    st.cfg.hands.folders = vec![r"C:\code\shop".into()];
    st.cfg.hands.learn("Notes", "Notes", Way::Use);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_question_is_the_same_only_for_the_same_thing() {
        assert_eq!(mark("a", &Ask::Program, "x", ""), mark("a", &Ask::Program, "y", "1"));
        assert_ne!(mark("a", &Ask::Thing(Risk::Send), "x", ""), mark("a", &Ask::Thing(Risk::Send), "y", ""), "a yes to one message is none to the next");
        assert_ne!(mark("a", &Ask::Thing(Risk::Delete), "2 files", "a b"), mark("a", &Ask::Thing(Risk::Delete), "2 files", "c d"));
    }
    #[test]
    fn names_as_people_know_them() {
        assert_eq!(proper("claude-code"), "Claude Code");
        assert_eq!(proper("codex-mcp-client"), "Codex");
        assert_eq!(proper("My Agent"), "My Agent");
    }
}

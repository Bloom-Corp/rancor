//! Other devices in the net at home: an Android phone with KDE Connect on it, and other computers with Rancor. What the
//! phone tells goes to the same places as what an iPhone tells; computers share the clipboard, files and one pointer.
use crate::app::App;
use crate::jobs::Msg;
use crate::state::*;
use crate::ui::g;
use crate::views::topic;
use rancor_core::config;
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::link::{Friend, Kind, Packet, Pad, Side, Who, Why, PORT, VERSION};
use rancor_core::stash::StashKind;
use rancor_platform as os;
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::link::{Cmd, Event, Link, Own, Setup};
use rancor_platform::media::{self, Track};
use rancor_platform::notify::Note;
use rancor_platform::util;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Instant;

/// In front of the name of an app that is on an Android phone. It begins like those of an iPhone, as most is the same.
pub const APP: &str = "phone:android:";
/// The numbers of its notifications begin above those of an iPhone.
const HIGH: u32 = 3 << 30;
/// The longest text that goes over by itself.
const TEXT: usize = 1 << 20;
/// Of a folder no more files than that.
const MANY: usize = 2000;

/// What can be done with them.
#[derive(Clone, Debug, PartialEq)]
pub enum Fr {
    /// Look for new ones, or no longer.
    Meet(bool),
    Ask(String),
    /// Both show the same code, or not.
    Same(bool),
    /// Choose files for this one.
    Files(String),
    /// Something from the shelf.
    Kept(String, u64),
    Clipboard(String),
    /// Let the phone ring.
    Find(String),
    Remove(String),
    /// Write an answer to this notification, or press the button with that number on it.
    Reply(u32),
    Press(u32, usize),
    /// Its screen in a window here.
    Screen,
    /// No more of what is on its way.
    Stop,
}
/// What belongs to a notification that came from there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Far {
    from: String,
    key: String,
    /// It can be answered, by this name.
    reply: String,
    pub buttons: Vec<String>,
}
impl Far {
    pub fn answers(&self) -> bool {
        !self.reply.is_empty()
    }
}
/// The code both show.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub code: String,
    /// They asked, so we have to say yes.
    pub ask: bool,
}
#[derive(Default)]
pub struct Friends {
    link: Option<Link>,
    starting: bool,
    pub here: HashMap<String, Who>,
    pub battery: HashMap<String, (u8, bool)>,
    pub meeting: bool,
    pub near: Vec<Who>,
    pub asked: Option<String>,
    pub shown: Option<Shown>,
    pub over: Option<Why>,
    /// Another program has the door everybody knocks on.
    pub taken: bool,
    pub failed: bool,
    pub notes: HashMap<u32, Far>,
    next: u32,
    /// The notification that is being answered.
    pub answering: Option<u32>,
    /// What plays on the phone: on which one, and by what name it knows the player.
    tracks: Vec<(String, String, Track, String)>,
    /// What was on the clipboard last, wherever it came from, and when that was, in milliseconds.
    told: (String, i64),
    sent: String,
    loads: HashSet<u32>,
    free: Option<bool>,
}
impl Friends {
    pub fn on(&self) -> bool {
        self.link.is_some()
    }
    fn say(&self, c: Cmd) {
        if let Some(l) = &self.link {
            l.send(c);
        }
    }
    fn tell(&self, id: &str, kind: &str, body: serde_json::Value) {
        self.say(Cmd::Say(id.into(), Packet::new(kind, body)));
    }
    pub fn track(&self) -> Option<Track> {
        self.tracks.iter().find(|t| t.2.playing).or(self.tracks.last()).map(|t| t.2.clone())
    }
    /// Those files can go to right now.
    pub fn ready<'a>(&'a self, cfg: &'a config::Link) -> impl Iterator<Item = &'a Friend> {
        cfg.friends.iter().filter(|f| self.here.contains_key(&f.id))
    }
}
/// A picture or a disk, and so on: what stands for such a device.
pub fn glyph(k: Kind) -> char {
    if k.computer() {
        g::LAPTOP
    } else {
        g::PHONE
    }
}
/// Those that belong to us, for the small programs: their sign, their name, their number.
pub fn known() -> Vec<(char, String, String)> {
    let c = config::Config::load(&util::data_dir().join("config.toml")).link;
    if c.on {
        c.friends.into_iter().map(|f| (glyph(f.kind), f.name, f.id)).collect()
    } else {
        vec![]
    }
}
/// Everything in these folders, and the files themselves.
fn all_of(files: Vec<String>) -> Vec<String> {
    let (mut out, mut todo) = (vec![], files);
    while let Some(p) = todo.pop() {
        if out.len() >= MANY {
            break;
        }
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => todo.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().into_owned())),
            Ok(m) if m.is_file() => out.push(p),
            _ => {}
        }
    }
    out.reverse();
    out
}
fn picture_file(name: &str) -> std::path::PathBuf {
    util::data_dir().join("phone").join(format!("android-{}.png", &util::sha256(name.as_bytes())[..16]))
}
/// The picture of one of its apps, as the phone sent it with a notification.
pub fn icon(name: &str) -> Option<os::image::Pixels> {
    os::image::load(&picture_file(name).to_string_lossy(), 128).ok()
}
/// Who we are: made once, the key stays with Windows.
fn ourselves(friends: Vec<Friend>, dir: std::path::PathBuf) -> Option<Setup> {
    let file = util::data_dir().join("link.cer");
    let kept = std::fs::read(&file).ok().and_then(|der| {
        let (_, id) = os::link::inside(&der)?;
        Some((Own::load(&id, &der).ok()?, der, id))
    });
    let (own, der, id) = match kept {
        Some(k) => k,
        None => {
            let id = util::sha256(os::share::secret().as_bytes()).get(..32)?.to_string();
            let (own, der) = Own::make(&id).ok()?;
            std::fs::create_dir_all(util::data_dir()).ok()?;
            std::fs::write(&file, &der).ok()?;
            (own, der, id)
        }
    };
    let name = Some(rancor_core::link::plain(&std::env::var("COMPUTERNAME").unwrap_or_default())).filter(|n| !n.is_empty()).unwrap_or_else(|| "PC".into());
    let kind = if os::power::battery().is_some() { Kind::Laptop } else { Kind::Desktop };
    // A trial talks to itself only.
    let only: Vec<Ipv4Addr> = std::env::var("RANCOR_LINK").unwrap_or_default().split(',').filter_map(|a| a.parse().ok()).collect();
    let at = only.first().copied().unwrap_or(Ipv4Addr::UNSPECIFIED);
    let name = if at.is_loopback() { format!("{name} {}", at.octets()[3]) } else { name };
    let dir = if only.is_empty() { dir } else { util::data_dir().join("received") };
    Some(Setup { me: Who { id, name, kind, port: PORT, version: VERSION, takes: vec![] }, own, der, friends, dir, at, also: only.into_iter().skip(1).collect() })
}
/// Rancor is removed from this computer.
pub fn forget() {
    if let Some((_, id)) = std::fs::read(util::data_dir().join("link.cer")).ok().and_then(|d| os::link::inside(&d)) {
        os::link::forget(&id);
    }
}

impl App {
    /// The settings about them are different now, or it is the beginning.
    pub fn friends_changed(&mut self, was: &config::Link) {
        let now = self.st.cfg.link.clone();
        // An automatic check opens nothing to the net, except to itself.
        let on = now.on && (!self.run.hands_off || std::env::var_os("RANCOR_LINK").is_some());
        if on != (self.st.friends.on() || self.st.friends.starting) {
            self.st.notes.retain(|n| !n.aumid.starts_with(APP));
            self.st.friends = Friends { starting: on, told: std::mem::take(&mut self.st.friends.told), ..Default::default() };
            if on {
                let (link, dir) = (self.link.clone(), self.st.folder(config::DOWNLOADS));
                let post = self.link.post(Msg::Friend);
                util::thread("link", move || {
                    let l = ourselves(now.friends, dir.into()).and_then(|s| Link::start(s, post).ok());
                    link.send(Msg::FriendsOn(l));
                });
            }
            self.tune();
        } else if on && was.friends != now.friends {
            self.st.friends.say(Cmd::Friends(now.friends.clone()));
            for f in &now.friends {
                if !f.notes && was.friends.iter().any(|w| w.id == f.id && w.notes) {
                    let gone: Vec<u32> = self.st.friends.notes.iter().filter(|n| n.1.from == f.id).map(|n| *n.0).collect();
                    self.st.notes.retain(|n| !gone.contains(&n.id));
                }
                if !f.music {
                    self.st.friends.tracks.retain(|t| t.0 != f.id);
                }
            }
            self.tune();
        }
        self.dirty |= topic::NOTES | topic::VIEW | topic::POWER;
    }
    pub fn friends_on(&mut self, l: Option<Link>) {
        let f = &mut self.st.friends;
        if !std::mem::take(&mut f.starting) {
            return;
        }
        f.failed = l.is_none();
        f.link = l;
        // What has changed while it began.
        f.say(Cmd::Friends(self.st.cfg.link.friends.clone()));
        f.free = None;
        if f.meeting {
            f.say(Cmd::Meet(true));
        }
        self.friends_free();
        self.dirty |= topic::VIEW;
    }
    /// The pointer does not leave a game or a film, nor a screen that is locked.
    pub fn friends_free(&mut self) {
        let free = self.visible && !self.game && self.covered.is_empty();
        let f = &mut self.st.friends;
        if f.on() && f.free != Some(free) {
            f.free = Some(free);
            f.say(Cmd::Free(free));
        }
    }
    /// Another net, or awake again.
    pub fn friends_call(&self) {
        self.st.friends.say(Cmd::Call);
    }
    fn friend_named(&self, id: &str) -> String {
        self.st.cfg.link.friends.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_default()
    }

    pub fn friend(&mut self, e: Event) {
        if !self.st.friends.on() && !self.st.friends.starting {
            return;
        }
        let f = &mut self.st.friends;
        match e {
            Event::Taken => f.taken = true,
            Event::Near(v) => f.near = v,
            Event::Code(id, code, ask) => {
                let name = f.near.iter().find(|w| w.id == id).map(|w| w.name.clone()).unwrap_or_default();
                // Whoever does not see it hears it, letter by letter.
                let said = format!("{name}: {}", code.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" "));
                (f.shown, f.over) = (Some(Shown { id, name, code, ask }), None);
                crate::uia::announce(self, &said);
                if ask && self.panel() != Some(&What::Settings(Page::Friends)) {
                    self.open(What::Settings(Page::Friends), None, None);
                }
            }
            Event::Paired(new) => {
                (f.shown, f.asked, f.over, f.near) = (None, None, None, vec![]);
                f.meeting = false;
                f.say(Cmd::Meet(false));
                let name = new.name.clone();
                self.set(|c| {
                    c.link.friends.retain(|x| x.id != new.id);
                    c.link.friends.push(new.clone());
                });
                self.flash(Flash::Copied(tr("{} belongs to you now").replace("{}", &name)), 2600);
            }
            Event::Over(_, why) => (f.shown, f.asked, f.over) = (None, None, Some(why)),
            Event::Left(id) => {
                let name = self.friend_named(&id);
                self.friend_gone(&id);
                self.set(|c| c.link.friends.retain(|x| x.id != id));
                self.say(&name, tr("It does not want to be connected to this computer any more"));
            }
            Event::At(id, at) => self.set(|c| c.link.friends.iter_mut().filter(|x| x.id == id).for_each(|x| x.at.clone_from(&at))),
            Event::Here(w) => {
                let id = w.id.clone();
                f.here.insert(id.clone(), w.clone());
                let Some(me) = self.st.cfg.link.friends.iter().find(|x| x.id == id).cloned() else { return };
                if me.name != w.name && !w.name.is_empty() {
                    self.set(|c| c.link.friends.iter_mut().filter(|x| x.id == id).for_each(|x| x.name.clone_from(&w.name)));
                }
                self.friend_begins(&me, &w);
            }
            Event::Gone(id) => self.friend_gone(&id),
            Event::Got(id, p, pic) => self.friend_says(id, p, pic),
            Event::Load(n, _, comes, _, size, done) => {
                f.loads.insert(n);
                if self.working.is_none() {
                    let part = if size > 0 { (done * 100 / size) as u8 } else { 0 };
                    self.flash(Flash::Work(if comes { g::DOWNLOAD } else { g::SEND }, if comes { tr("Receiving") } else { tr("Sending") }, part), 30_000);
                }
            }
            Event::Came(n, id, path) => {
                f.loads.remove(&n);
                match path {
                    Some(p) => self.flash(Flash::Loaded(p), 4500),
                    None => {
                        self.friend_quiet();
                        let name = self.friend_named(&id);
                        self.say(&name, tr("A file did not get here in one piece"));
                    }
                }
            }
            Event::Sent(n, id, ok) => {
                f.loads.remove(&n);
                self.friend_quiet();
                let name = self.friend_named(&id);
                if ok {
                    self.flash(Flash::Copied(tr("Sent to {}").replace("{}", &name)), 2200);
                } else {
                    self.say(&name, tr("Not everything got there"));
                }
            }
            Event::Went(to) => {
                if let Some(id) = to {
                    let name = self.friend_named(&id);
                    self.flash(Flash::Copied(tr("The pointer is on {}").replace("{}", &name)), 2600);
                }
            }
            Event::Stands(id, side) => {
                if self.st.cfg.link.friends.iter().any(|x| x.id == id && x.side != side) {
                    self.set(|c| c.link.friends.iter_mut().filter(|x| x.id == id).for_each(|x| x.side = side));
                }
            }
            Event::Held(by) => {
                if let Some(id) = by {
                    let name = self.friend_named(&id);
                    self.flash(Flash::Copied(tr("{} has the pointer").replace("{}", &name)), 1800);
                }
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// The sign that something is on its way goes.
    fn friend_quiet(&mut self) {
        if self.working.is_none() && self.st.friends.loads.is_empty() && matches!(self.st.flash, Some((Flash::Work(..), _))) {
            self.st.flash = None;
            self.dirty |= topic::PILL;
        }
    }
    fn friend_begins(&mut self, me: &Friend, w: &Who) {
        let f = &self.st.friends;
        if let Some(b) = &self.st.battery {
            f.tell(&me.id, "kdeconnect.battery", json!({ "currentCharge": b.percent, "isCharging": b.plugged, "thresholdEvent": 0 }));
        }
        // Whoever copied something last tells the other.
        if me.clipboard && !f.told.0.is_empty() {
            f.tell(&me.id, "kdeconnect.clipboard.connect", json!({ "content": f.told.0, "timestamp": f.told.1 }));
        }
        if !w.kind.computer() {
            if me.notes {
                f.tell(&me.id, "kdeconnect.notification.request", json!({ "request": true }));
            }
            if me.music {
                f.tell(&me.id, "kdeconnect.mpris.request", json!({ "requestPlayerList": true }));
            }
        }
        self.st.friends.sent.clear();
        self.friends_song();
    }
    fn friend_gone(&mut self, id: &str) {
        let f = &mut self.st.friends;
        f.here.remove(id);
        f.battery.remove(id);
        f.tracks.retain(|t| t.0 != id);
        let gone: HashSet<u32> = f.notes.iter().filter(|n| n.1.from == id).map(|n| *n.0).collect();
        f.notes.retain(|_, n| n.from != id);
        if f.answering.is_some_and(|n| gone.contains(&n)) {
            f.answering = None;
        }
        self.st.notes.retain(|n| !gone.contains(&n.id));
        if self.st.phone.call.as_ref().is_some_and(|c| c.uid == u32::MAX) {
            self.st.phone.call = None;
        }
        self.tune();
        self.dirty |= topic::NOTES | topic::POWER | topic::PILL | topic::VIEW;
    }

    fn friend_says(&mut self, id: String, p: Packet, pic: Option<Vec<u8>>) {
        let Some(me) = self.st.cfg.link.friends.iter().find(|x| x.id == id).cloned() else { return };
        match p.kind.as_str() {
            "kdeconnect.battery" => {
                let Some(v) = p.number("currentCharge").filter(|v| (0.0..=100.0).contains(v)) else { return };
                let (now, plugged) = (v as u8, p.yes("isCharging"));
                let was = self.st.friends.battery.insert(id, (now, plugged));
                if now <= 15 && !plugged && was.is_none_or(|w| w.0 > 15 || w.1) {
                    self.flash(Flash::Phone(Some(now)), 3500);
                }
                self.dirty |= topic::POWER;
            }
            k @ ("kdeconnect.clipboard" | "kdeconnect.clipboard.connect") if me.clipboard => {
                let t = p.text("content").to_string();
                let at = p.number("timestamp").unwrap_or(0.0) as i64;
                // Only what is newer than ours, if it was copied before they met.
                if t.is_empty() || t == self.st.friends.told.0 || k.ends_with("connect") && at <= self.st.friends.told.1 {
                    return;
                }
                self.st.friends.told = (t.clone(), util::now_ms());
                self.copy(&t);
            }
            "kdeconnect.notification" if me.notes => self.friend_note(&me, p, pic),
            "kdeconnect.telephony" if me.calls => {
                let who = [p.text("contactName"), p.text("phoneNumber")].into_iter().find(|s| !s.is_empty()).unwrap_or(tr("Unknown number")).to_string();
                let on = matches!(p.text("event"), "ringing" | "talking") && !p.yes("isCancel");
                if !on {
                    if self.st.phone.call.as_ref().is_some_and(|c| c.uid == u32::MAX) {
                        self.st.phone.call = None;
                    }
                } else if !self.quiet() {
                    self.st.phone.call = Some(crate::phone::Call { uid: u32::MAX, who, app: me.name, talking: p.text("event") == "talking", yes: false, no: false });
                }
                self.dirty |= topic::PILL;
            }
            "kdeconnect.mpris" if me.music => self.friend_song(&me, &p, pic),
            "kdeconnect.mpris.request" if me.music => self.friend_plays(&p),
            "kdeconnect.mousepad.request" if self.st.cfg.link.pad && !me.kind.computer() => {
                if let Some(p) = Pad::read(&p) {
                    os::link::pad(&p);
                }
            }
            "kdeconnect.ping" => {
                let t = p.text("message");
                self.say(&me.name, if t.is_empty() { "Ping!" } else { t });
            }
            "kdeconnect.findmyphone.request" => {
                if let Some(s) = os::alarm::sounds().first() {
                    os::alarm::play(Some(s), false);
                }
                self.say(&me.name, tr("Here I am"));
            }
            "kdeconnect.share.request" => {
                let (t, url) = (p.text("text").trim().to_string(), p.text("url").trim().to_string());
                if url.starts_with("https://") || url.starts_with("http://") {
                    // It is offered, not opened.
                    self.flash(Flash::Code(url), 9000);
                } else if !t.is_empty() && t.len() <= TEXT && self.copy(&t) {
                    self.flash(Flash::Written(t), 4500);
                }
            }
            _ => {}
        }
    }
    fn friend_note(&mut self, me: &Friend, p: Packet, pic: Option<Vec<u8>>) {
        let key = p.text("id").to_string();
        let f = &mut self.st.friends;
        let known = f.notes.iter().find(|n| n.1.key == key && n.1.from == me.id).map(|n| *n.0);
        if p.yes("isCancel") {
            if let Some(n) = known {
                f.notes.remove(&n);
                if f.answering == Some(n) {
                    f.answering = None;
                }
                self.st.notes.retain(|x| x.id != n);
                if self.st.toast.as_ref().is_some_and(|t| t.note.id == n) {
                    self.st.toast = None;
                }
                self.dirty |= topic::NOTES;
            }
            return;
        }
        let app = p.text("appName").trim().to_string();
        let (title, body) = (p.text("title").trim(), p.text("text").trim());
        let (title, body) = if title.is_empty() && body.is_empty() { (app.as_str(), p.text("ticker").trim()) } else { (title, body) };
        if key.is_empty() || app.is_empty() || body.is_empty() && title.is_empty() {
            return;
        }
        let aumid = format!("{APP}{app}");
        if let Some(b) = pic.filter(|b| b.starts_with(b"\x89PNG")) {
            let (path, k, link) = (picture_file(&app), aumid.clone(), self.link.clone());
            util::thread("picture", move || {
                // Read and written anew, so that nothing is kept that is no picture.
                if let Ok(mut i) = os::image::decode(&b, 128) {
                    i.round(i.w as f32 * 0.225);
                    let _ = path.parent().map(std::fs::create_dir_all);
                    let _ = os::image::save_png(&path, &i);
                    link.send(Msg::FriendIcon(k));
                }
            });
        }
        let n = known.unwrap_or_else(|| {
            f.next += 1;
            HIGH | f.next
        });
        let buttons = p.body["actions"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).filter(|a| !a.trim().is_empty()).take(3).map(String::from).collect();
        f.notes.insert(n, Far { from: me.id.clone(), key, reply: p.text("requestReplyId").into(), buttons });
        let at = p.number("time").filter(|t| *t > 1e12 && *t < 1e14).map_or_else(util::now, |t| (t / 1000.0) as i64).min(util::now());
        let x = Note { id: n, app: app.clone(), aumid: aumid.clone(), title: title.into(), body: body.into(), at, face: None };
        self.st.names.insert(aumid.clone(), app);
        let same = self.st.notes.iter().any(|o| o.id == n && o.title == x.title && o.body == x.body);
        // The same message has come to the app on the computer.
        if self.st.notes.iter().any(|o| !crate::phone::is(o) && o.title == x.title && o.body == x.body && (o.at - x.at).abs() < 180) {
            return;
        }
        self.st.notes.retain(|o| o.id != n);
        let i = self.st.notes.iter().position(|o| o.at <= x.at).unwrap_or(self.st.notes.len());
        self.st.notes.insert(i, x.clone());
        self.dirty |= topic::NOTES;
        let muted = self.st.cfg.alerts.muted.contains(&aumid);
        if !p.yes("silent") && !same && !muted {
            self.toast(x);
        }
    }
    /// The picture of an app is here now.
    pub fn friend_icon(&mut self, key: String) {
        self.st.icons.borrow_mut().remove(&key);
        self.dirty |= topic::NOTES | topic::ICONS;
    }
    fn friend_song(&mut self, me: &Friend, p: &Packet, pic: Option<Vec<u8>>) {
        let f = &mut self.st.friends;
        if let Some(all) = p.body["playerList"].as_array() {
            let names: Vec<&str> = all.iter().filter_map(|v| v.as_str()).take(12).collect();
            f.tracks.retain(|t| t.0 != me.id || names.contains(&t.1.as_str()));
            for n in names {
                f.tell(&me.id, "kdeconnect.mpris.request", json!({ "player": n, "requestNowPlaying": true, "requestVolume": true }));
            }
            return self.tune();
        }
        let player = p.text("player").to_string();
        if player.is_empty() {
            return;
        }
        if p.yes("transferringAlbumArt") {
            let Some(t) = f.tracks.iter_mut().find(|t| t.0 == me.id && t.1 == player && t.3 == p.text("albumArtUrl")) else { return };
            t.2.cover = pic.and_then(|b| os::image::decode(&b, 640).ok()).map(Arc::new);
            return self.tune();
        }
        let Some(title) = p.body["title"].as_str() else { return };
        let (art, app) = (p.text("albumArtUrl").to_string(), format!("{APP}{player}"));
        let old = f.tracks.iter().position(|t| t.0 == me.id && t.1 == player).map(|i| f.tracks.remove(i));
        if title.is_empty() {
            return self.tune();
        }
        let cover = old.as_ref().filter(|o| o.3 == art && !art.is_empty()).and_then(|o| o.2.cover.clone());
        if cover.is_none() && !art.is_empty() && old.is_none_or(|o| o.3 != art) {
            f.tell(&me.id, "kdeconnect.mpris.request", json!({ "player": player, "albumArtUrl": art }));
        }
        let secs = |k: &str| p.number(k).filter(|v| *v > 0.0).unwrap_or(0.0) / 1000.0;
        let t = Track {
            app: app.clone(),
            title: title.into(),
            artist: p.text("artist").into(),
            cover,
            playing: p.yes("isPlaying"),
            position: secs("pos"),
            duration: secs("length"),
            at: Instant::now(),
            can_next: p.yes("canGoNext"),
            can_prev: p.yes("canGoPrevious"),
            can_seek: p.yes("canSeek"),
            sources: 1,
        };
        f.tracks.push((me.id.clone(), player.clone(), t, art));
        self.st.names.entry(app).or_insert(player);
        self.tune();
    }
    /// What is pressed here is meant for the player on the phone. `false`: it is not from an Android phone.
    pub fn play_far(&mut self, c: &media::Cmd) -> bool {
        let Some(t) = self.st.track.as_ref().filter(|t| t.app.starts_with(APP)) else { return false };
        let f = &self.st.friends;
        let Some((id, player, ..)) = f.tracks.iter().find(|x| x.2.app == t.app) else { return true };
        let body = match c {
            media::Cmd::Toggle => json!({ "player": player, "action": "PlayPause" }),
            media::Cmd::Next => json!({ "player": player, "action": "Next" }),
            media::Cmd::Prev => json!({ "player": player, "action": "Previous" }),
            media::Cmd::Seek(s) => json!({ "player": player, "SetPosition": (s * 1000.0) as i64 }),
            _ => return true,
        };
        f.tell(id, "kdeconnect.mpris.request", body);
        true
    }
    /// The phone asks what plays here, or wants something else to play.
    fn friend_plays(&mut self, p: &Packet) {
        let c = match p.text("action") {
            "PlayPause" => Some(media::Cmd::Toggle),
            "Play" if self.st.track.as_ref().is_some_and(|t| !t.playing) => Some(media::Cmd::Toggle),
            "Pause" | "Stop" if self.st.track.as_ref().is_some_and(|t| t.playing) => Some(media::Cmd::Toggle),
            "Next" => Some(media::Cmd::Next),
            "Previous" => Some(media::Cmd::Prev),
            _ => p.number("SetPosition").map(|ms| media::Cmd::Seek((ms / 1000.0).max(0.0))),
        };
        match c {
            Some(c) if !self.st.on_phone() => _ = self.to.media.send(c),
            Some(_) => {}
            None => {
                if let Some(v) = p.number("setVolume").filter(|v| (0.0..=100.0).contains(v)) {
                    let _ = self.to.audio.send(os::audio::Cmd::Volume(v as f32 / 100.0));
                }
                self.st.friends.sent.clear();
                self.friends_song();
            }
        }
    }
    /// Tell the phones what plays here, if that is something else than before.
    pub fn friends_song(&mut self) {
        const PLAYER: &str = rancor_core::APP;
        let f = &self.st.friends;
        let to: Vec<&str> = f.ready(&self.st.cfg.link).filter(|x| x.music && !x.kind.computer()).map(|x| x.id.as_str()).collect();
        if to.is_empty() {
            return;
        }
        let t = self.st.track.as_ref().filter(|_| !self.st.on_phone());
        let now = t.map_or(String::new(), |t| format!("{}\n{}\n{}\n{}", t.title, t.artist, t.playing, (t.position - if t.playing { t.at.elapsed().as_secs_f64() } else { 0.0 }).round()));
        if now == f.sent && !f.sent.is_empty() {
            return;
        }
        let list = json!({ "playerList": if t.is_some() { vec![PLAYER] } else { vec![] }, "supportAlbumArtPayload": false });
        let body = t.map(|t| {
            json!({ "player": PLAYER, "title": t.title, "artist": t.artist, "album": "", "isPlaying": t.playing, "pos": (t.now() * 1000.0) as i64, "length": (t.duration * 1000.0) as i64,
                "canPause": true, "canPlay": true, "canGoNext": t.can_next, "canGoPrevious": t.can_prev, "canSeek": t.can_seek, "volume": (self.st.sound.volume * 100.0) as i64 })
        });
        for id in to {
            f.tell(id, "kdeconnect.mpris", list.clone());
            if let Some(b) = &body {
                f.tell(id, "kdeconnect.mpris", b.clone());
            }
        }
        self.st.friends.sent = now;
    }
    /// How full the battery of this computer is.
    pub fn friends_battery(&self) {
        if let Some(b) = &self.st.battery {
            for f in self.st.friends.ready(&self.st.cfg.link) {
                self.st.friends.tell(&f.id, "kdeconnect.battery", json!({ "currentCharge": b.percent, "isCharging": b.plugged, "thresholdEvent": (b.percent <= 15 && !b.plugged) as u8 }));
            }
        }
    }
    /// Something was copied here.
    pub fn friends_clip(&mut self) {
        if !self.st.friends.on() || !self.st.cfg.link.friends.iter().any(|f| f.clipboard) {
            return;
        }
        // Passwords from programs that say so are left out here already.
        let Some(Clip::Text(t)) = clipboard::read(self.link_host()) else { return };
        let f = &mut self.st.friends;
        if t.len() > TEXT || t == f.told.0 || t.trim().is_empty() {
            return;
        }
        f.told = (t.clone(), util::now_ms());
        for x in f.ready(&self.st.cfg.link).filter(|x| x.clipboard) {
            f.tell(&x.id, "kdeconnect.clipboard", json!({ "content": t }));
        }
    }

    /// Files for one of them; folders with everything in them.
    pub fn friend_files(&mut self, id: &str, files: Vec<String>) {
        let v = all_of(files);
        if !v.is_empty() {
            self.st.friends.say(Cmd::Send(id.into(), v));
        }
    }
    fn friend_text(&mut self, id: &str, t: String) {
        let url = t.trim();
        let body = if url.starts_with("https://") && !url.contains(char::is_whitespace) { json!({ "url": url }) } else { json!({ "text": t }) };
        self.st.friends.tell(id, "kdeconnect.share.request", body);
        let name = self.friend_named(id);
        self.flash(Flash::Copied(tr("Sent to {}").replace("{}", &name)), 2200);
    }
    /// Nobody looks at the page for it any more.
    pub fn stop_meeting_friends(&mut self) {
        let f = &mut self.st.friends;
        if std::mem::take(&mut f.meeting) {
            (f.shown, f.asked, f.near) = (None, None, vec![]);
            f.say(Cmd::Meet(false));
        }
    }
    pub fn friend_act(&mut self, a: Fr) {
        let f = &mut self.st.friends;
        match a {
            Fr::Meet(true) => {
                (f.meeting, f.over) = (true, None);
                f.say(Cmd::Meet(true));
            }
            Fr::Meet(false) => self.stop_meeting_friends(),
            Fr::Ask(id) => {
                f.over = None;
                f.asked = Some(id.clone());
                f.say(Cmd::Pair(id));
            }
            Fr::Same(yes) => {
                if let Some(s) = f.shown.take() {
                    f.asked = None;
                    f.say(Cmd::Answer(s.id, yes));
                }
            }
            Fr::Files(id) => {
                let link = self.link.clone();
                util::thread("files", move || {
                    let v = crate::pick::files();
                    if !v.is_empty() {
                        link.send(Msg::FriendFiles(id, v));
                    }
                });
            }
            Fr::Kept(id, n) => match self.st.stash.items.iter().find(|i| i.id == n).map(|i| i.kind.clone()) {
                Some(StashKind::Files(v)) => self.friend_files(&id, v),
                Some(StashKind::Image(p)) => self.friend_files(&id, vec![p]),
                Some(StashKind::Text(t) | StashKind::Code { code: t, .. }) => self.friend_text(&id, t),
                _ => {}
            },
            Fr::Clipboard(id) => match clipboard::read(self.link_host()) {
                Some(Clip::Text(t)) => self.friend_text(&id, t),
                Some(Clip::Files(v)) => self.friend_files(&id, v),
                Some(Clip::Png(b)) => {
                    let path = util::data_dir().join("phone").join(format!("{} {}.png", tr("Picture"), util::now()));
                    let _ = path.parent().map(std::fs::create_dir_all);
                    if std::fs::write(&path, b).is_ok() {
                        self.friend_files(&id, vec![path.to_string_lossy().into_owned()]);
                    }
                }
                _ => {}
            },
            Fr::Find(id) => f.tell(&id, "kdeconnect.findmyphone.request", json!({})),
            Fr::Remove(id) => {
                f.say(Cmd::Leave(id.clone()));
                self.friend_gone(&id);
                self.set(|c| c.link.friends.retain(|x| x.id != id));
            }
            Fr::Reply(n) => {
                f.answering = if f.answering == Some(n) { None } else { Some(n) };
                let on = f.answering.is_some();
                self.st.drafts.insert(Field::Answer, TextBox::default());
                self.set_field(on.then_some(Field::Answer));
                self.dirty |= topic::NOTES;
            }
            Fr::Press(n, i) => {
                if let Some((x, b)) = f.notes.get(&n).and_then(|x| Some((x, x.buttons.get(i)?))) {
                    f.tell(&x.from, "kdeconnect.notification.action", json!({ "key": x.key, "action": b }));
                }
            }
            Fr::Screen => self.phone_screen(),
            Fr::Stop => f.loads.iter().for_each(|n| f.say(Cmd::Stop(*n))),
        }
        self.dirty |= topic::VIEW;
    }
    /// The answer that was written goes to the phone.
    pub fn answer_far(&mut self, text: String) {
        let f = &mut self.st.friends;
        let Some(x) = f.answering.take().and_then(|n| f.notes.get(&n)) else { return };
        f.tell(&x.from, "kdeconnect.notification.reply", json!({ "requestReplyId": x.reply, "message": text }));
        self.set_field(None);
        self.flash(Flash::Copied(tr("Answered").into()), 1600);
        self.dirty |= topic::NOTES;
    }
    /// Dismissed here, it is gone there as well. `false`: it is not from an Android phone.
    pub fn friend_put_away(&mut self, n: u32) -> bool {
        let f = &mut self.st.friends;
        let Some(x) = f.notes.remove(&n) else { return n & HIGH == HIGH };
        if f.answering == Some(n) {
            f.answering = None;
        }
        f.tell(&x.from, "kdeconnect.notification.request", json!({ "cancel": x.key }));
        true
    }
    /// Its screen in a window: a program of its own does that, if it is here.
    fn phone_screen(&mut self) {
        let link = self.link.clone();
        self.close(false);
        util::thread("screen", move || {
            let there =
                std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("scrcpy.exe")).find(|f| f.is_absolute() && f.is_file())).map(|f| f.to_string_lossy().into_owned());
            link.send(Msg::FriendScreen(there));
        });
    }
    pub fn friend_screen(&mut self, there: Option<String>) {
        match there {
            Some(p) if self.run.hands_off => self.say("scrcpy", &p),
            Some(p) => {
                use std::os::windows::process::CommandExt;
                // Without the black window it brings along.
                let ok = std::process::Command::new(p).arg("--window-title=Android").creation_flags(0x0800_0000).spawn().is_ok();
                if !ok {
                    self.say("scrcpy", tr("It did not start"));
                }
            }
            None => {
                self.say(tr("One more program is needed"), tr("scrcpy shows the screen of an Android phone. It is free and in the App centre"));
                let at = self.keyboard();
                self.act(Act::Url("https://github.com/Genymobile/scrcpy#readme".into()), at);
            }
        }
    }
}

/// For pictures of it.
pub fn sample(st: &mut State, how: &str) {
    st.cfg.link.on = true;
    let who = |id: char, name: &str, kind| Who { id: id.to_string().repeat(32), name: name.into(), kind, port: PORT, version: VERSION, takes: vec![] };
    let (phone, pc) = (who('a', "Pixel 9", Kind::Phone), who('b', "Studio", Kind::Desktop));
    let f = &mut st.friends;
    match how {
        "add" => {
            f.meeting = true;
            f.near = vec![phone, pc];
        }
        "code" => {
            f.meeting = true;
            f.shown = Some(Shown { id: pc.id.clone(), name: pc.name.clone(), code: "7F3A91C4".into(), ask: true });
            f.near = vec![pc];
        }
        _ => {
            st.cfg.link.friends = [&phone, &pc].map(|w| Friend { reach: w.kind.computer(), side: Side::Right, ..Friend::new(w, String::new(), String::new()) }).to_vec();
            f.battery.insert(phone.id.clone(), (76, false));
            f.here.insert(phone.id.clone(), phone.clone());
            f.here.insert(pc.id.clone(), pc);
            f.notes.insert(HIGH | 1, Far { from: phone.id, key: "x".into(), reply: "r".into(), buttons: vec![tr("Mark as read").into()] });
        }
    }
}
/// A notification from an Android phone, for pictures.
pub fn sample_note(now: i64) -> Note {
    Note {
        id: HIGH | 1,
        app: "Signal".into(),
        aumid: format!("{APP}Signal"),
        title: "Mia Hansen".into(),
        body: "Are we still on for tonight? I can bring the projector.".into(),
        at: now - 120,
        face: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_go_with_what_is_in_them() {
        let d = std::env::temp_dir().join(format!("rancor-friends-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a").join("b")).unwrap();
        for n in ["one.txt", "a/two.txt", "a/b/three.txt"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        let all = all_of(vec![d.to_string_lossy().into_owned(), "C:\\no such thing".into()]);
        assert_eq!(all.len(), 3);
        std::fs::remove_dir_all(&d).unwrap();
        assert_ne!(picture_file("Signal"), picture_file("..\\Signal"));
    }
}

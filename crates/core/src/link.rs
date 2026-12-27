//! How this computer talks to another one, or to an Android phone, in the net at home: the open way KDE Connect does it,
//! in its eighth version. Here are the lines that are sent, what has to happen before two know each other, and the pointer
//! that goes from one screen to the next. Sending them is not done here.
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const VERSION: i64 = 8;
/// Where they look for each other, and the first and the last place to talk at.
pub const PORT: u16 = 1716;
pub const LAST: u16 = 1764;
/// Files come through one of these.
pub const FILES: std::ops::RangeInclusive<u16> = 1739..=1764;
/// The longest line, from those we do not know yet and from those we do.
pub const SHORT: usize = 8 << 10;
pub const LONG: usize = 4 << 20;
/// Two clocks may be this far apart, in seconds.
const APART: i64 = 1800;
/// Somebody has this long to say yes, in seconds.
pub const PATIENCE: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Packet {
    pub kind: String,
    pub body: Value,
    /// Something larger comes with it: how much (nothing: until it ends), and where to get it.
    pub load: Option<(Option<u64>, u16)>,
}
impl Packet {
    pub fn new(kind: &str, body: Value) -> Packet {
        Packet { kind: kind.into(), body, load: None }
    }
    pub fn line(&self, now_ms: i64) -> Vec<u8> {
        let mut m = json!({ "id": now_ms, "type": self.kind, "body": self.body });
        if let Some((size, port)) = self.load {
            m["payloadSize"] = json!(size.map_or(-1, |s| s as i64));
            m["payloadTransferInfo"] = json!({ "port": port });
        }
        let mut b = m.to_string().into_bytes();
        b.push(b'\n');
        b
    }
    pub fn read(line: &[u8]) -> Option<Packet> {
        let v: Value = serde_json::from_slice(line).ok()?;
        let kind = v["type"].as_str()?.to_string();
        let body = v.get("body").filter(|b| b.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new()));
        let port = v["payloadTransferInfo"]["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p >= 1024);
        let load = port.map(|p| (v["payloadSize"].as_u64(), p));
        Some(Packet { kind, body, load })
    }
    pub fn text(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }
    /// Some send numbers as words.
    pub fn number(&self, name: &str) -> Option<f64> {
        let v = &self.body[name];
        v.as_f64().or_else(|| v.as_str()?.parse().ok())
    }
    pub fn yes(&self, name: &str) -> bool {
        self.body[name].as_bool().unwrap_or(false)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Phone,
    Tablet,
    Laptop,
    Desktop,
    Tv,
}
impl Kind {
    pub fn name(self) -> &'static str {
        ["phone", "tablet", "laptop", "desktop", "tv"][self as usize]
    }
    pub fn of(s: &str) -> Kind {
        [Kind::Phone, Kind::Tablet, Kind::Laptop, Kind::Desktop, Kind::Tv].into_iter().find(|k| k.name() == s).unwrap_or(Kind::Desktop)
    }
    pub fn computer(self) -> bool {
        matches!(self, Kind::Laptop | Kind::Desktop)
    }
}
/// What somebody says about themselves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Who {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub port: u16,
    pub version: i64,
    /// What it can be sent.
    pub takes: Vec<String>,
}
const IDENTITY: &str = "kdeconnect.identity";
/// Only another Rancor knows this one.
pub const REACH: &str = "rancor.reach";
/// What we understand.
const TAKES: [&str; 13] = [
    "kdeconnect.battery",
    "kdeconnect.clipboard",
    "kdeconnect.clipboard.connect",
    "kdeconnect.findmyphone.request",
    "kdeconnect.mousepad.request",
    "kdeconnect.mpris",
    "kdeconnect.mpris.request",
    "kdeconnect.notification",
    "kdeconnect.ping",
    "kdeconnect.share.request",
    "kdeconnect.share.request.update",
    "kdeconnect.telephony",
    REACH,
];
const GIVES: [&str; 14] = [
    "kdeconnect.battery",
    "kdeconnect.clipboard",
    "kdeconnect.clipboard.connect",
    "kdeconnect.findmyphone.request",
    "kdeconnect.mpris",
    "kdeconnect.mpris.request",
    "kdeconnect.notification.action",
    "kdeconnect.notification.reply",
    "kdeconnect.notification.request",
    "kdeconnect.ping",
    "kdeconnect.share.request",
    "kdeconnect.share.request.update",
    "kdeconnect.telephony.request_mute",
    REACH,
];
/// 32 to 38 letters, digits and the two lines.
pub fn is_id(s: &str) -> bool {
    (32..=38).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
/// A name that can be shown: nothing in it that turns or hides the rest of a line, and not longer than 32 letters.
pub fn plain(s: &str) -> String {
    let bad = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '"' | '\'' | ',' | ';' | ':' | '.' | '!' | '?' | '(' | ')' | '[' | ']' | '<' | '>')
    };
    s.chars().filter(|c| !bad(*c)).take(32).collect::<String>().trim().to_string()
}
impl Who {
    /// For everybody in the net to hear.
    pub fn call(&self) -> Packet {
        Packet::new(IDENTITY, json!({ "deviceId": self.id, "deviceName": self.name, "deviceType": self.kind.name(), "protocolVersion": VERSION, "tcpPort": self.port }))
    }
    /// To the one we have just reached, before anything is safe.
    pub fn knock(&self, to: &Who) -> Packet {
        Packet::new(
            IDENTITY,
            json!({ "deviceId": self.id, "deviceName": self.name, "deviceType": self.kind.name(), "protocolVersion": VERSION, "targetDeviceId": to.id, "targetProtocolVersion": to.version }),
        )
    }
    /// All of it.
    pub fn all(&self) -> Packet {
        Packet::new(
            IDENTITY,
            json!({ "deviceId": self.id, "deviceName": self.name, "deviceType": self.kind.name(), "protocolVersion": VERSION, "incomingCapabilities": TAKES, "outgoingCapabilities": GIVES }),
        )
    }
    pub fn read(p: &Packet) -> Option<Who> {
        let id = p.text("deviceId");
        if p.kind != IDENTITY || !is_id(id) {
            return None;
        }
        let takes = p.body["incomingCapabilities"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).take(200).map(String::from).collect();
        let port = p.number("tcpPort").filter(|n| (PORT as f64..=LAST as f64).contains(n)).unwrap_or(0.0) as u16;
        Some(Who { id: id.into(), name: plain(p.text("deviceName")), kind: Kind::of(p.text("deviceType")), port, version: p.number("protocolVersion").unwrap_or(0.0) as i64, takes })
    }
    /// It knocked on our door, and meant us.
    pub fn meant(p: &Packet, us: &str) -> bool {
        let (to, version) = (p.text("targetDeviceId"), p.number("targetProtocolVersion"));
        (to.is_empty() || to == us) && version.is_none_or(|v| v as i64 == VERSION)
    }
    pub fn can(&self, kind: &str) -> bool {
        self.takes.iter().any(|t| t == kind)
    }
}

/// What both sides read out to be sure that nobody sits between them: the first letters of this, hashed.
pub fn seen_by_both(a: &[u8], b: &[u8], at: i64) -> Vec<u8> {
    let (one, two) = if a < b { (b, a) } else { (a, b) };
    [one, two, at.to_string().as_bytes()].concat()
}

/// How far two have come in getting to know each other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pair {
    #[default]
    No,
    /// We asked, at this time by our clock.
    Asked(i64),
    /// They asked: the time they gave, and when that was here.
    AskedUs(i64, i64),
    Yes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Somebody over there said no.
    No,
    Late,
    /// One of the two clocks is wrong.
    Clocks,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Say(bool, Option<i64>),
    /// Show the code that belongs to this time; and whether we have to say yes.
    Show(i64, bool),
    Done,
    Over(Why),
    /// They do not want to know us any more.
    Left,
}
pub fn pair_packet(yes: bool, at: Option<i64>) -> Packet {
    let mut b = json!({ "pair": yes });
    if let Some(t) = at {
        b["timestamp"] = json!(t);
    }
    Packet::new("kdeconnect.pair", b)
}
impl Pair {
    pub fn ask(&mut self, now: i64) -> Vec<Step> {
        match self {
            Pair::No => {
                *self = Pair::Asked(now);
                vec![Step::Say(true, Some(now)), Step::Show(now, false)]
            }
            // They were quicker, and we want the same: but the code has to be seen first.
            _ => vec![],
        }
    }
    /// What somebody here said about their question.
    pub fn answer(&mut self, yes: bool) -> Vec<Step> {
        match (*self, yes) {
            (Pair::AskedUs(..), true) => {
                *self = Pair::Yes;
                vec![Step::Say(true, None), Step::Done]
            }
            (Pair::AskedUs(..) | Pair::Asked(_), false) => {
                *self = Pair::No;
                vec![Step::Say(false, None)]
            }
            _ => vec![],
        }
    }
    pub fn heard(&mut self, p: &Packet, now: i64) -> Vec<Step> {
        let at = p.number("timestamp").map(|t| t as i64);
        match (*self, p.yes("pair")) {
            (Pair::Asked(_), true) => {
                *self = Pair::Yes;
                vec![Step::Done]
            }
            (Pair::Asked(_) | Pair::AskedUs(..), false) => {
                *self = Pair::No;
                vec![Step::Over(Why::No)]
            }
            (Pair::Yes, false) => {
                *self = Pair::No;
                vec![Step::Left]
            }
            // One that has forgotten us begins again, and is a stranger like any other.
            (Pair::No | Pair::Yes, true) => {
                let Some(t) = at else { return vec![] };
                let left = *self == Pair::Yes;
                let mut v = if left { vec![Step::Left] } else { vec![] };
                if (t - now).abs() > APART {
                    *self = Pair::No;
                    v.extend([Step::Say(false, None), Step::Over(Why::Clocks)]);
                } else {
                    *self = Pair::AskedUs(t, now);
                    v.push(Step::Show(t, true));
                }
                v
            }
            _ => vec![],
        }
    }
    /// When there is something to give up on.
    pub fn until(&self) -> Option<i64> {
        match self {
            Pair::Asked(t) | Pair::AskedUs(_, t) => Some(t + PATIENCE),
            _ => None,
        }
    }
    pub fn late(&mut self, now: i64) -> Vec<Step> {
        if self.until().is_some_and(|t| now >= t) {
            *self = Pair::No;
            return vec![Step::Say(false, None), Step::Over(Why::Late)];
        }
        vec![]
    }
}

/// On which side of our screens the other computer stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    #[default]
    Right,
    Top,
    Bottom,
}
impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}
/// A screen: left, top, width, height.
pub type Screen = (i32, i32, i32, i32);
/// The parts of our edge on this side that have no screen of ours behind them: lines of one dot.
pub fn edge(all: &[Screen], side: Side) -> Vec<Screen> {
    let mut v = vec![];
    for &(x, y, w, h) in all {
        // Cut away what other screens lie behind.
        let flat = matches!(side, Side::Left | Side::Right);
        let (from, to) = if flat { (y, y + h) } else { (x, x + w) };
        let mut free = vec![(from, to)];
        for &(a, b, c, d) in all {
            let next = match side {
                Side::Left => a + c == x,
                Side::Right => a == x + w,
                Side::Top => b + d == y,
                Side::Bottom => b == y + h,
            };
            let (p, q) = if flat { (b, b + d) } else { (a, a + c) };
            if next {
                free = free.into_iter().flat_map(|(s, e)| [(s, e.min(p)), (s.max(q), e)]).filter(|(s, e)| e > s).collect();
            }
        }
        v.extend(free.into_iter().map(|(s, e)| match side {
            Side::Left => (x, s, 1, e - s),
            Side::Right => (x + w - 1, s, 1, e - s),
            Side::Top => (s, y, e - s, 1),
            Side::Bottom => (s, y + h - 1, e - s, 1),
        }));
    }
    // Only the outermost: a screen that is set back does not lead anywhere.
    let far = v.iter().map(|r| match side {
        Side::Left => r.0,
        Side::Right => -r.0,
        Side::Top => r.1,
        Side::Bottom => -r.1,
    });
    let best = far.clone().min().unwrap_or(0);
    let keep: Vec<bool> = far.map(|f| f == best).collect();
    v.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect()
}
/// How far along that edge a dot is, 0 to 1.
pub fn along(edge: &[Screen], side: Side, (x, y): (i32, i32)) -> f64 {
    let flat = matches!(side, Side::Left | Side::Right);
    let part = |r: &Screen| if flat { (r.1, r.3) } else { (r.0, r.2) };
    let at = if flat { y } else { x };
    let (from, to) = (edge.iter().map(|r| part(r).0).min().unwrap_or(0), edge.iter().map(|r| part(r).0 + part(r).1).max().unwrap_or(1));
    ((at - from) as f64 / (to - from).max(1) as f64).clamp(0.0, 1.0)
}
/// The dot where a pointer comes in that was that far along; a little away from the edge, so that it does not go back at once.
pub fn enter(edge: &[Screen], side: Side, at: f64) -> Option<(i32, i32)> {
    let flat = matches!(side, Side::Left | Side::Right);
    let part = |r: &Screen| if flat { (r.1, r.3) } else { (r.0, r.2) };
    let (from, to) = (edge.iter().map(|r| part(r).0).min()?, edge.iter().map(|r| part(r).0 + part(r).1).max()?);
    let p = from + (at.clamp(0.0, 1.0) * (to - from - 1) as f64) as i32;
    // In a gap between two screens it goes to the nearer one.
    let r = edge.iter().min_by_key(|r| (part(r).0 - p).max(p - part(r).0 - part(r).1 + 1).max(0))?;
    let p = p.clamp(part(r).0, part(r).0 + part(r).1 - 1);
    const IN: i32 = 3;
    Some(match side {
        Side::Left => (r.0 + IN, p),
        Side::Right => (r.0 - IN, p),
        Side::Top => (p, r.1 + IN),
        Side::Bottom => (p, r.1 - IN),
    })
}
/// Does a pointer at this dot, pushed by so much, leave over this edge?
pub fn leaves(edge: &[Screen], side: Side, (x, y): (i32, i32), (dx, dy): (f64, f64)) -> bool {
    edge.iter().any(|r| {
        let (h, v) = (y >= r.1 && y < r.1 + r.3, x >= r.0 && x < r.0 + r.2);
        match side {
            Side::Left => h && x <= r.0 && dx < 0.0,
            Side::Right => h && x >= r.0 && dx > 0.0,
            Side::Top => v && y <= r.1 && dy < 0.0,
            Side::Bottom => v && y >= r.1 && dy > 0.0,
        }
    })
}

/// What one computer tells the other about the pointer and the keys.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// The other one stands on this side, seen from here.
    Stands(Side),
    /// The pointer comes, that far along the edge.
    Comes(f64),
    /// It goes back, that far along.
    Back(f64),
    /// It is over, wherever the pointer is.
    Over,
    /// By so much, in dots of a plain screen.
    Move(f64, f64),
    /// 0 left, 1 right, 2 middle, 3 and 4 at the side.
    Button(u8, bool),
    /// The wheel; and the one that goes sideways.
    Wheel(i32, bool),
    /// Which key as Windows calls it, its place on the keyboard, whether it is one of the added ones, and down or up.
    Key(u16, u16, bool, bool),
}
impl Reach {
    pub fn packet(self) -> Packet {
        Packet::new(REACH, serde_json::to_value([self]).map(|v| json!({ "all": v })).unwrap_or_default())
    }
    /// Several at once, moves joined.
    pub fn pack(all: &[Reach]) -> Packet {
        Packet::new(REACH, json!({ "all": Reach::join(all) }))
    }
    pub fn join(all: &[Reach]) -> Vec<Reach> {
        let mut v: Vec<Reach> = vec![];
        for r in all {
            match (v.last_mut(), r) {
                (Some(Reach::Move(a, b)), Reach::Move(x, y)) => (*a, *b) = (*a + x, *b + y),
                _ => v.push(*r),
            }
        }
        v
    }
    pub fn read(p: &Packet) -> Vec<Reach> {
        const FAR: f64 = 20_000.0;
        let fine = |r: &Reach| match r {
            Reach::Comes(a) | Reach::Back(a) => (0.0..=1.0).contains(a),
            Reach::Move(x, y) => x.abs() < FAR && y.abs() < FAR,
            Reach::Button(b, _) => *b < 5,
            Reach::Wheel(n, _) => n.abs() < 12_000,
            Reach::Key(v, ..) => (1..255).contains(v),
            _ => true,
        };
        let all = p.body["all"].as_array().into_iter().flatten().take(512);
        all.filter_map(|v| serde_json::from_value(v.clone()).ok()).filter(fine).collect()
    }
}
/// What the touchpad on a phone wants.
#[derive(Clone, Debug, PartialEq)]
pub enum Pad {
    Move(f64, f64),
    Wheel(f64, f64),
    /// Which button, and how often; pressed until it is let go if that is nothing.
    Click(u8, u8),
    Down,
    Up,
    /// Letters, or a key by its number, with Ctrl, Alt, Shift and Windows held.
    Write(String, [bool; 4]),
    Key(u16, [bool; 4]),
}
impl Pad {
    pub fn read(p: &Packet) -> Option<Pad> {
        let with = [p.yes("ctrl"), p.yes("alt"), p.yes("shift"), p.yes("super")];
        let (x, y) = (p.number("dx").unwrap_or(0.0).clamp(-3000.0, 3000.0), p.number("dy").unwrap_or(0.0).clamp(-3000.0, 3000.0));
        let clicks = [("singleclick", 0, 1), ("doubleclick", 0, 2), ("middleclick", 2, 1), ("rightclick", 1, 1)];
        if let Some(c) = clicks.iter().find(|c| p.yes(c.0)) {
            return Some(Pad::Click(c.1, c.2));
        }
        if p.yes("singlehold") {
            return Some(Pad::Down);
        }
        if p.yes("singlerelease") {
            return Some(Pad::Up);
        }
        if p.yes("scroll") {
            return Some(Pad::Wheel(x, y));
        }
        // Backspace, Tab, line, arrows, page up and down, home, end, Enter, Delete, Escape, …, F1 to F12.
        const KEYS: [u16; 33] =
            [0, 8, 9, 13, 0x25, 0x26, 0x27, 0x28, 0x21, 0x22, 0x24, 0x23, 13, 0x2e, 0x1b, 0x2c, 0x91, 0, 0, 0, 0, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x7b];
        if let Some(k) = p.number("specialKey").and_then(|n| KEYS.get(n as usize)).filter(|k| **k != 0) {
            return Some(Pad::Key(*k, with));
        }
        let t: String = p.text("key").chars().filter(|c| !c.is_control()).take(2000).collect();
        if !t.is_empty() {
            return Some(Pad::Write(t, with));
        }
        (x != 0.0 || y != 0.0).then_some(Pad::Move(x, y))
    }
}

/// A computer or a phone that belongs to us.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Friend {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Its certificate, hashed. Whoever comes with another one is somebody else.
    pub print: String,
    /// Where it was last.
    pub at: String,
    pub clipboard: bool,
    pub notes: bool,
    pub music: bool,
    pub calls: bool,
    /// It may move the pointer and press keys here, and the other way round.
    pub reach: bool,
    pub side: Side,
}
impl Friend {
    pub fn new(w: &Who, print: String, at: String) -> Friend {
        Friend { id: w.id.clone(), name: w.name.clone(), kind: w.kind, print, at, clipboard: true, notes: true, music: true, calls: true, reach: false, side: Side::Right }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn who(id: char) -> Who {
        Who { id: id.to_string().repeat(32), name: "Desk".into(), kind: Kind::Desktop, port: 1716, version: VERSION, takes: vec![] }
    }
    #[test]
    fn lines_go_there_and_back() {
        let mut p = Packet::new("kdeconnect.share.request", json!({ "filename": "a b.txt" }));
        p.load = Some((Some(882), 1739));
        let l = p.line(5);
        assert_eq!((l.last(), l.iter().filter(|b| **b == b'\n').count()), (Some(&b'\n'), 1));
        assert_eq!(Packet::read(&l), Some(p.clone()));
        p.load = Some((None, 1740));
        assert_eq!(Packet::read(&p.line(5)), Some(p));
        assert_eq!(Packet::read(b"{\"type\":\"x\",\"body\":7,\"payloadTransferInfo\":{\"port\":80}}"), Some(Packet::new("x", json!({}))));
        assert_eq!(Packet::read(b"nonsense"), None);
    }
    #[test]
    fn only_a_proper_one_is_let_in() {
        let w = who('a');
        let r = Who::read(&w.call()).unwrap();
        assert_eq!((r.id.as_str(), r.port, r.kind, r.can(REACH)), (w.id.as_str(), 1716, Kind::Desktop, false));
        assert!(Who::read(&w.all()).unwrap().can(REACH));
        assert!(Who::meant(&w.knock(&who('b')), &who('b').id));
        assert!(!Who::meant(&w.knock(&who('b')), &who('c').id));
        for bad in ["short", "..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\x", &"a".repeat(39)] {
            assert!(Who::read(&Who { id: bad.into(), ..who('a') }.call()).is_none(), "{bad}");
        }
        let mut p = w.call();
        p.body["tcpPort"] = json!(22);
        assert_eq!(Who::read(&p).unwrap().port, 0);
        assert_eq!(plain("My\u{202e} \"Phone\"\n with a very long name that never ends at all"), "My Phone with a very long name t");
    }
    #[test]
    fn both_have_to_say_yes() {
        let (mut a, mut b) = (Pair::No, Pair::No);
        assert_eq!(a.ask(100), [Step::Say(true, Some(100)), Step::Show(100, false)]);
        assert_eq!(b.heard(&pair_packet(true, Some(100)), 103), [Step::Show(100, true)]);
        // Asked twice is not an answer.
        assert!(b.heard(&pair_packet(true, Some(101)), 104).is_empty());
        assert!(b.ask(105).is_empty());
        assert_eq!(b.answer(true), [Step::Say(true, None), Step::Done]);
        assert_eq!(a.heard(&pair_packet(true, None), 110), [Step::Done]);
        assert_eq!((a, b), (Pair::Yes, Pair::Yes));
        // Gone there, gone here.
        assert_eq!(a.heard(&pair_packet(false, None), 200), [Step::Left]);
        // Whoever has forgotten us does not stay a friend while asking again.
        assert_eq!(b.heard(&pair_packet(true, Some(200)), 200), [Step::Left, Step::Show(200, true)]);
        assert_eq!(b.late(229), []);
        assert_eq!(b.late(230), [Step::Say(false, None), Step::Over(Why::Late)]);
        assert_eq!(b.heard(&pair_packet(true, Some(9000)), 300), [Step::Say(false, None), Step::Over(Why::Clocks)]);
        // A yes that nobody asked for.
        assert!(b.heard(&pair_packet(true, None), 300).is_empty());
        assert_eq!((b, b.answer(true)), (Pair::No, vec![]));
        assert_eq!(seen_by_both(b"a", b"b", 7), seen_by_both(b"b", b"a", 7));
        assert_eq!(seen_by_both(b"a", b"b", 7), b"ba7");
    }
    #[test]
    fn a_pointer_crosses_where_there_is_no_screen_of_ours() {
        let two = [(0, 0, 1920, 1080), (1920, 200, 1280, 720)];
        assert_eq!(edge(&two, Side::Right), [(3199, 200, 1, 720)]);
        assert_eq!(edge(&two, Side::Left), [(0, 0, 1, 1080)]);
        assert_eq!(edge(&two, Side::Top), [(0, 0, 1920, 1)]);
        let e = edge(&two[..1], Side::Right);
        assert_eq!(along(&e, Side::Right, (1919, 540)), 0.5);
        let l = edge(&two, Side::Left);
        assert_eq!(enter(&l, Side::Left, 0.5), Some((3, 539)));
        assert!(leaves(&l, Side::Left, (0, 500), (-1.0, 4.0)) && !leaves(&l, Side::Left, (0, 500), (1.0, 0.0)) && !leaves(&l, Side::Left, (4, 500), (-1.0, 0.0)));
        // Two below each other, with a gap.
        let gap = [(0, 0, 100, 100), (0, 200, 100, 100)];
        assert_eq!(enter(&edge(&gap, Side::Right), Side::Right, 0.4), Some((96, 99)));
        assert_eq!(enter(&[], Side::Right, 0.4), None);
    }
    #[test]
    fn moves_are_joined_and_nonsense_left_out() {
        let all = [Reach::Move(1.0, 2.0), Reach::Move(3.0, 4.0), Reach::Button(0, true), Reach::Move(1.0, 1.0)];
        assert_eq!(Reach::read(&Reach::pack(&all)), [Reach::Move(4.0, 6.0), Reach::Button(0, true), Reach::Move(1.0, 1.0)]);
        assert_eq!(Reach::read(&Reach::pack(&[Reach::Button(9, true), Reach::Key(0, 0, false, true), Reach::Comes(7.0), Reach::Key(65, 30, false, true)])), [Reach::Key(65, 30, false, true)]);
        let pad = |b: Value| Pad::read(&Packet::new("kdeconnect.mousepad.request", b));
        assert_eq!(pad(json!({ "dx": 3.5, "dy": -1 })), Some(Pad::Move(3.5, -1.0)));
        assert_eq!(pad(json!({ "key": "a", "ctrl": true })), Some(Pad::Write("a".into(), [true, false, false, false])));
        assert_eq!(pad(json!({ "specialKey": 12 })), Some(Pad::Key(13, [false; 4])));
        assert_eq!(pad(json!({ "specialKey": 900 })), None);
    }
}

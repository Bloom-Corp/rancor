//! The calendar: a day, a week, a month or a year, own events and those of accounts and links. Events are pulled
//! with the mouse to where they belong; what is changed goes to the server at once.
use super::kit::{entry, style, sub, tick, Entry};
use super::room::{nothing, tell, Body, Face, TOP};
use super::sheet::{Look, Row, Sheet};
use super::win::{self, Button, Cursor, Ev};
use super::{Env, Which};
use crate::ui::g;
use crate::win::capture;
use rancor_compose::Align;
use rancor_core::cal::{self, Account, Book, Plan, Thing};
use rancor_core::clock::time;
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::config::Config;
use rancor_core::date::{self, Date, DAY};
use rancor_core::grid::{self, Often, Rule};
use rancor_core::i18n::{capital, long_date, month, month_short, tr, weekday, weekday_short};
use rancor_core::ics::Event;
use rancor_core::order::Order as _;
use rancor_core::store::OwnEvent;
use rancor_core::{quickadd, rect, store, Rect};
use rancor_platform::agenda::{self, Why};
use rancor_platform::util;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Day,
    Week,
    Month,
    Year,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    From,
    To,
    Until,
}
/// Which of a series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    One,
    Later,
    All,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    View(View),
    Go(i32),
    Today,
    Find,
    New,
    Open(usize),
    OnDay(Date),
    OnMonth(Date),
    Show(usize),
    Only(usize),
    Color(usize, u32),
    Rename(usize),
    Remove(usize),
    SignOut(String),
    Sync,
    Undo,
    AllDay,
    Pick(Pick),
    Day(Date),
    Flip(i32),
    Often,
    SetOften(Option<(Often, u32)>),
    Endless,
    Remind,
    SetRemind(Option<i64>),
    Book,
    SetBook(usize),
    Delete,
    DeleteThis(usize),
    Double(usize),
    Save,
    Shut,
    Scope(Scope),
    Go2(String),
    Account(Option<String>),
    Service(usize),
    SignIn,
    Link,
    AddLink,
    Name,
}
use Act::*;

const FIND: u16 = 1;
const TITLE: u16 = 2;
const PLACE: u16 = 3;
const NOTE: u16 = 4;
const FROM: u16 = 5;
const TO: u16 = 6;
const SERVER: u16 = 7;
const USER: u16 = 8;
const PASS: u16 = 9;
const URL: u16 = 10;
const NAME: u16 = 11;

const MINUTE: usize = 1;
const COLORS: [(u32, &str); 8] =
    [(0x0a84ff, "Blue"), (0xff453a, "Red"), (0x30d158, "Green"), (0xff9f0a, "Orange"), (0xbf5af2, "Violet"), (0x40c8e0, "Turquoise"), (0xff375f, "Pink"), (0xac8e68, "Brown")];
/// Services with an address of their own, where a password for an app is made, and where the calendars are.
const SERVICES: [(&str, &str, &str); 4] =
    [("iCloud", "icloud.com", "https://account.apple.com"), ("Fastmail", "fastmail.com", "https://app.fastmail.com/settings/security/apps"), ("Nextcloud", "", ""), ("Other", "", "")];
/// How high an hour is, the room for the times at the left, and the line where the day begins.
const HOUR: f32 = 52.0;
const GUTTER: f32 = 58.0;
const DAWN: f32 = 10.0;
const LANE: f32 = 21.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Own(usize),
    Thing(usize),
}
#[derive(Clone, Debug)]
struct Seen {
    book: usize,
    key: Key,
    ev: Event,
}
impl Seen {
    /// It stands above the hours.
    fn bar(&self) -> bool {
        self.ev.all_day || self.ev.end - self.ev.start >= DAY
    }
    fn series(&self) -> bool {
        !self.ev.rule.is_empty() && self.ev.instead.is_none()
    }
}
/// Something that was changed, and how it is taken back.
#[allow(clippy::large_enum_variant)]
enum Step {
    Own(Option<OwnEvent>, Option<OwnEvent>),
    Thing(String, String, Option<String>),
}
#[derive(Clone)]
struct Draft {
    src: Option<Seen>,
    book: usize,
    start: i64,
    end: i64,
    all_day: bool,
    rule: String,
    remind: Option<i64>,
    pick: Option<Pick>,
    shown: Date,
    /// Day and time are still taken from what is typed as the title.
    auto: bool,
    title: String,
    place: String,
    note: String,
    wrong: bool,
}
enum Open {
    Edit(Draft),
    /// Only to be looked at.
    Look(Seen),
    /// Which of the series: to be kept as it is now, or to go.
    Ask(Draft, bool),
    Account {
        service: usize,
        busy: bool,
        why: Option<Why>,
    },
    Link(bool),
    Name(usize),
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Event(usize, bool),
    Time(i64),
    Day(Date),
}
struct Down {
    at: (f32, f32),
    hit: Hit,
    /// Where it would go now.
    to: Option<(i64, i64)>,
}

pub struct Calendar {
    view: View,
    day: Date,
    monday: bool,
    /// The first is the one that is only on this computer.
    books: Vec<Book>,
    accounts: Vec<Account>,
    things: Vec<Vec<Thing>>,
    own: Vec<OwnEvent>,
    stamps: (Option<SystemTime>, Option<SystemTime>),
    seen: Vec<Seen>,
    span: (Date, Date),
    open: Option<Open>,
    down: Option<Down>,
    undo: Vec<Vec<Step>>,
    finding: bool,
    hits: Vec<usize>,
    /// Scroll to the hours that matter as soon as the page is there.
    dawn: bool,
    wheel: i32,
    syncing: bool,
    again: bool,
    synced: Option<Instant>,
}

fn events_file() -> PathBuf {
    util::data_dir().join("events.json")
}
fn modified(p: &std::path::Path) -> Option<SystemTime> {
    p.metadata().ok()?.modified().ok()
}
fn uid() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    util::sha256(format!("{t} {} {}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)).as_bytes())[..32].to_uppercase()
}
fn y_of(minutes: f32) -> f32 {
    DAWN + minutes / 60.0 * HOUR
}
fn short_date(d: Date) -> String {
    format!("{} {} {} {}", weekday_short(d.weekday()), d.d, month_short(d.m), d.y)
}
fn often_name(r: Option<Rule>, rule: &str) -> String {
    match r {
        _ if rule.is_empty() => tr("Never").into(),
        Some(Rule { often: Often::Day, every: 1, .. }) => tr("Every day").into(),
        Some(Rule { often: Often::Weekday, .. }) => tr("Weekdays").into(),
        Some(Rule { often: Often::Week, every: 1, .. }) => tr("Every week").into(),
        Some(Rule { often: Often::Week, every: 2, .. }) => tr("Every two weeks").into(),
        Some(Rule { often: Often::Month, every: 1, .. }) => tr("Every month").into(),
        Some(Rule { often: Often::Year, every: 1, .. }) => tr("Every year").into(),
        _ => tr("In its own way").into(),
    }
}
const BELLS: [Option<i64>; 9] = [None, Some(0), Some(5), Some(10), Some(15), Some(30), Some(60), Some(1440), Some(2880)];
fn bell_name(m: Option<i64>) -> String {
    match m {
        None => tr("None").into(),
        Some(0) => tr("When it begins").into(),
        Some(m) => tr("{} before").replace("{}", &date::exact(m * 60)),
    }
}
/// How an event of a colour looks: what is behind it, and its letters.
fn tints(c: &Palette, color: u32, past: bool) -> (Color, Color) {
    let k = rgb(color);
    if c.stark {
        return (c.solid.mix(k, 0.2), c.text);
    }
    let ink = if c.dark { k.mix(Color::WHITE, 0.62) } else { k.mix(Color::BLACK, 0.52) };
    let bg = if c.dark { rgb(0x202024).mix(k, 0.30) } else { Color::WHITE.mix(k, 0.17) };
    if past {
        (bg.alpha(0.55), ink.alpha(0.62))
    } else {
        (bg, ink)
    }
}

impl Calendar {
    fn load(&mut self) {
        self.books = agenda::books();
        let own = match self.books.iter().position(|b| b.id == "own") {
            Some(i) => self.books.remove(i),
            None => Book { id: "own".into(), name: tr("On this computer").into(), color: COLORS[0].0, ..Default::default() },
        };
        self.books.insert(0, own);
        self.accounts = agenda::accounts();
        self.things = self.books.iter().map(|b| if b.id == "own" { vec![] } else { agenda::things(&b.id) }).collect();
        self.own = store::load(&events_file());
        self.stamps = (modified(&events_file()), agenda::stamp());
        self.gather();
    }
    /// Has somebody else written something?
    fn look_again(&mut self) -> bool {
        let new = (modified(&events_file()), agenda::stamp()) != self.stamps;
        if new {
            self.load();
        }
        new
    }
    /// Everything about a year around the day that is shown.
    fn gather(&mut self) {
        let (a, b) = (Date::new(self.day.y, 1, 1).add(-45), Date::new(self.day.y, 12, 31).add(45));
        self.span = (a, b);
        self.seen = agenda::events(&self.books, &self.things, a, b).into_iter().map(|(book, k, ev)| Seen { book, key: Key::Thing(k), ev }).collect();
        if !self.books[0].hidden {
            for (i, o) in self.own.iter().enumerate() {
                for (start, end) in o.times(a.at(0), b.at(0)) {
                    let end = if o.all_day { end.max(start + DAY) } else { end };
                    let ev = Event {
                        title: o.title.clone(),
                        place: o.place.clone(),
                        note: o.note.clone(),
                        start,
                        end,
                        all_day: o.all_day,
                        first: o.start,
                        rule: o.rule.clone(),
                        remind: o.remind,
                        ..Default::default()
                    };
                    self.seen.push(Seen { book: 0, key: Key::Own(i), ev });
                }
            }
        }
        // Long ones first, so that they lie on top of each other.
        self.seen.order_by(|a, b| (a.ev.start, !a.bar(), a.ev.start - a.ev.end, &a.ev.title).cmp(&(b.ev.start, !b.bar(), b.ev.start - b.ev.end, &b.ev.title)));
        self.search_again();
    }
    fn go(&mut self, f: &mut Face, d: Date) {
        if self.finding {
            self.finding = false;
            f.no_focus();
        }
        self.day = d;
        if d.add(-40) < self.span.0 || d.add(45) > self.span.1 {
            self.gather();
        }
        f.fresh = true;
    }
    fn look(&mut self, f: &mut Face, v: View) {
        self.dawn = matches!(v, View::Day | View::Week) && !matches!(self.view, View::Day | View::Week);
        if !matches!(v, View::Day | View::Week) {
            f.rewind();
        }
        self.view = v;
        let d = self.day;
        self.go(f, d);
    }
    fn search_again(&mut self) {
        self.hits.clear();
    }
    fn search(&mut self, s: &str) {
        let s = s.trim().to_lowercase();
        let has = |t: &str| t.to_lowercase().contains(&s);
        self.hits = if s.is_empty() { vec![] } else { (0..self.seen.len()).filter(|&i| has(&self.seen[i].ev.title) || has(&self.seen[i].ev.place) || has(&self.seen[i].ev.note)).collect() };
        // Of a series only the next one is worth a line.
        let now = util::local_now();
        let mut shown: Vec<(usize, Key)> = vec![];
        let (seen, hits) = (&self.seen, std::mem::take(&mut self.hits));
        let (later, sooner): (Vec<usize>, Vec<usize>) = hits.into_iter().partition(|&i| seen[i].ev.end >= now);
        let mut one = |i: &usize| {
            let id = (seen[*i].book, seen[*i].key);
            let new = !shown.contains(&id);
            if new && seen[*i].series() {
                shown.push(id);
            }
            new
        };
        let mut v: Vec<usize> = later.into_iter().filter(&mut one).collect();
        let mut old: Vec<usize> = sooner.into_iter().rev().filter(&mut one).collect();
        v.append(&mut old);
        v.order_key(|&i| seen[i].ev.start);
        self.hits = v;
    }
    /// The first day of what is shown, and how many.
    fn days(&self) -> (Date, usize) {
        match self.view {
            View::Day => (self.day, 1),
            View::Week => (self.day.week_start(self.monday), 7),
            _ => {
                let (d, n) = grid::month(self.day, self.monday);
                (d, n * 7)
            }
        }
    }
    fn hours(&self) -> bool {
        matches!(self.view, View::Day | View::Week) && !self.finding
    }
    fn color(&self, s: &Seen) -> u32 {
        self.books[s.book].color
    }
    /// What stands above the hours, in lanes.
    fn bars(&self) -> (Vec<usize>, Vec<grid::Bar>) {
        let (from, n) = self.days();
        let v: Vec<usize> = (0..self.seen.len()).filter(|&i| self.seen[i].bar()).filter(|&i| self.seen[i].ev.start < from.add(n as i64).at(0) && self.seen[i].ev.end > from.at(0)).collect();
        let d: Vec<_> = v.iter().map(|&i| grid::days(self.seen[i].ev.start, self.seen[i].ev.end)).collect();
        let b = grid::lanes(&d, from, n);
        (v, b)
    }
    fn lanes(&self, n: usize) -> usize {
        n.min(if self.view == View::Day { 8 } else { 4 })
    }
    /// The columns of the days, in the page.
    fn column(&self, w: f32) -> f32 {
        (w - GUTTER - 14.0) / self.days().1 as f32
    }
    /// Where the events of the hours are, in the page: which, its place, and whether it ends there.
    fn blocks(&self, w: f32) -> Vec<(usize, Rect, bool)> {
        let (from, n) = self.days();
        let col = self.column(w);
        let mut out = vec![];
        for d in 0..n {
            let (a, b) = (from.add(d as i64).at(0), from.add(d as i64 + 1).at(0));
            let v: Vec<usize> = (0..self.seen.len()).filter(|&i| !self.seen[i].bar() && self.seen[i].ev.start < b && (self.seen[i].ev.end > a || self.seen[i].ev.start >= a)).collect();
            let times: Vec<(i64, i64)> = v.iter().map(|&i| (self.seen[i].ev.start.max(a) - a, self.seen[i].ev.end.min(b) - a)).map(|(s, e)| grid::shown(s.min(DAY - grid::LEAST), e)).collect();
            for ((i, (s, e)), (c, of, wide)) in v.iter().zip(&times).zip(grid::columns(&times)) {
                let one = (col - 5.0) / of as f32;
                let r = rect(GUTTER + d as f32 * col + 1.0 + c as f32 * one, y_of(*s as f32 / 60.0), one * wide as f32 - 2.0, (*e - *s) as f32 / 3600.0 * HOUR - 1.5);
                out.push((*i, r, self.seen[*i].ev.end <= b));
            }
        }
        out
    }
    /// The month on a page of this size: what stands where, and where there is more than fits.
    #[allow(clippy::type_complexity)]
    fn month(&self, w: f32, h: f32) -> (Vec<(grid::Bar, usize, Rect)>, Vec<(Date, usize, Rect)>) {
        let (from, n) = self.days();
        let rows = n / 7;
        let (cw, rh) = (w / 7.0, h / rows as f32);
        let fit = (((rh - 32.0) / LANE).floor() as usize).max(1);
        let (mut out, mut more) = (vec![], vec![]);
        for r in 0..rows {
            let start = from.add(r as i64 * 7);
            let (a, b) = (start.at(0), start.add(7).at(0));
            let mut v: Vec<usize> = (0..self.seen.len()).filter(|&i| self.seen[i].ev.start < b && (self.seen[i].ev.end > a || self.seen[i].ev.start >= a)).collect();
            v.order_key(|&i| !self.seen[i].bar());
            let d: Vec<_> = v
                .iter()
                .map(|&i| if self.seen[i].bar() { grid::days(self.seen[i].ev.start, self.seen[i].ev.end) } else { (Date::of(self.seen[i].ev.start), Date::of(self.seen[i].ev.start).add(1)) })
                .collect();
            let bars = grid::lanes(&d, start, 7);
            let mut hidden = [0usize; 7];
            // A day with too much gives its last line to say so.
            let full: Vec<bool> = (0..7).map(|c| bars.iter().any(|b| b.lane >= fit && (b.from..b.from + b.len).contains(&c))).collect();
            for b in bars {
                let i = v[b.i];
                let cells = b.from..b.from + b.len;
                if b.lane >= fit || b.lane == fit - 1 && cells.clone().any(|c| full[c]) {
                    cells.for_each(|c| hidden[c] += 1);
                    continue;
                }
                let l = if b.before { 0.0 } else { 4.0 };
                let e = if b.after { 0.0 } else { 4.0 };
                out.push((b, i, rect(b.from as f32 * cw + l, r as f32 * rh + 28.0 + b.lane as f32 * LANE, b.len as f32 * cw - l - e, LANE - 2.0)));
            }
            for (c, n) in hidden.into_iter().enumerate().filter(|h| h.1 > 0) {
                more.push((start.add(c as i64), n, rect(c as f32 * cw + 4.0, r as f32 * rh + 28.0 + (fit - 1) as f32 * LANE, cw - 8.0, LANE - 2.0)));
            }
        }
        (out, more)
    }
    /// What is at a point of the page.
    fn under(&self, f: &Face, p: (f32, f32)) -> Option<Hit> {
        if self.finding || self.view == View::Year || f.busy() || f.scroll.on_bar(p.0, p.1) {
            return None;
        }
        let (x, y) = f.scroll.inside(p.0, p.1)?;
        let a = f.area();
        let (from, n) = self.days();
        if self.view == View::Month {
            let h = f.s.hgt - f.room().y - 16.0;
            let (v, more) = self.month(a.w, h);
            if more.iter().any(|m| m.2.contains(x, y)) {
                return None;
            }
            if let Some((_, i, _)) = v.iter().rev().find(|b| b.2.contains(x, y)) {
                return Some(Hit::Event(*i, false));
            }
            let (c, r) = ((x / a.w * 7.0) as i64, (y / h * (n / 7) as f32) as i64);
            return Some(Hit::Day(from.add(r.min(n as i64 / 7 - 1) * 7 + c.min(6))));
        }
        if let Some((i, r, ends)) = self.blocks(a.w).into_iter().rev().find(|b| b.1.contains(x, y)) {
            return Some(Hit::Event(i, ends && y > r.bottom() - 7.0 && r.h > 16.0));
        }
        (x >= GUTTER).then(|| Hit::Time(self.time_at(a.w, x, y)))
    }
    /// The moment at a point of the hours.
    fn time_at(&self, w: f32, x: f32, y: f32) -> i64 {
        let (from, n) = self.days();
        let d = (((x - GUTTER) / self.column(w)) as i64).clamp(0, n as i64 - 1);
        from.add(d).at(0) + (((y - DAWN) / HOUR * 3600.0) as i64).clamp(0, DAY)
    }
    fn dragged(&mut self, f: &mut Face, p: (f32, f32)) {
        let a = f.area();
        let Some(d) = &self.down else { return };
        if d.to.is_none() && (p.0 - d.at.0).hypot(p.1 - d.at.1) < 5.0 {
            return;
        }
        let there = |p: (f32, f32)| {
            let (x, y) = f.scroll.at(p.0, p.1);
            self.time_at(a.w, x, y)
        };
        let to = if self.view == View::Month {
            let (from, n) = self.days();
            let h = f.s.hgt - f.room().y - 16.0;
            let day = |p: (f32, f32)| {
                let (x, y) = f.scroll.at(p.0, p.1);
                from.add(((y / h * (n / 7) as f32) as i64).clamp(0, n as i64 / 7 - 1) * 7 + ((x / a.w * 7.0) as i64).clamp(0, 6))
            };
            let by = day(p).days() - day(d.at).days();
            match d.hit {
                Hit::Event(i, _) => Some((self.seen[i].ev.start + by * DAY, self.seen[i].ev.end + by * DAY)),
                Hit::Day(from) => Some((from.at(0).min(from.at(0) + by * DAY), from.at(0).max(from.at(0) + by * DAY) + DAY)),
                Hit::Time(_) => None,
            }
        } else {
            let (now, first) = (there(p), there(d.at));
            match d.hit {
                Hit::Event(i, true) => {
                    let s = self.seen[i].ev.start;
                    Some((s, grid::quarter(now).max(s + 900)))
                }
                Hit::Event(i, false) => {
                    let ev = &self.seen[i].ev;
                    // Whole days sideways, and quarters of an hour up and down.
                    let by = grid::whole_days(first, now) * DAY + grid::quarter(now.rem_euclid(DAY) - first.rem_euclid(DAY));
                    Some((ev.start + by, ev.end + by))
                }
                Hit::Time(t) => {
                    let day = t.div_euclid(DAY) * DAY;
                    let (a, b) = (grid::quarter(t.min(day + now.rem_euclid(DAY))), grid::quarter(t.max(day + now.rem_euclid(DAY))));
                    Some((a, b.max(a + 900)))
                }
                Hit::Day(_) => None,
            }
        };
        if to != self.down.as_ref().and_then(|d| d.to) {
            self.down.as_mut().unwrap().to = to;
            f.fresh = true;
        }
    }

    // What is changed.

    fn draft(&self, s: &Seen) -> Draft {
        let v = &s.ev;
        Draft {
            src: Some(s.clone()),
            book: s.book,
            start: v.start,
            end: v.end,
            all_day: v.all_day,
            rule: v.rule.clone(),
            remind: v.remind,
            pick: None,
            shown: Date::of(v.start),
            auto: false,
            title: v.title.clone(),
            place: v.place.clone(),
            note: v.note.clone(),
            wrong: false,
        }
    }
    fn begin(&mut self, e: &Env, f: &mut Face, start: i64, end: i64, all_day: bool, auto: bool) {
        // New ones go where the last one went.
        let last: String = store::load(&agenda::dir().join("last.json"));
        let book = self.books.iter().position(|b| b.id == last && !b.fixed).unwrap_or(0);
        let d = Draft {
            src: None,
            book,
            start,
            end,
            all_day,
            rule: String::new(),
            remind: None,
            pick: None,
            shown: Date::of(start),
            auto,
            title: String::new(),
            place: String::new(),
            note: String::new(),
            wrong: false,
        };
        self.edit(e, f, d);
    }
    fn edit(&mut self, e: &Env, f: &mut Face, d: Draft) {
        if d.src.as_ref().is_some_and(|s| self.books[s.book].fixed) {
            self.open = Some(Open::Look(d.src.unwrap()));
            f.no_focus();
            return;
        }
        f.set(TITLE, &d.title);
        f.set(PLACE, &d.place);
        f.set(NOTE, &d.note.replace('\n', " "));
        self.open = Some(Open::Edit(d));
        self.fill_times(e.h24, f);
        f.go_to(TITLE);
    }
    fn fill_times(&self, h24: bool, f: &mut Face) {
        if let Some(Open::Edit(d)) = &self.open {
            f.set(FROM, &date::clock(date::minutes(d.start), h24));
            f.set(TO, &date::clock(date::minutes(d.end), h24));
        }
    }
    fn plan(&self, d: &Draft) -> Plan {
        let (start, mut end) = (d.start, d.end);
        if d.all_day {
            end = end.max(start + DAY);
        }
        Plan {
            uid: uid(),
            title: if d.title.trim().is_empty() { tr("New event").into() } else { d.title.trim().into() },
            place: d.place.clone(),
            note: d.note.clone(),
            start,
            end: end.max(start),
            all_day: d.all_day,
            rule: d.rule.clone(),
            remind: d.remind,
        }
    }
    fn source(&self, s: &Seen) -> Option<(&Book, &Thing)> {
        match s.key {
            Key::Thing(k) => Some((&self.books[s.book], self.things[s.book].get(k)?)),
            Key::Own(_) => None,
        }
    }
    fn mine(&self, s: &Seen) -> Option<OwnEvent> {
        match s.key {
            Key::Own(i) => self.own.get(i).cloned(),
            Key::Thing(_) => None,
        }
    }
    fn add(&self, book: usize, p: &Plan, skip: &[i64]) -> Step {
        if book == 0 {
            return Step::Own(
                None,
                Some(OwnEvent {
                    title: p.title.clone(),
                    start: p.start,
                    end: Some(p.end).filter(|e| *e > p.start),
                    all_day: p.all_day,
                    place: p.place.clone(),
                    note: p.note.clone(),
                    rule: p.rule.clone(),
                    skip: skip.to_vec(),
                    remind: p.remind,
                }),
            );
        }
        let b = &self.books[book];
        let mut text = agenda::written(p, None);
        for t in skip {
            text = agenda::without(&text, *t, p.all_day);
        }
        Step::Thing(b.id.clone(), cal::address(&b.url, &format!("{}.ics", p.uid)), Some(text))
    }
    fn away(&self, s: &Seen) -> Option<Step> {
        match self.source(s) {
            Some((b, t)) => Some(Step::Thing(b.id.clone(), t.href.clone(), None)),
            None => Some(Step::Own(Some(self.mine(s)?), None)),
        }
    }
    fn skip(&self, s: &Seen, at: i64) -> Option<Step> {
        match self.source(s) {
            Some((b, t)) => Some(Step::Thing(b.id.clone(), t.href.clone(), Some(agenda::without(&t.text, at, s.ev.all_day)))),
            None => {
                let was = self.mine(s)?;
                let mut is = was.clone();
                is.skip.push(at);
                Some(Step::Own(Some(was), Some(is)))
            }
        }
    }
    /// The event, or the whole series, becomes this.
    fn become_(&self, s: &Seen, p: &Plan) -> Option<Step> {
        match self.source(s) {
            Some((b, t)) => Some(Step::Thing(b.id.clone(), t.href.clone(), Some(agenda::written(p, Some((&t.text, s.ev.first)))))),
            None => {
                let was = self.mine(s)?;
                let by = p.start - was.start;
                let is = OwnEvent {
                    title: p.title.clone(),
                    start: p.start,
                    end: Some(p.end).filter(|e| *e > p.start),
                    all_day: p.all_day,
                    place: p.place.clone(),
                    note: p.note.clone(),
                    rule: p.rule.clone(),
                    skip: was.skip.iter().map(|t| t + by).collect(),
                    remind: p.remind,
                };
                Some(Step::Own(Some(was), Some(is)))
            }
        }
    }
    /// The series ends before this one.
    fn cut(&self, s: &Seen) -> Option<Step> {
        let v = &s.ev;
        let p = Plan {
            uid: v.uid.clone(),
            title: v.title.clone(),
            place: v.place.clone(),
            note: v.note.clone(),
            start: v.first,
            end: v.first + (v.end - v.start),
            all_day: v.all_day,
            rule: grid::until(&v.rule, Date::of(v.start).add(-1)),
            remind: v.remind,
        };
        self.become_(s, &p)
    }
    fn skipped(&self, s: &Seen) -> Vec<i64> {
        match self.source(s) {
            Some((_, t)) => cal::skipped(&t.text, &rancor_platform::zone::here),
            None => self.mine(s).map(|o| o.skip).unwrap_or_default(),
        }
    }
    fn steps(&self, d: &Draft, scope: Scope, gone: bool) -> Option<Vec<Step>> {
        let mut p = self.plan(d);
        let Some(s) = &d.src else { return Some(vec![self.add(d.book, &p, &[])]) };
        let v = &s.ev;
        let scope = if scope == Scope::Later && v.start == v.first { Scope::All } else { scope };
        if let Some(at) = v.instead {
            p.rule.clear();
            let skip = self.skip(s, at)?;
            return Some(if gone { vec![skip] } else { vec![skip, self.add(d.book, &p, &[])] });
        }
        if !s.series() || scope == Scope::All {
            if gone {
                return Some(vec![self.away(s)?]);
            }
            if s.series() {
                let by = p.start - v.start;
                (p.start, p.end) = (v.first + by, v.first + by + (p.end - p.start));
                if p.rule == v.rule {
                    p.rule = grid::moved(&p.rule, grid::whole_days(v.start, v.start + by));
                }
            }
            return Some(if s.book == d.book { vec![self.become_(s, &p)?] } else { vec![self.away(s)?, self.add(d.book, &p, &[])] });
        }
        if scope == Scope::One {
            p.rule.clear();
            let skip = self.skip(s, v.start)?;
            return Some(if gone { vec![skip] } else { vec![skip, self.add(d.book, &p, &[])] });
        }
        let cut = self.cut(s)?;
        if gone {
            return Some(vec![cut]);
        }
        let by = p.start - v.start;
        if p.rule == v.rule {
            p.rule = grid::moved(&p.rule, grid::whole_days(v.start, v.start + by));
        }
        let skip: Vec<i64> = self.skipped(s).into_iter().filter(|t| *t > v.start).map(|t| t + by).collect();
        Some(vec![cut, self.add(d.book, &p, &skip)])
    }
    /// Do these, and answer how they are taken back.
    fn make(&mut self, v: Vec<Step>) -> Vec<Step> {
        let mut back = vec![];
        for s in v {
            back.push(match s {
                Step::Own(was, is) => {
                    let mut own: Vec<OwnEvent> = store::load(&events_file());
                    let at = was.as_ref().and_then(|w| own.iter().position(|o| o == w));
                    match (at, is.clone()) {
                        (Some(i), Some(n)) => own[i] = n,
                        (Some(i), None) => drop(own.remove(i)),
                        (None, n) => own.extend(n),
                    }
                    let _ = store::save(&events_file(), &own);
                    Step::Own(is, was)
                }
                Step::Thing(b, href, text) => {
                    let was = agenda::put(&b, &href, text.as_deref());
                    Step::Thing(b, href, was)
                }
            });
        }
        back.reverse();
        self.load();
        back
    }
    fn commit(&mut self, e: &Env, f: &mut Face, d: &Draft, scope: Scope, gone: bool) {
        let Some(v) = self.steps(d, scope, gone) else { return };
        let back = self.make(v);
        self.undo.push(back);
        if self.undo.len() > 40 {
            self.undo.remove(0);
        }
        let _ = store::save(&agenda::dir().join("last.json"), &self.books[d.book].id);
        self.open = None;
        f.no_focus();
        if gone {
            f.say(tr("Deleted. Ctrl+Z brings it back"));
        }
        self.sync(e, f);
    }
    /// Keep it, or ask first which of the series is meant.
    fn settle(&mut self, e: &Env, f: &mut Face, d: Draft, gone: bool) {
        if d.src.as_ref().is_some_and(|s| s.series()) {
            f.no_focus();
            self.open = Some(Open::Ask(d, gone));
        } else {
            self.commit(e, f, &d, Scope::All, gone);
        }
    }
    fn sync(&mut self, e: &Env, f: &Face) {
        if self.accounts.is_empty() && self.books.iter().all(|b| b.url.is_empty()) {
            return;
        }
        if self.syncing {
            self.again = true;
            return;
        }
        (self.syncing, self.synced) = (true, Some(Instant::now()));
        let (link, h) = (e.link.clone(), f.h());
        util::thread("calendar", move || {
            let any = agenda::sync();
            tell::<Calendar>(&link, h, move |b, e, f| {
                b.syncing = false;
                if agenda::accounts().iter().any(|a| a.trouble == agenda::CLASH) {
                    f.say(tr("Changed elsewhere too; kept the server version"));
                }
                if any || b.accounts != agenda::accounts() {
                    b.load();
                    if b.finding {
                        let s = f.text(FIND).to_string();
                        b.search(&s);
                    }
                }
                if std::mem::take(&mut b.again) {
                    b.sync(e, f);
                }
            });
        });
    }
    fn with_book(&mut self, i: usize, change: impl FnOnce(&mut Book)) {
        let mut b = self.books[i].clone();
        change(&mut b);
        agenda::with_books(|v| match v.iter_mut().find(|x| x.id == b.id) {
            Some(x) => *x = b,
            None => v.push(b),
        });
        self.load();
    }
    fn begin_account(&mut self, f: &mut Face, again: Option<String>) {
        let known = again.as_ref().and_then(|id| self.accounts.iter().find(|a| a.id == *id)).cloned();
        let service = known.as_ref().map_or(0, |a| SERVICES.iter().position(|s| s.1 == a.server).unwrap_or(3));
        f.set(SERVER, known.as_ref().map_or("", |a| &a.server));
        f.set(USER, known.as_ref().map_or("", |a| &a.user));
        f.secret(PASS);
        f.go_to(if known.is_some() { PASS } else { USER });
        self.open = Some(Open::Account { service, busy: false, why: None });
    }
    fn sign_in(&mut self, e: &Env, f: &mut Face) {
        let Some(Open::Account { service, busy, why, .. }) = &mut self.open else { return };
        let (user, pass) = (f.text(USER).trim().to_string(), f.text(PASS).to_string());
        let server = if SERVICES[*service].1.is_empty() { f.text(SERVER).trim().to_string() } else { SERVICES[*service].1.to_string() };
        if *busy || user.is_empty() || pass.is_empty() || server.is_empty() {
            return;
        }
        (*busy, *why) = (true, None);
        let name = if *service < 3 { SERVICES[*service].0.to_string() } else { agenda::server(&server).split('/').nth(2).unwrap_or("").to_string() };
        let (link, h) = (e.link.clone(), f.h());
        util::thread("sign in", move || {
            let r = agenda::sign_in(&server, &user, &pass);
            let secret = agenda::lock(&pass);
            tell::<Calendar>(&link, h, move |b, e, f| match r {
                Ok((home, found)) => {
                    let id = util::sha256(format!("{user} {home}").as_bytes())[..12].to_string();
                    let a = Account { id: id.clone(), name, user, server, home, secret, trouble: String::new() };
                    agenda::with_accounts(|v| match v.iter_mut().find(|x| x.id == id) {
                        Some(x) => *x = a,
                        None => v.push(a),
                    });
                    agenda::with_books(|v| agenda::shelve(v, &id, &found));
                    b.open = None;
                    f.no_focus();
                    f.set(PASS, "");
                    f.say(tr("Signed in. The events are coming"));
                    b.load();
                    b.sync(e, f);
                }
                Err(w) => {
                    if let Some(Open::Account { busy, why, .. }) = &mut b.open {
                        (*busy, *why) = (false, Some(w));
                    }
                }
            });
        });
    }
    /// What an event is called; for those who cannot see where it stands also when it is.
    fn called(&self, s: &Seen, h24: bool) -> String {
        if !crate::uia::heard() {
            return s.ev.title.clone();
        }
        let title = if s.ev.title.is_empty() { tr("Without a title") } else { &s.ev.title };
        format!("{title}, {}", self.when(&s.ev, h24))
    }
    /// The words for when it is.
    fn when(&self, v: &Event, h24: bool) -> String {
        let (a, b) = grid::days(v.start, v.end);
        let one = b == a.add(1);
        let clock = |t: i64| date::clock(date::minutes(t), h24);
        match (v.all_day, one) {
            (true, true) => capital(&long_date(a)),
            (true, false) => format!("{} – {}", short_date(a), short_date(b.add(-1))),
            (false, true) if v.end <= v.start => format!("{}, {}", capital(&long_date(a)), clock(v.start)),
            (false, true) => format!("{}, {}", capital(&long_date(a)), date::range(date::minutes(v.start), date::minutes(v.end), h24)),
            _ => format!("{} {} – {} {}", short_date(a), clock(v.start), short_date(Date::of(v.end)), clock(v.end)),
        }
    }

    // How it looks.

    fn bar_of(&self, t: &mut Sheet, i: usize, b: &grid::Bar, r: Rect, now: i64) {
        let s = &self.seen[i];
        let c = t.c;
        let past = s.ev.end <= now;
        let color = self.color(s);
        let title = if s.ev.title.is_empty() { tr("Without a title").to_string() } else { s.ev.title.clone() };
        if s.bar() {
            let (bg, ink) = tints(&c, color, past);
            let q = r.h * 0.28;
            let (l, e) = (b.before, b.after);
            t.draw(r, move |p| {
                // Where it goes on, there is no round end.
                let wide = rect(r.x - if l { q } else { 0.0 }, r.y, r.w + if l { q } else { 0.0 } + if e { q } else { 0.0 }, r.h);
                p.clip(r);
                p.fill(wide, q, bg);
                if !l {
                    p.fill(rect(r.x + 4.0, r.y + 4.0, 3.0, r.h - 8.0), 1.5, rgb(color).alpha(if past { 0.5 } else { 1.0 }));
                }
                p.unclip();
            });
            t.text(&title, rect(r.x + 11.0, r.y, r.w - 14.0, r.h), 11.5, 600, ink);
        } else {
            let at = date::clock(date::minutes(s.ev.start), t.h24);
            let w = t.wide(&at, 10.5, 400);
            let far = r.w > w + 70.0;
            t.fill(rect(r.x + 4.0, r.cy() - 3.5, 7.0, 7.0), 3.5, rgb(color).alpha(if past { 0.5 } else { 1.0 }));
            t.text(&title, rect(r.x + 16.0, r.y, r.w - 18.0 - if far { w + 6.0 } else { 0.0 }, r.h), 11.5, 500, if past { c.dim } else { c.text });
            if far {
                t.right(&at, rect(r.x, r.y, r.w - 3.0, r.h), 10.5, 400, c.dim);
            }
        }
        t.place(r, &self.called(s, t.h24), r.h * 0.28, Open(i));
    }
    fn paint_head(&self, t: &mut Sheet, a: Rect) {
        let c = t.c;
        let today = Date::of(util::local_now());
        let (from, n) = self.days();
        if self.view == View::Month {
            let cw = a.w / 7.0;
            for i in 0..7 {
                t.right(&capital(weekday_short(from.add(i).weekday())), rect(a.x + i as f32 * cw, TOP, cw - 11.0, 24.0), 11.5, 600, if from.add(i).weekday() > 4 { c.faint } else { c.dim });
            }
            return;
        }
        let col = self.column(a.w);
        t.right(&format!("{} {}", tr("W"), grid::week(self.day)), rect(a.x, TOP + 6.0, GUTTER - 10.0, 26.0), 11.0, 500, c.faint);
        for i in 0..n {
            let d = from.add(i as i64);
            let r = rect(a.x + GUTTER + i as f32 * col, TOP + 2.0, col, 34.0);
            let name = if n == 1 { capital(weekday(d.weekday())) } else { capital(weekday_short(d.weekday())) };
            let num = d.d.to_string();
            let (w1, w2) = (t.wide(&name, 13.0, 500), t.wide(&num, 15.0, 650).max(12.0) + 14.0);
            let row = r.center(w1 + 6.0 + w2, r.h);
            let on = d == today;
            t.text(&name, rect(row.x, row.y, w1 + 2.0, row.h), 13.0, 500, if on { c.accent } else { c.dim });
            let dot = rect(row.right() - w2, row.cy() - 13.0, w2, 26.0);
            if on {
                t.fill(dot, 13.0, c.accent);
            }
            t.center(&num, dot, 15.0, 650, if on { c.on_accent } else { c.text });
            if n > 1 {
                t.place(row.inset(-4.0, 2.0), &long_date(d), 13.0, OnDay(d));
            }
        }
        let (v, bars) = self.bars();
        let all = bars.iter().map(|b| b.lane + 1).max().unwrap_or(0);
        let fit = self.lanes(all);
        let now = util::local_now();
        let top = TOP + 40.0;
        if all > 0 {
            let size = if t.wide(tr("all day"), 10.5, 400) > GUTTER - 14.0 { 9.0 } else { 10.5 };
            t.right(tr("all day"), rect(a.x, top, GUTTER - 10.0, LANE - 2.0), size, 400, c.faint);
        }
        let mut hidden = vec![0; n];
        for b in &bars {
            if b.lane >= fit || all > fit && b.lane == fit - 1 {
                hidden[b.from..b.from + b.len].iter_mut().for_each(|h| *h += 1);
                continue;
            }
            let r = rect(a.x + GUTTER + b.from as f32 * col + 1.0, top + b.lane as f32 * LANE, b.len as f32 * col - 5.0, LANE - 2.0);
            self.bar_of(t, v[b.i], b, r, now);
        }
        for (i, h) in hidden.into_iter().enumerate().filter(|h| h.1 > 0) {
            let r = rect(a.x + GUTTER + i as f32 * col + 1.0, top + (fit - 1) as f32 * LANE, col - 5.0, LANE - 2.0);
            t.text(&tr("{} more").replace("{}", &h.to_string()), r.inset(8.0, 0.0), 11.0, 500, c.dim);
            t.place(r, tr("More"), 6.0, OnDay(from.add(i as i64)));
        }
    }
    fn paint_hours(&self, t: &mut Sheet) {
        let c = t.c;
        let w = t.area.w;
        let (from, n) = self.days();
        let col = self.column(w);
        let now = util::local_now();
        let h24 = t.h24;
        let high = y_of(1440.0) + 8.0;
        let past_day = move |i: usize| from.add(i as i64).weekday() > 4;
        let line = c.line;
        let here = Date::of(now);
        let at = (here.days() - from.days()) as f32;
        let min = date::minutes(now) as f32;
        let sees_now = at >= 0.0 && at < n as f32;
        t.draw(rect(0.0, 0.0, w, high), move |p| {
            for i in 0..n {
                let x = GUTTER + i as f32 * col;
                if n > 1 && past_day(i) {
                    p.fill(rect(x, 0.0, col, high), 0.0, c.mark(0.018, 0.018));
                }
                if i > 0 {
                    p.fill(rect(x - 0.5, 0.0, 1.0, high), 0.0, line);
                }
            }
            for h in 0..=24 {
                let y = y_of(h as f32 * 60.0);
                p.fill(rect(GUTTER - 6.0, y - 0.5, w - GUTTER, 1.0), 0.0, line);
                // The time that is now stands there instead.
                if h < 24 && !(sees_now && (min - h as f32 * 60.0).abs() < 13.0) {
                    let s = date::clock(h * 60, h24);
                    p.text(&if h24 { s } else { s.replacen(":00", "", 1) }, rect(0.0, y - 9.0, GUTTER - 12.0, 18.0), style(10.5, 400, c.faint, Align::Right));
                }
            }
        });
        let moving = self.down.as_ref().and_then(|d| Some((d.hit, d.to?)));
        for (i, r, _) in self.blocks(w) {
            let s = &self.seen[i];
            let past = s.ev.end <= now && s.ev.start < now;
            let away = matches!(moving, Some((Hit::Event(k, _), _)) if k == i);
            self.block(t, s, r, past, if away { 0.35 } else { 1.0 }, (s.ev.start, s.ev.end));
            t.place(r, &self.called(s, t.h24), 6.0, Open(i));
        }
        if let Some((hit, (a, b))) = moving {
            let i = ((a.div_euclid(DAY) - from.days()) as f32).clamp(0.0, n as f32 - 1.0);
            let r = rect(GUTTER + i * col + 1.0, y_of(a.rem_euclid(DAY) as f32 / 60.0), col - 7.0, ((b - a) as f32 / 3600.0 * HOUR - 1.5).max(18.0));
            t.draw(r, move |p| p.fill(r.offset(0.0, 3.0).inset(-1.0, -1.0), 8.0, Color::BLACK.alpha(0.18)));
            match hit {
                Hit::Event(k, _) => self.block(t, &self.seen[k], r, false, 1.0, (a, b)),
                _ => {
                    let s = Seen { book: 0, key: Key::Own(0), ev: Event { title: tr("New event").into(), start: a, end: b, ..Default::default() } };
                    self.block(t, &s, r, false, 1.0, (a, b));
                }
            }
        }
        if sees_now {
            let y = y_of(min);
            let red = rgb(0xff3b30);
            t.draw(rect(0.0, y - 9.0, w, 18.0), move |p| {
                p.fill(rect(GUTTER - 6.0, y - 0.5, w - GUTTER, 1.0), 0.0, red.alpha(0.35));
                p.fill(rect(GUTTER + at * col, y - 1.0, col, 2.0), 1.0, red);
                p.circle(GUTTER + at * col, y, 4.0, red);
                p.text(&date::clock(min as i64, h24), rect(0.0, y - 9.0, GUTTER - 12.0, 18.0), style(10.5, 650, red, Align::Right));
            });
        }
        t.reach(high);
    }
    fn block(&self, t: &mut Sheet, s: &Seen, r: Rect, past: bool, see: f32, (a, b): (i64, i64)) {
        let c = t.c;
        let color = self.color(s);
        let (bg, ink) = tints(&c, color, past);
        let bg = bg.alpha(bg.a * see);
        let ink = ink.alpha(ink.a * see);
        let h24 = t.h24;
        let clock = move |x: i64| date::clock(date::minutes(x), h24);
        let title = if s.ev.title.is_empty() { tr("Without a title").to_string() } else { s.ev.title.clone() };
        let place = s.ev.place.clone();
        let times = if b > a { date::range(date::minutes(a), date::minutes(b), h24) } else { clock(a) };
        let back = c.sheet(rgb(0x1c1c20), Color::WHITE);
        t.draw(r, move |p| {
            // Lines do not show through it.
            p.fill(r, 6.0, back.alpha(see));
            p.fill(r, 6.0, bg);
            p.fill(rect(r.x + 3.0, r.y + 3.0, 3.0, r.h - 6.0), 1.5, rgb(color).alpha(see * if past { 0.55 } else { 1.0 }));
            let x = r.x + 11.0;
            let w = r.w - 14.0;
            if w < 12.0 {
                return;
            }
            if r.h < 34.0 {
                let k = p.measure(&title, 11.5, 600);
                p.text(&title, rect(x, r.y, w, r.h.min(24.0)), style(11.5, 600, ink, Align::Left));
                if k + 60.0 < w {
                    p.text(&clock(a), rect(x + k + 8.0, r.y, w - k - 8.0, r.h.min(24.0)), style(11.0, 400, ink.alpha(ink.a * 0.8), Align::Left));
                }
                return;
            }
            let high = p.height(&title, 12.0, 600, w).min(r.h - 22.0).clamp(16.0, 48.0);
            let mut wrap = style(12.0, 600, ink, Align::Left);
            wrap.wrap = high > 20.0;
            p.clip(r);
            p.text(&title, rect(x, r.y + 4.0, w, high), wrap);
            let mut y = r.y + 4.0 + high;
            for s in [&times, &place] {
                if !s.is_empty() && y + 15.0 <= r.bottom() {
                    p.text(s, rect(x, y, w, 15.0), style(11.0, 400, ink.alpha(ink.a * 0.8), Align::Left));
                    y += 15.0;
                }
            }
            p.unclip();
        });
    }
    fn paint_month(&self, t: &mut Sheet) {
        let c = t.c;
        let (w, h) = (t.area.w, t.area.h);
        let (from, n) = self.days();
        let rows = n / 7;
        let (cw, rh) = (w / 7.0, h / rows as f32);
        let now = util::local_now();
        let today = Date::of(now);
        let moving = self.down.as_ref().and_then(|d| Some((d.hit, d.to?)));
        let mark = moving.map(|(_, (a, b))| grid::days(a, b));
        let (m, day) = (self.day.m, self.day);
        t.draw(rect(0.0, 0.0, w, h), move |p| {
            for i in 0..n {
                let d = from.add(i as i64);
                let r = rect((i % 7) as f32 * cw, (i / 7) as f32 * rh, cw, rh);
                if d.weekday() > 4 {
                    p.fill(r, 0.0, c.mark(0.018, 0.018));
                }
                if mark.is_some_and(|(a, b)| d >= a && d < b) {
                    p.fill(r.inset(2.0, 2.0), 8.0, c.accent.alpha(0.16));
                } else if d == day && d != today {
                    p.fill(rect(r.right() - 32.0, r.y + 4.0, 26.0, 22.0), 11.0, c.mark(0.12, 0.08));
                }
                p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.line);
                if i % 7 > 0 {
                    p.fill(rect(r.x, r.y, 1.0, r.h), 0.0, c.line);
                }
                let dot = rect(r.right() - 32.0, r.y + 4.0, 26.0, 22.0);
                let ink = if d == today {
                    p.fill(dot, 11.0, c.accent);
                    c.on_accent
                } else if d.m == m {
                    c.text
                } else {
                    c.faint
                };
                p.text(&d.d.to_string(), dot, style(12.5, if d == today { 650 } else { 500 }, ink, Align::Center));
                if d.d == 1 && r.w > 90.0 {
                    p.text(month_short(d.m), rect(r.x, r.y + 4.0, r.w - 36.0, 22.0), style(11.5, 600, ink, Align::Right));
                }
            }
        });
        for i in 0..n {
            let d = from.add(i as i64);
            let r = rect((i % 7) as f32 * cw, (i / 7) as f32 * rh, cw, rh);
            t.place(rect(r.right() - 32.0, r.y + 4.0, 26.0, 22.0), &long_date(d), 11.0, OnDay(d));
        }
        let (v, more) = self.month(w, h);
        for (b, i, r) in &v {
            self.bar_of(t, *i, b, *r, now);
        }
        for (d, k, r) in more {
            t.text(&tr("{} more").replace("{}", &k.to_string()), r.inset(5.0, 0.0), 11.0, 500, c.dim);
            t.place(r, tr("More"), 6.0, OnDay(d));
        }
        t.list.high = h;
    }
    fn paint_year(&self, t: &mut Sheet) {
        let c = t.c;
        let w = t.area.w - 48.0;
        let cols = ((w / 210.0) as usize).clamp(2, 4);
        let one = w / cols as f32;
        let rows = 12usize.div_ceil(cols);
        let high = ((t.area.h - 8.0) / rows as f32).clamp(172.0, 240.0);
        let today = Date::of(util::local_now());
        // How much there is on each day.
        let first = Date::new(self.day.y, 1, 1).days();
        let mut full = vec![0u8; 366];
        for s in &self.seen {
            let (a, b) = grid::days(s.ev.start, s.ev.end);
            for d in a.days()..b.days().min(a.days() + 400) {
                if let Some(x) = usize::try_from(d - first).ok().and_then(|i| full.get_mut(i)) {
                    *x = x.saturating_add(1);
                }
            }
        }
        for m in 1..=12u8 {
            let i = m as usize - 1;
            let r = rect(24.0 + (i % cols) as f32 * one, 8.0 + (i / cols) as f32 * high, one, high);
            let d = Date::new(self.day.y, m, 1);
            let name = rect(r.x + 4.0, r.y, one - 26.0, 26.0);
            t.text(&capital(month(m)), name.inset(6.0, 0.0), 14.5, 650, if (today.y, today.m) == (d.y, d.m) { c.accent } else { c.text });
            t.place(rect(name.x, name.y, t.wide(&capital(month(m)), 14.5, 650) + 12.0, 26.0), month(m), 8.0, OnMonth(d));
            let cell = (one - 26.0) / 7.0;
            let line = ((high - 48.0) / 6.0).min(24.0);
            let (start, _) = grid::month(d, self.monday);
            for k in 0..7 {
                let s: String = weekday_short(start.add(k).weekday()).chars().take(1).collect();
                t.center(&s.to_uppercase(), rect(r.x + 4.0 + k as f32 * cell, r.y + 26.0, cell, 16.0), 9.5, 600, c.faint);
            }
            for k in 0..d.month_len() {
                let day = d.add(k as i64);
                let at = (day.days() - start.days()) as usize;
                let b = rect(r.x + 4.0 + (at % 7) as f32 * cell, r.y + 43.0 + (at / 7) as f32 * line, cell, line);
                let round = b.center(line.min(cell) - 1.0, line.min(cell) - 1.0);
                let n = full.get((day.days() - first) as usize).copied().unwrap_or(0);
                let on = day == today;
                if on {
                    t.fill(round, round.h / 2.0, c.accent);
                } else if n > 0 {
                    t.fill(round, round.h / 2.0, c.accent.alpha((0.10 + 0.07 * n as f32).min(0.42)));
                }
                t.center(
                    &(k + 1).to_string(),
                    b,
                    11.0,
                    if on { 650 } else { 400 },
                    if on {
                        c.on_accent
                    } else if day.weekday() > 4 {
                        c.dim
                    } else {
                        c.text
                    },
                );
                t.place(round, &long_date(day), round.h / 2.0, OnDay(day));
            }
        }
        t.reach(16.0 + rows as f32 * high);
    }
    fn paint_hits(&self, t: &mut Sheet) {
        let c = t.c;
        if self.hits.is_empty() {
            let s = t.typed(FIND).trim().is_empty();
            return t.empty(g::SEARCH, if s { tr("Find an event") } else { nothing() }, tr("Searches titles, locations and notes, roughly a year each way"));
        }
        let col = t.column(680.0);
        let mut y = 4.0;
        let mut last = None;
        for &i in self.hits.iter().take(400) {
            let s = &self.seen[i];
            let d = Date::of(s.ev.start);
            if last != Some(d) {
                last = Some(d);
                let head = if d.y == Date::of(util::local_now()).y { capital(&long_date(d)) } else { format!("{} {}", capital(&long_date(d)), d.y) };
                t.text(&head, rect(col.x + 4.0, y + 10.0, col.w, 20.0), 12.5, 650, c.dim);
                y += 34.0;
            }
            let r = rect(col.x, y, col.w, 46.0);
            t.card(r);
            t.fill(rect(r.x + 12.0, r.y + 11.0, 4.0, 24.0), 2.0, rgb(self.color(s)));
            let at = if s.ev.all_day { tr("all day").to_string() } else { date::clock(date::minutes(s.ev.start), t.h24) };
            t.text(&s.ev.title, rect(r.x + 28.0, r.y + if s.ev.place.is_empty() { 0.0 } else { 6.0 }, r.w - 120.0, if s.ev.place.is_empty() { r.h } else { 18.0 }), 13.5, 600, c.text);
            t.text(&s.ev.place, rect(r.x + 28.0, r.y + 24.0, r.w - 120.0, 16.0), 12.0, 400, c.dim);
            t.right(&at, rect(r.x, r.y, r.w - 14.0, r.h), 12.5, 400, c.dim);
            t.place(r, &self.called(s, t.h24), 14.0, Open(i));
            y += 52.0;
        }
        t.reach(y);
    }
    /// A small month to choose a day from. Answers how high it is.
    fn small_month(&self, t: &mut Sheet, d: &Draft, r: Rect, on: Date) -> f32 {
        let c = t.c;
        let (start, rows) = grid::month(d.shown, self.monday);
        let high = 34.0 + 18.0 + rows as f32 * 27.0 + 8.0;
        t.fill(rect(r.x, r.y, r.w, high), 12.0, c.well);
        t.text(&format!("{} {}", capital(month(d.shown.m)), d.shown.y), rect(r.x + 14.0, r.y + 5.0, r.w, 28.0), 13.0, 650, c.text);
        for (k, (gl, by)) in [(g::LEFT, -1), (g::RIGHT, 1)].into_iter().enumerate() {
            let b = rect(r.right() - 68.0 + k as f32 * 30.0, r.y + 5.0, 28.0, 28.0);
            t.icon(gl, b, 11.0, c.dim);
            t.place(b, if by < 0 { tr("Month before") } else { tr("Next month") }, 14.0, Flip(by));
        }
        let cell = (r.w - 16.0) / 7.0;
        let today = Date::of(util::local_now());
        for i in 0..7 {
            t.center(&capital(weekday_short(start.add(i).weekday())), rect(r.x + 8.0 + i as f32 * cell, r.y + 34.0, cell, 16.0), 10.0, 600, c.faint);
        }
        for i in 0..rows * 7 {
            let x = start.add(i as i64);
            let b = rect(r.x + 8.0 + (i % 7) as f32 * cell, r.y + 53.0 + (i / 7) as f32 * 27.0, cell, 26.0).center(30.0, 26.0);
            if x == on {
                t.fill(b, 13.0, c.accent);
            }
            t.center(
                &x.d.to_string(),
                b,
                12.5,
                if x == on || x == today { 650 } else { 400 },
                if x == on {
                    c.on_accent
                } else if x == today {
                    c.accent
                } else if x.m == d.shown.m {
                    c.text
                } else {
                    c.faint
                },
            );
            t.place(b, &long_date(x), 13.0, Day(x));
        }
        high
    }
    fn paint_edit(&self, t: &mut Sheet, d: &Draft) {
        let (c, a) = (t.c, t.area);
        let (x, w) = (a.x + 20.0, a.w - 40.0);
        let mut y = a.y + 20.0;
        t.field(rect(x, y, w, 38.0), TITLE, tr("New event"), None, 16.0);
        y += 46.0;
        // While a day is chosen the rest makes room for the small month.
        let short = d.pick.is_some();
        if !short {
            t.field(rect(x, y, w, 32.0), PLACE, tr("Place or address of a call"), Some(g::PLACE), 13.0);
            y += 44.0;
        }
        let row = |t: &mut Sheet, y: f32, s: &str| t.text(s, rect(x + 2.0, y, 110.0, 30.0), 13.0, 400, c.dim);
        row(t, y, tr("All day"));
        t.toggle(rect(x + w - 50.0, y + 2.0, 50.0, 26.0), tr("All day"), d.all_day, AllDay);
        y += 38.0;
        let last = Date::of(if d.all_day { d.end - 1 } else { d.end });
        for (label, field, day, pick) in [(tr("Begins"), FROM, Date::of(d.start), self::Pick::From), (tr("Ends"), TO, last, self::Pick::To)] {
            row(t, y, label);
            let tw = if d.all_day { 0.0 } else { 86.0 };
            let b = rect(x + 112.0, y, w - 112.0 - if d.all_day { 0.0 } else { tw + 8.0 }, 30.0);
            t.drop(b, &short_date(day), Pick(pick));
            if !d.all_day {
                t.field(rect(x + w - tw, y, tw, 30.0), field, "9:00", None, 13.0);
            }
            y += 38.0;
            if d.pick == Some(pick) {
                y += self.small_month(t, d, rect(x, y, w, 0.0), day) + 10.0;
            }
        }
        if d.wrong {
            t.text(tr("Use times like 9:30 or 14"), rect(x + 2.0, y - 6.0, w, 18.0), 12.0, 400, c.bad);
            y += 18.0;
        }
        // One that stands instead of another belongs to a series already.
        if d.src.as_ref().is_none_or(|s| s.ev.instead.is_none()) {
            let r = Rule::read(&d.rule, Date::of(d.start));
            row(t, y, tr("Repeats"));
            t.drop(rect(x + 112.0, y, w - 112.0, 30.0), &often_name(r, &d.rule), Often);
            y += 38.0;
            if let Some(r) = r.filter(|_| !d.rule.is_empty()) {
                row(t, y, tr("Until"));
                let b = rect(x + 112.0, y, w - 112.0 - if r.until.is_some() { 38.0 } else { 0.0 }, 30.0);
                t.drop(b, &r.until.map_or(tr("For ever").into(), short_date), Pick(self::Pick::Until));
                if r.until.is_some() {
                    t.button(rect(x + w - 30.0, y, 30.0, 30.0), Some(g::CLOSE), "", Look::Quiet, Endless);
                }
                y += 38.0;
                if d.pick == Some(self::Pick::Until) {
                    y += self.small_month(t, d, rect(x, y, w, 0.0), r.until.unwrap_or_default()) + 10.0;
                }
            }
        }
        if !short {
            row(t, y, tr("Reminder"));
            t.drop(rect(x + 112.0, y, w - 112.0, 30.0), &bell_name(d.remind), Remind);
            y += 38.0;
        }
        if !short && self.books.iter().filter(|b| !b.fixed).count() > 1 {
            row(t, y, tr("Calendar"));
            t.drop(rect(x + 112.0, y, w - 112.0, 30.0), &self.books[d.book].name, Book);
            t.fill(rect(x + 100.0, y + 10.5, 9.0, 9.0), 4.5, rgb(self.books[d.book].color));
            y += 38.0;
        }
        if !short {
            t.field(rect(x, y + 2.0, w, 32.0), NOTE, tr("Notes"), Some(g::TEXT), 13.0);
            y += 50.0;
        }
        if d.src.is_some() {
            t.button(rect(x, y, 90.0, 32.0), None, tr("Delete"), Look::Bad, Delete);
        }
        t.button(rect(x + w - 200.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
        t.button(rect(x + w - 96.0, y, 96.0, 32.0), None, if d.src.is_some() { tr("Save") } else { tr("Add") }, Look::Strong, Save);
        t.reach(y + 32.0 + 20.0);
    }
    fn paint_account(&self, t: &mut Sheet, service: usize, busy: bool, why: &Option<Why>) {
        let (c, a) = (t.c, t.area);
        let (x, w) = (a.x + 22.0, a.w - 44.0);
        let mut y = a.y + 20.0;
        t.text(tr("Add an account"), rect(x, y, w, 22.0), 16.0, 650, c.text);
        y += 36.0;
        t.choice(rect(x, y, w, 32.0), SERVICES.iter().enumerate().map(|(i, s)| (if i == 3 { tr("Other").to_string() } else { s.0.into() }, i == service, Service(i))).collect());
        y += 46.0;
        if SERVICES[service].1.is_empty() {
            t.field(rect(x, y, w, 34.0), SERVER, if service == 2 { "cloud.example.com" } else { tr("Address of the server") }, Some(g::GLOBE), 13.5);
            y += 42.0;
        }
        t.field(rect(x, y, w, 34.0), USER, if service < 2 { tr("Address of your mail") } else { tr("Name") }, Some(g::PERSON), 13.5);
        y += 42.0;
        t.field(rect(x, y, w, 34.0), PASS, tr("Password"), Some(g::LOCK), 13.5);
        y += 44.0;
        let help = match service {
            0 => tr("Use an app-specific password, not your Apple ID password: Sign-In and Security › App-Specific Passwords."),
            1 => tr("Use a Fastmail app password with calendar access enabled."),
            2 => tr("Use a dedicated app password from Nextcloud Settings › Security."),
            _ => tr("Works with any CalDAV server. Passwords are encrypted by Windows and sent only there."),
        };
        y += t.para(help, (x + 2.0, y), w - 4.0, 12.5, 400, c.dim) + 10.0;
        if !SERVICES[service].2.is_empty() {
            t.small((x, y), Some(g::KEY), tr("Make one"), Look::Plain, Go2(SERVICES[service].2.into()));
            y += 40.0;
        }
        if let Some(why) = why {
            let s = match why {
                Why::Password => tr("Incorrect username or password.").to_string(),
                Why::Nothing => tr("There are no calendars at this address.").into(),
                Why::Net(s) => format!("{} {s}", tr("Unexpected response from the server.")),
            };
            y += t.para(&s, (x + 2.0, y), w - 4.0, 12.5, 500, c.bad) + 12.0;
        }
        t.line(x, y, w);
        y += 10.0;
        y += t.para(tr("Google and Outlook calendars are read-only via a private link."), (x + 2.0, y), w - 140.0, 12.0, 400, c.dim).max(30.0) + 16.0;
        t.small_right(x + w, y - 46.0, Some(g::LINK), tr("Use a link"), Look::Plain, Link);
        t.button(rect(x + w - 210.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
        t.button(rect(x + w - 106.0, y, 106.0, 32.0), None, if busy { tr("A moment…") } else { tr("Sign in") }, Look::Strong, SignIn);
        t.reach(y + 32.0 + 20.0);
    }
    fn paint_look(&self, t: &mut Sheet, s: &Seen) {
        let (c, a) = (t.c, t.area);
        let (x, w) = (a.x + 22.0, a.w - 44.0);
        let mut y = a.y + 20.0;
        let k = rgb(self.color(s));
        let h = t.para(&s.ev.title, (x + 16.0, y), w - 16.0, 17.0, 650, c.text);
        t.fill(rect(x, y + 3.0, 4.0, h - 4.0), 2.0, k);
        y += h + 8.0;
        y += t.para(&self.when(&s.ev, t.h24), (x, y), w, 13.0, 400, c.dim) + 6.0;
        if !s.ev.rule.is_empty() {
            t.text(&often_name(Rule::read(&s.ev.rule, Date::of(s.ev.first)), &s.ev.rule), rect(x, y, w, 18.0), 13.0, 400, c.dim);
            y += 24.0;
        }
        if !s.ev.place.is_empty() {
            y += t.para(&s.ev.place, (x, y), w, 13.0, 400, c.text) + 6.0;
        }
        let note: String = s.ev.note.chars().take(700).collect();
        if !note.trim().is_empty() {
            y += 4.0;
            y += t.para(note.trim(), (x, y), w, 12.5, 400, c.dim) + 6.0;
        }
        t.text(&self.books[s.book].name, rect(x, y, w, 18.0), 12.0, 400, c.faint);
        y += 34.0;
        if let Some(l) = grid::link(&s.ev.place).or(grid::link(&s.ev.note)) {
            t.small((x, y), Some(g::LINK), tr("Open the link"), Look::Plain, Go2(l.into()));
        }
        t.button(rect(x + w - 96.0, y, 96.0, 30.0), None, tr("Close"), Look::Strong, Shut);
        t.reach(y + 30.0 + 20.0);
    }
}

impl super::sheet::Acts for Act {}
impl Body for Calendar {
    type Act = Act;
    const WHICH: Which = Which::Calendar;
    const SIZE: (f32, f32) = (1120.0, 760.0);
    const LEAST: (f32, f32) = (820.0, 640.0);
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self> {
        let cfg = Config::load(&util::data_dir().join("config.toml"));
        agenda::mirror(&cfg.feeds.calendars);
        let view = match store::load::<String>(&agenda::dir().join("view.json")).as_str() {
            "day" => View::Day,
            "week" => View::Week,
            "year" => View::Year,
            _ => View::Month,
        };
        let mut c = Calendar {
            view,
            day: Date::of(util::local_now()),
            monday: cfg.general.week_starts_monday,
            books: vec![],
            accounts: vec![],
            things: vec![],
            own: vec![],
            stamps: (None, None),
            seen: vec![],
            span: (Date::default(), Date::default()),
            open: None,
            down: None,
            undo: vec![],
            finding: false,
            hits: vec![],
            dawn: true,
            wheel: 0,
            syncing: false,
            again: false,
            synced: None,
        };
        c.load();
        c.open(e, f, what);
        c.sync(e, f);
        f.timer(MINUTE, Some(20_000));
        Ok(c)
    }
    fn open(&mut self, e: &mut Env, f: &mut Face, what: &str) {
        let (word, rest) = what.split_once(' ').unwrap_or((what, ""));
        match word {
            "day" | "week" | "month" | "year" => {
                if let Some(d) = Date::parse(rest) {
                    self.go(f, d);
                }
                self.look(f, [View::Day, View::Week, View::Month, View::Year][["day", "week", "month", "year"].iter().position(|w| *w == word).unwrap()]);
            }
            "new" => {
                let _ = self.act(e, f, New);
                if !rest.is_empty() {
                    f.set(TITLE, rest);
                    self.typed(e, f, TITLE);
                }
            }
            "account" => self.begin_account(f, None),
            "undo" => {
                let _ = self.act(e, f, Undo);
            }
            _ => {}
        }
    }
    fn title(&self) -> String {
        if self.finding {
            return tr("Search").into();
        }
        match self.view {
            View::Year => self.day.y.to_string(),
            View::Day if rancor_core::i18n::polish() => format!("{} {} {}", self.day.d, rancor_core::i18n::month_of(self.day.m), self.day.y),
            View::Day => format!("{} {}, {}", month(self.day.m), self.day.d, self.day.y),
            _ => {
                let d = if self.view == View::Week { self.day.week_start(self.monday).add(3) } else { self.day };
                format!("{} {}", capital(month(d.m)), d.y)
            }
        }
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let one = |i: usize| {
            let b = &self.books[i];
            Row::go(if b.hidden { '\u{E739}' } else { '\u{E73A}' }, &b.name, false, Show(i)).color(rgb(b.color))
        };
        let mut v = vec![Row::Head(tr("My calendars").into()), one(0)];
        for a in &self.accounts {
            v.push(Row::Gap);
            v.push(Row::Head(format!("{}, {}", a.name, a.user)));
            v.extend((0..self.books.len()).filter(|&i| self.books[i].account == a.id).map(one));
            match a.trouble.as_str() {
                "" | agenda::CLASH => {}
                "password" => v.push(Row::go(g::LOCK, tr("Sign in again"), false, Account(Some(a.id.clone()))).color(rgb(0xff9f0a))),
                _ => v.push(Row::go(g::OFFLINE, tr("Not reached"), false, Sync).color(rgb(0xff9f0a))),
            }
        }
        let links: Vec<usize> = (1..self.books.len()).filter(|&i| !self.accounts.iter().any(|a| a.id == self.books[i].account)).collect();
        if !links.is_empty() {
            v.push(Row::Gap);
            v.push(Row::Head(tr("Only to look at").into()));
            v.extend(links.into_iter().map(one));
        }
        v.push(Row::Gap);
        v.push(Row::go(g::ADD, tr("Add an account"), false, Account(None)));
        v.push(Row::go(g::LINK, tr("Add a link"), false, Link));
        v
    }
    fn head(&self, _: &Env, _: f32) -> f32 {
        match self.view {
            _ if self.finding => 0.0,
            View::Month => 26.0,
            View::Year => 0.0,
            _ => {
                let n = self.bars().1.iter().map(|b| b.lane + 1).max().unwrap_or(0);
                42.0 + if n > 0 { self.lanes(n) as f32 * LANE + 4.0 } else { 0.0 }
            }
        }
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let r = t.area.right();
        if self.finding {
            let w = (t.area.w - 200.0).clamp(160.0, 340.0);
            t.field(rect(r - w - 44.0, 12.0, w, 32.0), FIND, tr("Search"), Some(g::SEARCH), 13.0);
            t.tools(r, 28.0, vec![(g::CLOSE, tr("Close"), true, false, Find)]);
            return;
        }
        let x = t.tools(r, 28.0, vec![(g::SEARCH, tr("Search"), true, false, Find), (g::ADD, tr("New event"), true, false, New)]);
        let views = [(View::Day, tr("Day")), (View::Week, tr("Week")), (View::Month, tr("Month")), (View::Year, tr("Year"))];
        let w = views.iter().map(|v| t.wide(v.1, 12.5, 600)).fold(0.0, f32::max) + 20.0;
        let c = rect(x - 10.0 - w * 4.0 - 6.0, 13.0, w * 4.0 + 6.0, 30.0);
        t.choice(c, views.into_iter().map(|(v, n)| (n.into(), v == self.view, View(v))).collect());
        let tw = t.wide(tr("Today"), 13.0, 600) + 26.0;
        let x = c.x - 10.0;
        t.tools(x, 28.0, vec![(g::RIGHT, tr("Forward"), true, false, Go(1))]);
        t.button(rect(x - 36.0 - 4.0 - tw, 13.0, tw, 30.0), None, tr("Today"), Look::Plain, Today);
        t.tools(x - 36.0 - 8.0 - tw, 28.0, vec![(g::LEFT, tr("Back"), true, false, Go(-1))]);
        // The rest stands below, over the whole width.
        if self.view != View::Year {
            let left = if t.area.x > super::room::SIDE { super::room::SIDE } else { 0.0 };
            self.paint_head(t, rect(left, TOP, r + 12.0 - left, 0.0));
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        match self.view {
            _ if self.finding => self.paint_hits(t),
            View::Month => self.paint_month(t),
            View::Year => self.paint_year(t),
            _ => self.paint_hours(t),
        }
    }
    fn placed(&mut self, f: &mut Face) {
        if std::mem::take(&mut self.dawn) && self.hours() {
            // What matters now, or else the first thing of the day.
            let (from, n) = self.days();
            let now = util::local_now();
            let first = self.seen.iter().filter(|s| !s.bar() && s.ev.start >= from.at(0) && s.ev.start < from.add(n as i64).at(0)).map(|s| date::minutes(s.ev.start)).min();
            let m = if (from..from.add(n as i64)).contains(&Date::of(now)) { (date::minutes(now) - 90).min(17 * 60) } else { first.unwrap_or(480).min(480) - 30 };
            let _ = f.scroll.to(y_of(m.max(0) as f32) - 10.0, None);
            f.scroll.spoil();
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.open.as_ref().map(|o| match o {
            Open::Edit(_) => 420.0,
            Open::Look(_) => 400.0,
            Open::Ask(..) => 320.0,
            Open::Account { .. } => 440.0,
            Open::Link(_) => 420.0,
            Open::Name(_) => 320.0,
        })
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet) {
        let (c, a) = (t.c, t.area);
        let (x, w) = (a.x + 22.0, a.w - 44.0);
        let mut y = a.y + 20.0;
        match self.open.as_ref().unwrap() {
            Open::Edit(d) => self.paint_edit(t, d),
            Open::Look(s) => self.paint_look(t, s),
            Open::Account { service, busy, why, .. } => self.paint_account(t, *service, *busy, why),
            Open::Ask(d, gone) => {
                t.center(if *gone { tr("Delete which?") } else { tr("Change which?") }, rect(x, y, w, 22.0), 16.0, 650, c.text);
                y += 28.0;
                y += t.para(&tr("“{}” repeats.").replace("{}", &d.title), (x, y), w, 13.0, 400, c.dim) + 14.0;
                let later = d.src.as_ref().is_some_and(|s| s.ev.start != s.ev.first && !s.ev.rule.contains("COUNT="));
                let look = if *gone { Look::Bad } else { Look::Plain };
                for (s, l, can) in [(Scope::One, tr("Only this one"), true), (Scope::Later, tr("This one and all after it"), later), (Scope::All, tr("All of them"), true)] {
                    if can {
                        t.button(rect(x, y, w, 34.0), None, l, if s == Scope::One && !*gone { Look::Strong } else { look }, Scope(s));
                        y += 42.0;
                    }
                }
                t.button(rect(x, y, w, 34.0), None, tr("Cancel"), Look::Quiet, Shut);
                t.reach(y + 34.0 + 14.0);
            }
            Open::Link(wrong) => {
                t.text(tr("Add a link"), rect(x, y, w, 22.0), 16.0, 650, c.text);
                y += 36.0;
                t.field(rect(x, y, w, 34.0), URL, "https://…/basic.ics", Some(g::LINK), 13.5);
                y += 44.0;
                if *wrong {
                    t.text(tr("Not a valid calendar address"), rect(x + 2.0, y, w, 18.0), 12.5, 500, c.bad);
                    y += 24.0;
                }
                y += t.para(
                    tr("Google: Calendar settings › “Secret address in iCal format”. Outlook: Settings › Shared calendars › Publish (ICS link). Keep this private link safe."),
                    (x + 2.0, y),
                    w - 4.0,
                    12.5,
                    400,
                    c.dim,
                ) + 18.0;
                t.button(rect(x + w - 200.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
                t.button(rect(x + w - 96.0, y, 96.0, 32.0), None, tr("Add"), Look::Strong, AddLink);
                t.reach(y + 32.0 + 20.0);
            }
            Open::Name(_) => {
                t.text(tr("Rename"), rect(x, y, w, 22.0), 16.0, 650, c.text);
                y += 36.0;
                t.field(rect(x, y, w, 34.0), NAME, tr("Name"), None, 13.5);
                y += 52.0;
                t.button(rect(x + w - 200.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
                t.button(rect(x + w - 96.0, y, 96.0, 32.0), None, tr("Save"), Look::Strong, Name);
                t.reach(y + 32.0 + 20.0);
            }
        }
    }
    fn shut_panel(&mut self, _: &mut Env, f: &mut Face) {
        self.open = None;
        f.set(PASS, "");
        f.no_focus();
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        let now = util::local_now();
        match a {
            View(v) => {
                self.look(f, v);
                let name = ["day", "week", "month", "year"][v as usize].to_string();
                let _ = store::save(&agenda::dir().join("view.json"), &name);
            }
            Go(n) => {
                let d = match self.view {
                    self::View::Day => self.day.add(n as i64),
                    self::View::Week => self.day.add(7 * n as i64),
                    self::View::Month => self.day.add_months(n),
                    self::View::Year => self.day.add_months(12 * n),
                };
                self.go(f, d);
            }
            Today => {
                self.go(f, Date::of(now));
                self.dawn = true;
            }
            Find => {
                self.finding = !self.finding;
                f.rewind();
                if self.finding {
                    f.set(FIND, "");
                    f.go_to(FIND);
                    self.hits.clear();
                } else {
                    f.no_focus();
                    self.dawn = true;
                }
            }
            New => {
                let hour = if self.day == Date::of(now) { (date::minutes(now) / 60 + 1).min(23) } else { 9 };
                self.begin(e, f, self.day.at(hour * 60), self.day.at(hour * 60 + 60), false, true);
            }
            Open(i) => {
                if let Some(s) = self.seen.get(i).cloned() {
                    let d = self.draft(&s);
                    self.edit(e, f, d);
                }
            }
            OnDay(d) => {
                self.day = d;
                self.look(f, self::View::Day);
                self.dawn = true;
            }
            OnMonth(d) => {
                self.day = d;
                self.look(f, self::View::Month);
            }
            Show(i) => self.with_book(i, |b| b.hidden ^= true),
            Only(i) => {
                let id = self.books[i].id.clone();
                let own = self.books[0].clone();
                agenda::with_books(|v| {
                    if !v.iter().any(|b| b.id == own.id) {
                        v.push(own);
                    }
                    v.iter_mut().for_each(|b| b.hidden = b.id != id)
                });
                self.load();
            }
            Color(i, c) => self.with_book(i, |b| b.color = c),
            Rename(i) => {
                f.set(NAME, &self.books[i].name);
                f.go_to(NAME);
                self.open = Some(Open::Name(i));
            }
            Name => {
                let s = f.text(NAME).trim().to_string();
                if let (Some(Open::Name(i)), false) = (&self.open, s.is_empty()) {
                    let i = *i;
                    self.with_book(i, |b| b.name = s);
                    self.shut_panel(e, f);
                }
            }
            Remove(i) => {
                agenda::remove(&self.books[i].id);
                self.load();
            }
            SignOut(id) => {
                agenda::sign_out(&id);
                self.load();
            }
            Sync => {
                self.sync(e, f);
                f.say(tr("Asking the servers…"));
            }
            Undo => match self.undo.pop() {
                Some(v) => {
                    self.make(v);
                    self.sync(e, f);
                    f.say(tr("Taken back"));
                }
                None => f.say(tr("There is nothing to take back")),
            },
            AllDay | Pick(_) | Day(_) | Flip(_) | SetOften(_) | Endless | SetRemind(_) | SetBook(_) => {
                let Some(Open::Edit(d)) = &mut self.open else { return Ok(()) };
                match a {
                    AllDay => {
                        d.all_day ^= true;
                        d.auto = false;
                        let (a, b) = grid::days(d.start, d.end);
                        if d.all_day {
                            (d.start, d.end) = (a.at(0), b.at(0));
                        } else {
                            let hour = (date::minutes(now) / 60 + 1).min(22) * 60;
                            (d.start, d.end) = (a.at(hour), b.add(-1).at(hour + 60));
                        }
                    }
                    Pick(p) => {
                        d.pick = if d.pick == Some(p) { None } else { Some(p) };
                        d.shown = match p {
                            self::Pick::From => Date::of(d.start),
                            self::Pick::To => Date::of(d.end - d.all_day as i64),
                            self::Pick::Until => Rule::read(&d.rule, Date::of(d.start)).and_then(|r| r.until).unwrap_or(Date::of(d.start).add_months(1)),
                        };
                    }
                    Flip(n) => d.shown = d.shown.add_months(n),
                    Day(x) => {
                        d.auto = false;
                        match d.pick {
                            Some(self::Pick::From) => {
                                let by = x.at(0) - Date::of(d.start).at(0);
                                (d.start, d.end) = (d.start + by, d.end + by);
                            }
                            Some(self::Pick::To) => {
                                let end = if d.all_day { x.add(1).at(0) } else { x.at(date::minutes(d.end)) };
                                // An end before the beginning moves the beginning.
                                if end <= d.start {
                                    d.start = if d.all_day { x.at(0) } else { end - 3600 };
                                }
                                d.end = end;
                            }
                            Some(self::Pick::Until) => {
                                if let Some(r) = Rule::read(&d.rule, Date::of(d.start)) {
                                    d.rule = Rule { until: Some(x.max(Date::of(d.start))), ..r }.write();
                                }
                            }
                            None => {}
                        }
                        d.pick = None;
                    }
                    SetOften(None) => d.rule.clear(),
                    SetOften(Some((often, every))) => d.rule = Rule::new(often, every).write(),
                    Endless => {
                        if let Some(r) = Rule::read(&d.rule, Date::of(d.start)) {
                            d.rule = Rule { until: None, ..r }.write();
                        }
                    }
                    SetRemind(m) => d.remind = m,
                    SetBook(i) => d.book = i,
                    _ => {}
                }
                self.fill_times(e.h24, f);
            }
            Often => {
                let Some(Open::Edit(d)) = &self.open else { return Ok(()) };
                let r = Rule::read(&d.rule, Date::of(d.start)).map(|r| (r.often, r.every)).filter(|_| !d.rule.is_empty());
                let mut v = vec![tick(d.rule.is_empty(), tr("Never"), SetOften(None))];
                for o in [(self::Often::Day, 1), (self::Often::Weekday, 1), (self::Often::Week, 1), (self::Often::Week, 2), (self::Often::Month, 1), (self::Often::Year, 1)] {
                    v.push(tick(r == Some(o), &often_name(Some(Rule::new(o.0, o.1)), "x"), SetOften(Some(o))));
                }
                f.pop_under(e, &Often, v)?;
            }
            Remind => {
                let Some(Open::Edit(d)) = &self.open else { return Ok(()) };
                let v = BELLS.into_iter().map(|m| tick(m == d.remind, &bell_name(m), SetRemind(m))).collect();
                f.pop_under(e, &Remind, v)?;
            }
            Book => {
                let Some(Open::Edit(d)) = &self.open else { return Ok(()) };
                let v = (0..self.books.len()).filter(|&i| !self.books[i].fixed).map(|i| tick(i == d.book, &self.books[i].name, SetBook(i))).collect();
                f.pop_under(e, &Book, v)?;
            }
            Save => {
                let Some(Open::Edit(d)) = &mut self.open else { return Ok(()) };
                if d.wrong {
                    return Ok(());
                }
                if !d.auto || d.title.is_empty() {
                    d.title = f.text(TITLE).trim().into();
                }
                d.place = f.text(PLACE).trim().into();
                // Lines of a note stay as they are when nobody has touched it.
                let note = f.text(NOTE).trim().to_string();
                if note != d.note.replace('\n', " ").trim() {
                    d.note = note;
                }
                let d = d.clone();
                self.settle(e, f, d, false);
            }
            Delete => {
                if let Some(Open::Edit(d)) = &self.open {
                    let d = d.clone();
                    self.settle(e, f, d, true);
                }
            }
            DeleteThis(i) => {
                if let Some(s) = self.seen.get(i).cloned() {
                    let d = self.draft(&s);
                    self.settle(e, f, d, true);
                }
            }
            Double(i) => {
                if let Some(s) = self.seen.get(i).cloned() {
                    let mut d = self.draft(&s);
                    (d.src, d.rule) = (None, String::new());
                    if self.books[d.book].fixed {
                        d.book = 0;
                    }
                    self.edit(e, f, d);
                }
            }
            Scope(s) => {
                if let Some(Open::Ask(d, gone)) = self.open.take() {
                    self.commit(e, f, &d, s, gone);
                }
            }
            Shut => self.shut_panel(e, f),
            Go2(url) => {
                e.later(move || {
                    util::open(&url);
                });
            }
            Account(id) => self.begin_account(f, id),
            Service(i) => {
                if let Some(Open::Account { service, why, .. }) = &mut self.open {
                    (*service, *why) = (i, None);
                    f.go_to(if SERVICES[i].1.is_empty() { SERVER } else { USER });
                }
            }
            SignIn => self.sign_in(e, f),
            Link => {
                f.set(URL, "");
                f.go_to(URL);
                self.open = Some(Open::Link(false));
            }
            AddLink => {
                let url = f.text(URL).trim().replacen("webcal://", "https://", 1);
                let host = url.strip_prefix("https://").and_then(|t| t.split('/').next()).filter(|h| h.contains('.') || h.starts_with("localhost")).map(String::from);
                match host {
                    Some(h) => {
                        let n = self.books.len();
                        agenda::with_books(|v| {
                            if !v.iter().any(|b| b.url == url) {
                                v.push(agenda::link(&url, &h, agenda::next_color(n), ""));
                            }
                        });
                        self.shut_panel(e, f);
                        self.load();
                        self.sync(e, f);
                    }
                    None => self.open = Some(Open::Link(true)),
                }
            }
        }
        Ok(())
    }
    fn typed(&mut self, e: &mut Env, f: &mut Face, id: u16) {
        if id == FIND {
            let s = f.text(FIND).to_string();
            self.search(&s);
            f.rewind();
            return;
        }
        let Some(Open::Edit(d)) = &mut self.open else { return };
        match id {
            TITLE if d.auto => {
                // "Lunch tomorrow 13:00" says everything there is to say.
                let today = Date::of(util::local_now());
                if let Some(q) = quickadd::parse(f.text(TITLE), today) {
                    let day = if q.day == today { self.day } else { q.day };
                    let m = q.minutes.unwrap_or(date::minutes(d.start));
                    (d.start, d.end) = (day.at(m), day.at(m + 60));
                    d.title = q.title;
                    self.fill_times(e.h24, f);
                } else {
                    d.title.clear();
                }
            }
            FROM | TO => {
                d.auto = false;
                let m = time(f.text(id));
                d.wrong = m.is_none();
                let Some(m) = m else { return };
                if id == FROM {
                    let long = d.end - d.start;
                    d.start = Date::of(d.start).at(m);
                    d.end = d.start + long;
                    f.set(TO, &date::clock(date::minutes(d.end), e.h24));
                } else {
                    let mut end = Date::of(d.start.max(d.end - 1)).at(m);
                    if end <= d.start {
                        end += DAY;
                    }
                    // Back to the same day when it fits again.
                    if end - DAY > d.start {
                        end -= DAY;
                    }
                    d.end = end;
                }
            }
            _ => {}
        }
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16) {
        let _ = match id {
            FIND => match self.hits.first().copied() {
                Some(i) => self.act(e, f, Open(i)),
                None => Ok(()),
            },
            SERVER => {
                f.go_to(USER);
                Ok(())
            }
            USER if f.text(PASS).is_empty() => {
                f.go_to(PASS);
                Ok(())
            }
            USER | PASS => self.act(e, f, SignIn),
            URL => self.act(e, f, AddLink),
            NAME => self.act(e, f, Name),
            _ => self.act(e, f, Save),
        };
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        match *ev {
            Ev::Press(b, x, y, twice) => {
                let p = f.s.point(x, y);
                let Some(hit) = self.under(f, p) else { return Ok(false) };
                if b != Button::Left || self.view == View::Month && matches!(hit, Hit::Day(_)) && f.stands(p.0, p.1) {
                    return Ok(false);
                }
                f.no_focus();
                match hit {
                    Hit::Time(t) if twice => {
                        let t = t.div_euclid(1800) * 1800;
                        self.begin(e, f, t, t + 3600, false, false);
                    }
                    Hit::Day(d) if twice => {
                        self.day = d;
                        self.begin(e, f, d.at(9 * 60), d.at(10 * 60), false, true);
                    }
                    _ => {
                        self.down = Some(Down { at: p, hit, to: None });
                        capture(Some(f.h()));
                    }
                }
                Ok(true)
            }
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                if self.down.is_some() {
                    f.pointer = Some(p);
                    f.no_hover(e)?;
                    self.dragged(f, p);
                    return Ok(true);
                }
                if self.hours() && matches!(self.under(f, p), Some(Hit::Event(i, true)) if !self.books[self.seen[i].book].fixed) {
                    f.pointer = Some(p);
                    f.no_hover(e)?;
                    win::cursor(Cursor::High);
                    return Ok(true);
                }
                Ok(false)
            }
            Ev::Release(Button::Left, ..) => {
                let Some(d) = self.down.take() else { return Ok(false) };
                capture(None);
                f.fresh = true;
                match (d.hit, d.to) {
                    (Hit::Event(i, _), None) => self.act(e, f, Open(i))?,
                    (Hit::Event(i, _), Some((a, b))) => {
                        let s = self.seen[i].clone();
                        if self.books[s.book].fixed {
                            f.say(tr("This calendar is read-only"));
                        } else if (a, b) != (s.ev.start, s.ev.end) {
                            let mut n = self.draft(&s);
                            (n.start, n.end) = (a, b);
                            self.settle(e, f, n, false);
                        }
                    }
                    (Hit::Time(_), Some((a, b))) => self.begin(e, f, a, b, false, false),
                    (Hit::Day(_), Some((a, b))) => self.begin(e, f, a, b, true, false),
                    (Hit::Time(t), None) => self.day = Date::of(t),
                    (Hit::Day(t), None) => self.day = t,
                }
                Ok(true)
            }
            Ev::Lost if self.down.take().is_some() => {
                f.fresh = true;
                Ok(true)
            }
            // A turn of the wheel is a month.
            Ev::Wheel(d, x, _) if self.view == View::Month && !self.finding && !f.busy() && f.area().contains(f.s.point(x, 0).0, 1.0) => {
                self.wheel += d;
                if self.wheel.abs() >= 120 {
                    let n = -self.wheel / 120;
                    self.wheel %= 120;
                    self.act(e, f, Go(n.signum()))?;
                }
                Ok(true)
            }
            Ev::Side(d) if !f.busy() && !self.finding => {
                self.wheel += d;
                if self.wheel.abs() >= 240 {
                    let n = self.wheel.signum();
                    self.wheel = 0;
                    self.act(e, f, Go(n))?;
                }
                Ok(true)
            }
            Ev::Active(true) => {
                f.fresh |= self.look_again();
                if self.synced.is_none_or(|t| t.elapsed().as_secs() > 60) {
                    self.sync(e, f);
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        if k == VK_ESCAPE {
            if self.down.take().is_some() {
                capture(None);
                return Ok(true);
            }
            if self.finding {
                self.act(e, f, Find)?;
                return Ok(true);
            }
        }
        if self.open.is_some() {
            return Ok(false);
        }
        let a = match k {
            VK_N if ctrl => New,
            VK_F if ctrl => Find,
            VK_Z if ctrl => Undo,
            VK_R if ctrl => Sync,
            VK_F5 => Sync,
            _ if ctrl || f.focus.is_some() => return Ok(false),
            VK_LEFT => Go(-1),
            VK_RIGHT => Go(1),
            VK_T => Today,
            VK_N => New,
            VK_1 | VK_D => View(self::View::Day),
            VK_2 | VK_W => View(self::View::Week),
            VK_3 | VK_M => View(self::View::Month),
            VK_4 | VK_Y => View(self::View::Year),
            _ => return Ok(false),
        };
        self.act(e, f, a)?;
        Ok(true)
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        if id == MINUTE && f.active {
            f.fresh |= self.hours() && self.down.is_none();
            f.fresh |= self.look_again();
            if self.synced.is_none_or(|t| t.elapsed().as_secs() > 300) {
                self.sync(e, f);
            }
        }
        Ok(())
    }
    fn context(&mut self, _: &mut Env, _: &mut Face, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Open(i)) => {
                let fixed = self.books[self.seen[i].book].fixed;
                let mut v = vec![entry(if fixed { g::INFO } else { g::EDIT }, if fixed { tr("Show") } else { tr("Edit") }, "", Open(i)), entry(g::COPY, tr("Make another like it"), "", Double(i))];
                let ev = &self.seen[i].ev;
                if let Some(l) = grid::link(&ev.place).or(grid::link(&ev.note)) {
                    v.push(entry(g::LINK, tr("Open the link"), "", Go2(l.into())));
                }
                if !fixed {
                    v.push(Entry::Line);
                    v.push(entry(g::DELETE, tr("Delete"), "", DeleteThis(i)));
                }
                v
            }
            Some(Show(i)) => {
                let b = &self.books[i];
                let mut v = vec![entry(g::FOCUS, tr("Show only this one"), "", Only(i)), sub(g::BRUSH, tr("Colour"), COLORS.iter().map(|(c, n)| tick(b.color == *c, tr(n), Color(i, *c))).collect())];
                let a = self.accounts.iter().find(|a| a.id == b.account);
                if a.is_none() {
                    v.push(entry(g::EDIT, tr("Rename"), "", Rename(i)));
                }
                if i > 0 {
                    v.push(Entry::Line);
                    match a {
                        Some(a) => v.push(entry(g::SIGN_OUT, &tr("Sign out of {}").replace("{}", &a.name), "", SignOut(a.id.clone()))),
                        None if b.account == agenda::BAR => {}
                        None => v.push(entry(g::DELETE, tr("Remove"), "", Remove(i))),
                    }
                }
                v
            }
            None => {
                let mut v = vec![entry(g::ADD, tr("New event"), "Ctrl+N", New), entry(g::CALENDAR, tr("Today"), "T", Today)];
                if !self.undo.is_empty() {
                    v.push(entry(g::UNDO, tr("Undo"), "Ctrl+Z", Undo));
                }
                v.push(entry(g::REFRESH, tr("Ask the servers now"), "F5", Sync));
                v
            }
            _ => vec![],
        }
    }
}

//! The clock: what time it is elsewhere, alarms, timers and a stopwatch.
use super::kit::{entry, tick, Entry};
use super::room::{tell, Body, Face};
use super::sheet::{Look, Row, Sheet};
use super::{Env, Which};
use crate::ui::g;
use rancor_compose::{Align, Layer, Painter};
use rancor_core::clock::{fine, time, Alarm, Clocks, Timer, DAY};
use rancor_core::color::Color;
use rancor_core::date::{self, Date};
use rancor_core::i18n::{capital, long_date, tr, weekday, weekday_short};
use rancor_core::{quickadd, rect, store, Rect};
use rancor_platform::{alarm, util, zone};
use std::path::PathBuf;
use std::time::Instant;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows_numerics::Vector3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    World,
    Alarms,
    Timers,
    Watch,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Tab(Tab),
    Add,
    Edit(u32),
    Switch(u32),
    Day(usize),
    Sound,
    Pick(usize),
    Keep,
    Drop(u32),
    Shut,
    Unplace(usize),
    Forget(usize),
    Start(i64),
    Toggle(u32),
    Reset(u32),
    Watch,
    Lap,
    Later,
    Enough,
}
use Act::*;

const PLACE: u16 = 1;
const AT: u16 = 2;
const NAME: u16 = 3;
const LONG: u16 = 4;
const EVERY: usize = 1;

enum Open {
    /// A place is looked for.
    Place,
    Alarm(Alarm, bool),
    /// This rings: what it is, and when.
    Ringing(u32, String, String, bool),
}

pub struct Clock {
    all: Clocks,
    tab: Tab,
    open: Option<Open>,
    /// The digits that change all the time have a layer of their own.
    paper: Layer,
    begun: Instant,
    begun_at: i64,
    wrong: bool,
    painted: i64,
}

fn file() -> PathBuf {
    util::data_dir().join("clock.json")
}
fn now() -> i64 {
    util::local_now()
}
fn clean_time(m: i64, h24: bool) -> String {
    date::clock(m, h24)
}

impl Clock {
    /// Thousandths that never jump, also when the clock of the computer is set.
    fn ms(&self) -> i64 {
        self.begun_at + self.begun.elapsed().as_millis() as i64
    }
    fn digits(&self, p: &Painter, mut x: f32, y: f32, ink: Color) {
        // Each digit has its own place, so that the row does not tremble.
        for c in fine(self.all.watch.at(self.ms())).chars() {
            let mut b = [0; 4];
            p.text(c.encode_utf8(&mut b), rect(x - 10.0, y, cell(c) + 20.0, 100.0), super::kit::style(76.0, 200, ink, Align::Center));
            x += cell(c);
        }
    }
    fn save(&self) {
        let _ = store::save(&file(), &self.all);
    }
    /// Tell Windows when to wake us for this one. On a thread, as it takes a moment.
    fn plan(&self, e: &Env, h: isize, id: u32) {
        let t = now();
        let alarm = self.all.alarms.iter().find(|a| a.id == id).and_then(|a| Some((a.next(t)?, a.days)));
        let due = alarm.or_else(|| self.all.timers.iter().find(|x| x.id == id).and_then(|x| Some((x.ends?, 0))));
        let link = e.link.clone();
        util::thread("alarm", move || match due {
            Some((at, days)) => {
                if !alarm::set(id, at, days) {
                    tell::<Clock>(&link, h, |_, _, f| f.say(tr("Windows does not take the alarm. It rings only while this window is open")));
                }
            }
            None => alarm::forget(id),
        });
    }
    /// Look again when something is due, or when the minute changes; faster while a stopwatch can be seen.
    fn wind(&self, f: &Face<Act>) {
        let t = now();
        let running = self.all.timers.iter().any(|x| x.ends.is_some());
        let ms = match self.tab {
            Tab::Watch if self.all.watch.since.is_some() && f.active => 33,
            _ if running => 200,
            Tab::World => 1000,
            _ => ((60 - t.rem_euclid(60)) as u32 * 1000).min(20_000),
        };
        f.timer(EVERY, Some(ms));
    }
    fn ring(&mut self, f: &mut Face<Act>, id: u32) {
        if matches!(self.open, Some(Open::Ringing(i, ..)) if i == id) {
            return;
        }
        let t = now();
        let (name, sub, sound, timer) = if let Some(a) = self.all.alarms.iter().find(|a| a.id == id && a.on) {
            (if a.name.is_empty() { tr("Alarm").to_string() } else { a.name.clone() }, clean_time(date::minutes(t), util::system_look().h24), a.sound, false)
        } else if let Some(x) = self.all.timers.iter().find(|x| x.id == id && x.ends.is_some()) {
            (if x.name.is_empty() { tr("Timer").to_string() } else { x.name.clone() }, tr("{}, time is up").replace("{}", &date::exact(x.secs)), 4, true)
        } else {
            // It has rung already, or is gone.
            return;
        };
        let sounds = alarm::sounds();
        alarm::play(sounds.get(sound).or(sounds.first()).map(|s| s.as_str()), true);
        self.open = Some(Open::Ringing(id, name, sub, timer));
        // Nobody hears it for ever.
        f.timer(3, Some(600_000));
        f.fresh = true;
        f.s.show();
    }
    fn hush(&mut self, e: &Env, f: &mut Face<Act>, later: bool) {
        let Some(Open::Ringing(id, name, _, _)) = self.open.take() else { return };
        alarm::play(None, false);
        f.timer(3, None);
        self.all.rung(id);
        if later {
            let new = self.all.free_id();
            self.all.timers.push(Timer { id: new, name, secs: 540, ends: Some(now() + 540), left: 540 });
            self.plan(e, f.h(), new);
        }
        self.plan(e, f.h(), id);
        self.save();
        f.fresh = true;
        self.wind(f);
    }
    fn begin_edit(&mut self, f: &mut Face<Act>, a: Alarm, new: bool) {
        f.set(AT, &clean_time(a.at, util::system_look().h24));
        f.set(NAME, &a.name);
        f.go_to(AT);
        self.wrong = false;
        self.open = Some(Open::Alarm(a, new));
    }
    fn start(&mut self, e: &Env, f: &mut Face<Act>, secs: i64) {
        // The same length again is the same timer.
        let t = now();
        let id = match self.all.timers.iter_mut().find(|x| x.secs == secs && x.ends.is_none()) {
            Some(x) => {
                x.reset();
                x.toggle(t);
                x.id
            }
            None => {
                let id = self.all.free_id();
                self.all.timers.insert(0, Timer { id, name: String::new(), secs, ends: Some(t + secs), left: secs });
                id
            }
        };
        self.plan(e, f.h(), id);
        self.save();
        self.wind(f);
    }
    fn when(&self, a: &Alarm, h24: bool) -> String {
        let t = now();
        match a.next(t) {
            Some(n) if n - t < DAY => tr("In {}").replace("{}", &date::span(n - t)),
            Some(n) => capital(weekday(Date::of(n).weekday())),
            None => {
                let _ = h24;
                tr("Off").into()
            }
        }
    }
}
fn cell(c: char) -> f32 {
    if c.is_ascii_digit() {
        42.0
    } else {
        20.0
    }
}
fn days(a: &Alarm) -> String {
    match a.days {
        0 => tr("Once").into(),
        0b1111111 => tr("Every day").into(),
        0b0011111 => tr("Weekdays").into(),
        0b1100000 => tr("Weekends").into(),
        _ => (0..7).filter(|d| a.rings_on(*d)).map(weekday_short).collect::<Vec<_>>().join(" "),
    }
}
/// A small clock with hands.
fn face(t: &mut Sheet<Act>, r: Rect, minutes: i64, day: bool) {
    let c = t.c;
    t.draw(r, move |p| {
        let (x, y, q) = (r.cx(), r.cy(), r.w / 2.0);
        let (bg, ink) = if day { (Color::WHITE, rancor_core::color::rgb(0x1c1c20)) } else { (rancor_core::color::rgb(0x2a2a31), Color::WHITE) };
        p.circle(x, y, q, bg);
        p.oval(r.inset(0.5, 0.5), 1.0, if c.dark { Color::WHITE.alpha(0.10) } else { Color::BLACK.alpha(0.10) });
        for i in 0..12 {
            let (s, k) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            let a = if i % 3 == 0 { 0.78 } else { 0.85 };
            p.line((x + s * q * a, y - k * q * a), (x + s * q * 0.90, y - k * q * 0.90), 1.2, ink.alpha(if i % 3 == 0 { 0.7 } else { 0.3 }));
        }
        let hand = |turn: f32, len: f32, w: f32| {
            let (s, k) = (turn * std::f32::consts::TAU).sin_cos();
            p.pen(&[(x, y), (x + s * q * len, y - k * q * len)], w, ink);
        };
        hand(minutes as f32 / 720.0, 0.48, 3.0);
        hand((minutes % 60) as f32 / 60.0, 0.70, 2.2);
        p.circle(x, y, 2.6, c.accent);
    });
}

impl Body for Clock {
    type Act = Act;
    const WHICH: Which = Which::Clock;
    const SIZE: (f32, f32) = (820.0, 600.0);
    fn new(e: &mut Env, f: &mut Face<Act>, what: &str) -> Result<Self> {
        let all: Clocks = store::load(&file());
        let mut c = Clock { all, tab: Tab::Alarms, open: None, paper: e.gfx.layer()?, begun: Instant::now(), begun_at: util::now() * 1000, wrong: false, painted: -1 };
        c.open(e, f, what);
        c.wind(f);
        Ok(c)
    }
    fn open(&mut self, _: &mut Env, f: &mut Face<Act>, what: &str) {
        if let Some(id) = what.strip_prefix("ring:").and_then(|s| s.parse().ok()) {
            self.ring(f, id);
        } else {
            self.tab = match what {
                "world" => Tab::World,
                "timers" => Tab::Timers,
                "stopwatch" => Tab::Watch,
                "alarms" => Tab::Alarms,
                _ => self.tab,
            };
        }
    }
    fn title(&self) -> String {
        match self.tab {
            Tab::World => tr("World clock"),
            Tab::Alarms => tr("Alarms"),
            Tab::Timers => tr("Timers"),
            Tab::Watch => tr("Stopwatch"),
        }
        .into()
    }
    fn side(&self, _: &Env) -> Vec<Row<Act>> {
        let on = self.all.alarms.iter().filter(|a| a.on).count();
        let run = self.all.timers.iter().filter(|t| t.ends.is_some()).count();
        let n = |n: usize| if n > 0 { n.to_string() } else { String::new() };
        vec![
            Row::go(g::GLOBE, tr("World clock"), self.tab == Tab::World, Tab(self::Tab::World)),
            Row::go(g::BELL, tr("Alarms"), self.tab == Tab::Alarms, Tab(self::Tab::Alarms)).note(n(on)),
            Row::go(g::TIMER, tr("Timers"), self.tab == Tab::Timers, Tab(self::Tab::Timers)).note(n(run)),
            Row::go(g::CLOCK, tr("Stopwatch"), self.tab == Tab::Watch, Tab(self::Tab::Watch)),
        ]
    }
    fn bar(&self, _: &Env, t: &mut Sheet<Act>) {
        if matches!(self.tab, Tab::World | Tab::Alarms) {
            t.tools(t.area.right(), 28.0, vec![(g::ADD, if self.tab == Tab::World { tr("Add a place") } else { tr("Add an alarm") }, true, false, Add)]);
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet<Act>) {
        let c = t.c;
        let (here, h24) = (now(), t.h24);
        let col = t.column(640.0);
        let mut y = 12.0;
        match self.tab {
            Tab::World => {
                let m = date::minutes(here);
                t.text(&clean_time(m, h24), rect(col.x, y, col.w, 76.0), 64.0, 300, c.text);
                let d = Date::of(here);
                t.text(&capital(&long_date(d)), rect(col.x + 4.0, y + 76.0, col.w, 22.0), 14.0, 400, c.dim);
                y += 118.0;
                let utc = util::now();
                let n = ((col.w + 12.0) / 300.0).floor().max(1.0);
                let w = (col.w - (n - 1.0) * 12.0) / n;
                for (i, z) in self.all.places.iter().enumerate() {
                    let Some(there) = zone::local(z, utc) else { continue };
                    let r = rect(col.x + (i as f32 % n) * (w + 12.0), y + (i as f32 / n).floor() * 96.0, w, 84.0);
                    t.card(r);
                    let m = date::minutes(there);
                    face(t, rect(r.x + 14.0, r.y + 14.0, 56.0, 56.0), m, (360..1140).contains(&m));
                    t.text(&zone::city(z), rect(r.x + 84.0, r.y + 14.0, r.w - 190.0, 22.0), 14.5, 600, c.text);
                    let off = (there - here) as f64 / 3600.0;
                    let day = match Date::of(there).days() - Date::of(here).days() {
                        0 => tr("Today"),
                        1 => tr("Tomorrow"),
                        _ => tr("Yesterday"),
                    };
                    let off = if off.abs() < 0.01 {
                        tr("same time").to_string()
                    } else {
                        format!("{}{} h", if off > 0.0 { "+" } else { "−" }, rancor_core::calc::show((off.abs() * 100.0).round() / 100.0))
                    };
                    t.text(&format!("{day}, {off}"), rect(r.x + 84.0, r.y + 37.0, r.w - 100.0, 18.0), 12.0, 400, c.dim);
                    t.right(&clean_time(m, h24), rect(r.right() - 130.0, r.y + 12.0, 114.0, 28.0), 22.0, 400, c.text);
                    t.place(r, &zone::city(z), 14.0, Unplace(i));
                }
                if self.all.places.is_empty() {
                    t.y = 0.0;
                    t.area.y += 90.0;
                    t.empty(g::GLOBE, tr("No other places yet"), tr("Add a city and see at once whether it is a good time to call there"));
                }
            }
            Tab::Alarms => {
                if self.all.alarms.is_empty() {
                    t.empty(g::BELL, tr("No alarms"), tr("They also ring when this window is closed, and wake the computer from sleep if Windows allows it"));
                    let r = rect(t.area.cx() - 80.0, t.y + 8.0, 160.0, 32.0);
                    t.button(r, Some(g::ADD), tr("Add an alarm"), Look::Strong, Add);
                    return;
                }
                let mut v: Vec<&Alarm> = self.all.alarms.iter().collect();
                v.sort_by_key(|a| a.at);
                for a in v {
                    let r = rect(col.x, y, col.w, 82.0);
                    t.card(r);
                    let ink = if a.on { c.text } else { c.faint };
                    let s = clean_time(a.at, h24);
                    t.text(&s, rect(r.x + 18.0, r.y + 10.0, 190.0, 44.0), 34.0, 300, ink);
                    let name = if a.name.is_empty() { days(a) } else { format!("{} · {}", a.name, days(a)) };
                    t.text(&name, rect(r.x + 20.0, r.y + 54.0, r.w - 230.0, 18.0), 12.5, 400, if a.on { c.dim } else { c.faint });
                    t.right(&self.when(a, h24), rect(r.right() - 220.0, r.y, 140.0, r.h), 12.5, 400, c.dim);
                    t.place(r, &format!("{s} {name}"), 14.0, Edit(a.id));
                    t.toggle(rect(r.right() - 64.0, r.y + 28.0, 46.0, 26.0), &s, a.on, Switch(a.id));
                    y += 92.0;
                }
                t.reach(y);
            }
            Tab::Timers => {
                t.field(rect(col.x, y, col.w - 104.0, 34.0), LONG, tr("How long? 10, 1:30, 2 h 15 min"), Some(g::TIMER), 13.5);
                t.button(rect(col.right() - 94.0, y + 1.0, 94.0, 32.0), None, tr("Start"), Look::Strong, Start(0));
                y += 48.0;
                let all = [60, 180, 300, 600, 900, 1500, 2700, 3600];
                let w = (col.w + 8.0) / all.len() as f32;
                for (i, s) in all.into_iter().enumerate() {
                    let r = rect(col.x + i as f32 * w, y, w - 8.0, 30.0);
                    t.button(r, None, &if s < 3600 { format!("{} min", s / 60) } else { format!("{} h", s / 3600) }, Look::Plain, Start(s));
                }
                y += 48.0;
                for x in &self.all.timers {
                    let r = rect(col.x, y, col.w, 86.0);
                    t.card(r);
                    let left = x.left(here);
                    let (cx, cy) = (r.x + 45.0, r.cy());
                    let part = left as f32 / x.secs.max(1) as f32;
                    let run = x.ends.is_some();
                    t.draw(rect(cx - 30.0, cy - 30.0, 60.0, 60.0), move |p| p.ring(cx, cy, 27.0, 5.0, part, if run { c.accent } else { c.dim }, c.track));
                    t.text(&date::countdown(left), rect(r.x + 90.0, r.y + 14.0, 240.0, 38.0), 29.0, 300, c.text);
                    let sub = match x.ends {
                        Some(e) => tr("Until {}").replace("{}", &clean_time(date::minutes(e), h24)),
                        None => date::exact(x.secs),
                    };
                    let sub = if x.name.is_empty() { sub } else { format!("{} · {sub}", x.name) };
                    t.text(&sub, rect(r.x + 91.0, r.y + 53.0, 300.0, 18.0), 12.5, 400, c.dim);
                    let b = |i: f32| rect(r.right() - 16.0 - 40.0 * i, r.cy() - 17.0, 34.0, 34.0);
                    t.button(b(1.0), Some(g::DELETE), "", Look::Quiet, Drop(x.id));
                    t.button(b(2.0), Some(g::RESTART), "", Look::Quiet, Reset(x.id));
                    t.button(b(3.0).offset(-4.0, 0.0), Some(if run { g::PAUSE } else { g::PLAY }), "", if run { Look::Plain } else { Look::Strong }, Toggle(x.id));
                    y += 96.0;
                }
                t.reach(y);
            }
            Tab::Watch => {
                let run = self.all.watch.since.is_some();
                let cx = t.area.cx();
                // The digits stand here; they are painted by themselves.
                let y = 136.0;
                let zero = self.all.watch == Default::default();
                t.button(rect(cx - 134.0, y, 128.0, 38.0), None, if run || zero { tr("Lap") } else { tr("Reset") }, Look::Plain, Lap);
                t.button(rect(cx + 6.0, y, 128.0, 38.0), None, if run { tr("Stop") } else { tr("Start") }, if run { Look::Bad } else { Look::Strong }, Watch);
                let (best, worst) = self.all.watch.ends().unwrap_or((0, 0));
                let mut y = y + 58.0;
                let col = t.column(420.0);
                for (n, ms) in self.all.watch.each() {
                    let ink = if n == best {
                        c.good.mix(c.text, if c.dark { 0.1 } else { 0.45 })
                    } else if n == worst {
                        c.bad.mix(c.text, if c.dark { 0.1 } else { 0.25 })
                    } else {
                        c.text
                    };
                    t.text(&tr("Lap {}").replace("{}", &n.to_string()), rect(col.x, y, 160.0, 34.0), 14.0, 400, ink);
                    t.right(&fine(ms), rect(col.x + 120.0, y, 130.0, 34.0), 14.0, 400, ink);
                    t.right(&fine(self.all.watch.laps[n - 1]), rect(col.right() - 150.0, y, 150.0, 34.0), 14.0, 400, c.dim);
                    t.line(col.x, y + 34.0, col.w);
                    y += 35.0;
                }
                t.reach(y);
            }
        }
    }
    fn panel(&self, _: &Env) -> Option<f32> {
        self.open.as_ref().map(|o| match o {
            Open::Place => 340.0,
            Open::Alarm(..) => 380.0,
            Open::Ringing(..) => 320.0,
        })
    }
    fn in_panel(&self, _: &Env, t: &mut Sheet<Act>) {
        let (c, a) = (t.c, t.area);
        let (x, w) = (a.x + 22.0, a.w - 44.0);
        let mut y = a.y + 20.0;
        match self.open.as_ref().unwrap() {
            Open::Place => {
                t.text(tr("Add a place"), rect(x, y, w, 22.0), 16.0, 650, c.text);
                y += 36.0;
                t.field(rect(x, y, w, 34.0), PLACE, tr("City"), Some(g::GLOBE), 13.5);
                y += 44.0;
                let s = t.typed(PLACE);
                let found = zone::find(s).map(|z| (zone::city(&z), zone::local(&z, util::now())));
                let text = match &found {
                    Some((n, Some(at))) => format!("{n}, {}", clean_time(date::minutes(*at), t.h24)),
                    _ if s.trim().is_empty() => tr("A large city near it will do").into(),
                    _ => tr("Not known here. Try a larger city in the same time zone").into(),
                };
                y += t.para(&text, (x + 2.0, y), w, 12.5, 400, c.dim) + 18.0;
                t.button(rect(x + w - 200.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
                t.button(rect(x + w - 96.0, y, 96.0, 32.0), None, tr("Add"), Look::Strong, Keep);
                t.reach(y + 32.0 + 20.0);
            }
            Open::Alarm(al, new) => {
                t.text(if *new { tr("New alarm") } else { tr("Alarm") }, rect(x, y, w, 22.0), 16.0, 650, c.text);
                y += 38.0;
                t.field(rect(x, y, 150.0, 56.0), AT, "7:00", None, 32.0);
                if self.wrong {
                    t.para(tr("Like 7:30 or 19:05"), (x + 166.0, y + 18.0), w - 170.0, 12.5, 400, c.bad);
                }
                y += 72.0;
                let cell = w / 7.0;
                for d in 0..7 {
                    let r = rect(x + d as f32 * cell, y, cell, 34.0).center(34.0, 34.0);
                    let on = al.rings_on(d);
                    t.fill(r, 17.0, if on { c.accent } else { c.track });
                    let s: String = capital(weekday(d)).chars().take(2).collect();
                    t.center(&s, r, 12.0, 600, if on { c.on_accent } else { c.text });
                    t.place(r, weekday(d), 17.0, Day(d)).kind = super::sheet::Kind::Switch(on);
                }
                y += 42.0;
                t.text(&days(al), rect(x + 2.0, y, w, 18.0), 12.5, 400, c.dim);
                y += 30.0;
                t.field(rect(x, y, w, 34.0), NAME, tr("What for?"), Some(g::EDIT), 13.5);
                y += 44.0;
                t.button(rect(x, y, w, 32.0), Some(g::MUSIC), &tr("Sound {}").replace("{}", &(al.sound + 1).to_string()), Look::Plain, Sound);
                y += 52.0;
                if !new {
                    t.button(rect(x, y, 90.0, 32.0), None, tr("Delete"), Look::Bad, Drop(al.id));
                }
                t.button(rect(x + w - 200.0, y, 96.0, 32.0), None, tr("Cancel"), Look::Plain, Shut);
                t.button(rect(x + w - 96.0, y, 96.0, 32.0), None, tr("Save"), Look::Strong, Keep);
                t.reach(y + 32.0 + 20.0);
            }
            Open::Ringing(_, name, sub, timer) => {
                t.icon(if *timer { g::TIMER } else { g::BELL }, rect(x, y + 8.0, w, 48.0), 40.0, c.accent);
                t.center(name, rect(x, y + 70.0, w, 30.0), 21.0, 650, c.text);
                t.center(sub, rect(x, y + 100.0, w, 22.0), 14.0, 400, c.dim);
                y += 144.0;
                let half = (w - 10.0) / 2.0;
                t.button(rect(x, y, half, 38.0), None, tr("In 9 minutes"), Look::Plain, Later);
                t.button(rect(x + half + 10.0, y, half, 38.0), None, tr("Stop"), Look::Strong, Enough);
                t.reach(y + 38.0 + 22.0);
            }
        }
    }
    fn shut_panel(&mut self, e: &mut Env, f: &mut Face<Act>) {
        if matches!(self.open, Some(Open::Ringing(..))) {
            return self.hush(e, f, false);
        }
        self.open = None;
        alarm::play(None, false);
        f.no_focus();
    }
    fn act(&mut self, e: &mut Env, f: &mut Face<Act>, a: Act) -> Result<()> {
        let t = now();
        match a {
            Tab(tab) => {
                self.tab = tab;
                f.rewind();
            }
            Add if self.tab == self::Tab::World => {
                self.open = Some(Open::Place);
                f.set(PLACE, "");
                f.go_to(PLACE);
            }
            Add => {
                let next = (date::minutes(t) / 60 + 1) * 60 % 1440;
                let new = Alarm { id: self.all.free_id(), at: next, ..Default::default() };
                self.begin_edit(f, new, true);
            }
            Edit(id) => {
                if let Some(a) = self.all.alarms.iter().find(|a| a.id == id).cloned() {
                    self.begin_edit(f, a, false);
                }
            }
            Switch(id) => {
                if let Some(a) = self.all.alarms.iter_mut().find(|a| a.id == id) {
                    a.on ^= true;
                }
                self.save();
                self.plan(e, f.h(), id);
            }
            Day(d) => {
                if let Some(Open::Alarm(a, _)) = &mut self.open {
                    a.days ^= 1 << d;
                }
            }
            Sound => {
                if let Some(Open::Alarm(a, _)) = &self.open {
                    let v = (0..alarm::sounds().len()).map(|i| tick(a.sound == i, &tr("Sound {}").replace("{}", &(i + 1).to_string()), Pick(i))).collect();
                    f.pop_under(e, &Sound, v)?;
                }
            }
            Pick(i) => {
                if let Some(Open::Alarm(a, _)) = &mut self.open {
                    a.sound = i;
                    alarm::play(alarm::sounds().get(i).map(|s| s.as_str()), false);
                }
            }
            Keep => match self.open.take() {
                Some(Open::Place) => match zone::find(f.text(PLACE)) {
                    Some(z) => {
                        if !self.all.places.contains(&z) {
                            self.all.places.push(z);
                            self.save();
                        }
                        f.no_focus();
                    }
                    None => self.open = Some(Open::Place),
                },
                Some(Open::Alarm(mut a, new)) => {
                    let Some(at) = time(f.text(AT)) else {
                        self.wrong = true;
                        self.open = Some(Open::Alarm(a, new));
                        return Ok(());
                    };
                    (a.at, a.name, a.on) = (at, f.text(NAME).trim().into(), true);
                    let id = a.id;
                    match self.all.alarms.iter_mut().find(|x| x.id == id) {
                        Some(x) => *x = a,
                        None => self.all.alarms.push(a),
                    }
                    alarm::play(None, false);
                    self.save();
                    self.plan(e, f.h(), id);
                    f.no_focus();
                }
                o => self.open = o,
            },
            Drop(id) => {
                self.all.alarms.retain(|a| a.id != id);
                self.all.timers.retain(|x| x.id != id);
                self.open = None;
                alarm::play(None, false);
                self.save();
                util::thread("alarm", move || alarm::forget(id));
                f.no_focus();
            }
            Shut => self.shut_panel(e, f),
            Unplace(i) => {
                let at = f.pointer.unwrap_or((300.0, 200.0));
                if i < self.all.places.len() {
                    f.pop(e, at, false, vec![entry(g::DELETE, tr("Remove"), "", Forget(i))])?;
                }
            }
            Forget(i) => {
                if i < self.all.places.len() {
                    self.all.places.remove(i);
                    self.save();
                }
            }
            Start(0) => self.entered(e, f, LONG),
            Start(s) => self.start(e, f, s),
            Toggle(id) => {
                if let Some(x) = self.all.timers.iter_mut().find(|x| x.id == id) {
                    x.toggle(t);
                }
                self.save();
                self.plan(e, f.h(), id);
            }
            Reset(id) => {
                if let Some(x) = self.all.timers.iter_mut().find(|x| x.id == id) {
                    x.reset();
                }
                self.save();
                self.plan(e, f.h(), id);
            }
            Watch => {
                let ms = self.ms();
                self.all.watch.toggle(ms);
                self.save();
            }
            Lap => {
                let ms = self.ms();
                if self.all.watch.since.is_some() {
                    self.all.watch.lap(ms);
                } else {
                    self.all.watch = Default::default();
                }
                self.save();
            }
            Later => self.hush(e, f, true),
            Enough => self.hush(e, f, false),
        }
        self.wind(f);
        Ok(())
    }
    fn context(&mut self, _: &mut Env, _: &mut Face<Act>, on: Option<Act>) -> Vec<Entry<Act>> {
        match on {
            Some(Edit(id)) => vec![entry(g::EDIT, tr("Edit"), "", Edit(id)), entry(g::DELETE, tr("Delete"), "", Drop(id))],
            Some(Unplace(i)) => vec![entry(g::DELETE, tr("Remove"), "", Forget(i))],
            _ => vec![],
        }
    }
    fn typed(&mut self, _: &mut Env, _: &mut Face<Act>, _: u16) {
        self.wrong = false;
    }
    fn entered(&mut self, e: &mut Env, f: &mut Face<Act>, id: u16) {
        if id == LONG {
            let s = f.text(LONG).trim().to_string();
            let secs = match s.parse::<i64>() {
                Ok(n) => Some(n * 60),
                Err(_) => match s.split_once(':').map(|(a, b)| (a.parse::<i64>(), b.parse::<i64>())) {
                    Some((Ok(m), Ok(s))) => Some(m * 60 + s),
                    _ => quickadd::duration(&s),
                },
            };
            match secs.filter(|s| (1..=DAY * 7).contains(s)) {
                Some(s) => {
                    f.set(LONG, "");
                    self.start(e, f, s);
                }
                None => f.say(tr("How long? For example 10, 1:30 or 2 h 15 min")),
            }
        } else {
            let _ = self.act(e, f, Keep);
        }
    }
    fn key(&mut self, e: &mut Env, f: &mut Face<Act>, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        if let Some(Open::Ringing(..)) = self.open {
            if matches!(k, VK_RETURN | VK_SPACE) {
                self.hush(e, f, false);
            }
            return Ok(true);
        }
        match k {
            VK_N if ctrl => self.act(e, f, Add)?,
            VK_SPACE if self.tab == self::Tab::Watch => self.act(e, f, Watch)?,
            VK_L if self.tab == self::Tab::Watch => self.act(e, f, Lap)?,
            VK_1 | VK_2 | VK_3 | VK_4 if ctrl => {
                let v = [self::Tab::World, self::Tab::Alarms, self::Tab::Timers, self::Tab::Watch];
                self.act(e, f, Tab(v[(k.0 - VK_1.0) as usize]))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face<Act>, id: usize) -> Result<()> {
        if id == 3 {
            self.hush(e, f, false);
            return Ok(());
        }
        let t = now();
        if self.tab != self::Tab::Watch || self.painted != t {
            f.fresh |= self.painted != t && (self.tab != self::Tab::Watch && (self.tab == self::Tab::Timers || t % 60 == 0 || self.painted < 0) || t - self.painted > 60);
        }
        self.painted = t;
        // Somebody has to notice while the window is open; Windows itself is a second or two late.
        let due = self.all.timers.iter().find(|x| x.ends.is_some_and(|e| e <= t)).map(|x| x.id);
        let due = due.or_else(|| self.all.alarms.iter().find(|a| a.on && a.next(t - 1).is_some_and(|n| n <= t)).map(|a| a.id));
        if let Some(id) = due.filter(|_| !matches!(self.open, Some(Open::Ringing(..)))) {
            self.ring(f, id);
        }
        self.wind(f);
        Ok(())
    }
    fn dress(&mut self, _: &Env, f: &mut Face<Act>) -> Result<()> {
        super::kit::above(&f.over, &self.paper.visual)
    }
    fn paint(&mut self, e: &mut Env, f: &mut Face<Act>) -> Result<()> {
        let on = self.tab == self::Tab::Watch;
        self.paper.visual.SetIsVisible(on)?;
        if on {
            let a = f.area();
            let w: f32 = fine(self.all.watch.at(self.ms())).chars().map(cell).sum();
            let r = rect(((a.w - w) / 2.0).max(0.0), 0.0, w, 100.0);
            let k = f.s.scale;
            self.paper.visual.SetOffset(Vector3 { X: ((a.x + r.x) * k).round(), Y: ((super::room::TOP + 18.0 - f.scroll.y()) * k).round(), Z: 0.0 })?;
            self.paper.paint(w, 100.0, k, |p| {
                self.digits(p, 0.0, 0.0, e.pal.text);
            })?;
        }
        Ok(())
    }
    fn portrait(&mut self, e: &Env, f: &Face<Act>, p: &mut Painter) {
        if self.tab == self::Tab::Watch {
            let a = f.area();
            self.digits(p, a.x + (a.w - (6.0 * 42.0 + 40.0)) / 2.0, super::room::TOP + 18.0, e.pal.text);
        }
    }
    fn shut(&mut self, e: &mut Env, f: &mut Face<Act>) -> bool {
        self.hush(e, f, false);
        alarm::play(None, false);
        true
    }
}

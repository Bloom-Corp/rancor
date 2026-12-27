//! The calculator: ordinary sums, science, whole numbers for programmers, and units.
use super::kit::{entry, sub, tick, Entry};
use super::room::{tell, Body, Face};
use super::sheet::{Kind as Sort, Look, Sheet};
use super::{Env, Which};
use crate::ui::g;
use crate::win::held;
use rancor_core::bits::{self, Base};
use rancor_core::calc::{grouped, local, show, work};
use rancor_core::color::Color;
use rancor_core::config::Config;
use rancor_core::convert::{between, Kind, Rates};
use rancor_core::i18n::tr;
use rancor_core::{rect, store, Rect};
use rancor_platform::clipboard::{self, Clip};
use rancor_platform::util;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Basic,
    Science,
    Bits,
    Units,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Mode(Mode),
    Key(&'static str),
    Degrees,
    Base(Base),
    Wide(u32),
    Signed,
    /// One bit of the number is turned over.
    Bit(u32),
    Past,
    Again(usize),
    Forget,
    Copy,
    Kinds,
    Sort(usize),
    /// The unit above, or the one below.
    Unit(bool),
    To(bool, String),
    Swap,
}
use Act::*;

const MONEY: usize = Kind::ALL.len();
const BASIC: &[&[&str]] = &[&["AC", "()", "%", "÷"], &["7", "8", "9", "×"], &["4", "5", "6", "−"], &["1", "2", "3", "+"], &["0", ".", "⌫", "="]];
const SCIENCE: &[&[&str]] = &[&["sin", "cos", "tan", "ln", "log"], &["asin", "acos", "atan", "√", "∛"], &["x²", "xʸ", "x!", "1/x", "EE"], &["π", "e", "|x|", "(", ")"]];
const BITS: &[&[&str]] = &[
    &["AND", "OR", "XOR", "NOT", "AC"],
    &["A", "<<", ">>", "mod", "⌫"],
    &["B", "(", ")", "±", "÷"],
    &["C", "7", "8", "9", "×"],
    &["D", "4", "5", "6", "−"],
    &["E", "1", "2", "3", "+"],
    &["F", "0", "00", "="],
];
const PAD: &[&[&str]] = &[&["7", "8", "9", "⌫"], &["4", "5", "6", "AC"], &["1", "2", "3", "−"], &["0", ".", "⇅"]];

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    mode: Mode,
    degrees: bool,
    past: Vec<(String, String)>,
    base: u8,
    bits: u32,
    signed: bool,
    kind: usize,
    units: (String, String),
}
impl Default for Kept {
    fn default() -> Self {
        Kept { mode: Mode::Basic, degrees: true, past: vec![], base: 1, bits: 64, signed: true, kind: 0, units: ("km".into(), "mi".into()) }
    }
}
pub struct Sums {
    k: Kept,
    typed: String,
    /// The sum that `typed` is the answer to.
    was: Option<String>,
    wrong: bool,
    /// The key that is pressed on the keyboard.
    lit: Option<&'static str>,
    rates: Option<Rates>,
    may_ask: bool,
}

fn file() -> PathBuf {
    util::data_dir().join("sums.json")
}
fn kind_name(i: usize) -> &'static str {
    // These have another name in Polish than the sound, the plug and the part of a screen.
    if rancor_core::i18n::polish() {
        match Kind::ALL.get(i) {
            Some(Kind::Volume) => return "Objętość",
            Some(Kind::Area) => return "Powierzchnia",
            Some(Kind::Power) => return "Moc",
            _ => {}
        }
    }
    match Kind::ALL.get(i) {
        Some(Kind::Length) => tr("Length"),
        Some(Kind::Mass) => tr("Weight"),
        Some(Kind::Heat) => tr("Temperature"),
        Some(Kind::Volume) => tr("Volume"),
        Some(Kind::Area) => tr("Area"),
        Some(Kind::Speed) => tr("Speed"),
        Some(Kind::Time) => tr("Time"),
        Some(Kind::Data) => tr("Data"),
        Some(Kind::Power) => tr("Power"),
        Some(Kind::Energy) => tr("Energy"),
        Some(Kind::Pressure) => tr("Pressure"),
        Some(Kind::Angle) => tr("Angle"),
        None => tr("Money"),
    }
}
/// `sin(2` is meant to be `sin(2)`.
fn closed(s: &str) -> String {
    let open = s.matches('(').count().saturating_sub(s.matches(')').count());
    format!("{s}{}", ")".repeat(open))
}
/// The number at the end, with spaces between its thousands; the rest stays as it was typed.
fn pretty(s: &str) -> String {
    let mut out = String::new();
    let mut n = String::new();
    let flush = |n: &mut String, out: &mut String| {
        let (whole, rest) = n.split_once('.').map_or((n.as_str(), None), |(a, b)| (a, Some(b)));
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                out.push('\u{202f}');
            }
            out.push(c);
        }
        if let Some(r) = rest {
            out.push('.');
            out.push_str(r);
        }
        n.clear();
    };
    for c in s.chars() {
        if c.is_ascii_digit() || c == '.' {
            n.push(c);
            continue;
        }
        flush(&mut n, &mut out);
        match c {
            '+' | '−' | '×' | '÷' => {
                out.push(' ');
                out.push(c);
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    flush(&mut n, &mut out);
    out
}
fn number(s: &str) -> Option<f64> {
    work(&closed(s), true)
}

impl Sums {
    fn save(&self) {
        let _ = store::save(&file(), &self.k);
    }
    fn base(&self) -> Base {
        Base::ALL[self.k.base as usize % 4]
    }
    fn answer(&self) -> Option<String> {
        if self.typed.is_empty() {
            return None;
        }
        match self.k.mode {
            Mode::Bits => bits::eval(&closed(&self.typed), self.base(), self.k.bits, self.k.signed).map(|v| bits::show(v, self.base(), self.k.bits)),
            _ => work(&closed(&self.typed), self.k.degrees).map(grouped),
        }
    }
    /// The number as it is now, for the lines with the other ways to write it.
    fn whole(&self) -> i128 {
        bits::eval(&closed(&self.typed), self.base(), self.k.bits, self.k.signed).unwrap_or(0)
    }
    fn press(&mut self, e: &Env, f: &mut Face, k: &str) {
        let digit = k.chars().all(|c| c.is_ascii_hexdigit()) && k != "E" && k != "e" || matches!(k, "." | "00") || self.k.mode == Mode::Bits && k == "E";
        let over = self.was.is_some();
        self.wrong = false;
        match k {
            "AC" => {
                self.typed.clear();
                self.was = None;
            }
            "⌫" => {
                if self.was.take().is_some() {
                    self.typed.clear();
                } else {
                    // A function goes in one piece.
                    self.typed.pop();
                    while self.typed.ends_with(|c: char| c.is_ascii_lowercase()) {
                        self.typed.pop();
                    }
                }
            }
            "=" => self.equals(f),
            "⇅" => {
                let _ = self.act_now(e, f, Swap);
            }
            _ => {
                if over {
                    self.was = None;
                    let answer = std::mem::take(&mut self.typed);
                    // What follows an answer goes on with it, except for a new number.
                    self.typed = if digit || matches!(k, "π" | "e" | "(" | "()") { String::new() } else { answer };
                }
                self.put(k);
            }
        }
    }
    fn put(&mut self, k: &str) {
        if self.typed.chars().count() > 160 {
            return;
        }
        let last = self.typed.chars().last();
        let value = last.is_some_and(|c| c.is_ascii_hexdigit() || ")%!πe.".contains(c));
        let wrap = |s: &mut String, name: &str| {
            // After an answer or a number alone the function is meant for it.
            let alone = !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-');
            *s = if alone { format!("{name}({s})") } else { format!("{s}{name}(") };
        };
        match k {
            "()" => {
                let open = self.typed.matches('(').count() > self.typed.matches(')').count();
                self.typed.push(if open && value { ')' } else { '(' });
            }
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "ln" | "log" => wrap(&mut self.typed, k),
            "√" => wrap(&mut self.typed, "√"),
            "∛" => wrap(&mut self.typed, "cbrt"),
            "|x|" => wrap(&mut self.typed, "abs"),
            "x²" if value => self.typed.push_str("^2"),
            "xʸ" if value => self.typed.push('^'),
            "x!" if value => self.typed.push('!'),
            "EE" if value => self.typed.push('E'),
            "1/x" => self.typed = if self.typed.is_empty() { "1÷".into() } else { format!("1÷({})", closed(&self.typed)) },
            "x²" | "xʸ" | "x!" | "EE" => {}
            "±" => {
                self.typed = match self.typed.strip_prefix("-(").and_then(|s| s.strip_suffix(')')) {
                    Some(s) => s.into(),
                    None if self.typed.is_empty() => "-".into(),
                    None => format!("-({})", closed(&self.typed)),
                }
            }
            "AND" | "OR" | "XOR" | "mod" | "<<" | ">>" => self.typed.push_str(&format!(" {k} ")),
            "NOT" => self.typed.push('~'),
            "+" | "×" | "÷" | "%" if !value && k != "%" && !self.typed.is_empty() && last.is_some_and(|c| "+−×÷".contains(c)) => {
                // The other sign instead.
                self.typed.pop();
                self.typed.push_str(k);
            }
            "+" | "×" | "÷" | "%" if self.typed.is_empty() => {}
            "." => {
                let n = self.typed.rsplit(|c: char| !(c.is_ascii_digit() || c == '.')).next().unwrap_or("");
                if !n.contains('.') {
                    let bare = n.is_empty();
                    self.typed.push_str(if bare { "0." } else { "." });
                }
            }
            _ => self.typed.push_str(k),
        }
    }
    fn equals(&mut self, f: &mut Face) {
        if self.k.mode == Mode::Units || self.typed.is_empty() || self.was.is_some() {
            return;
        }
        let Some(a) = self.answer() else {
            self.wrong = true;
            f.timer(2, Some(500));
            return;
        };
        let sum = closed(&self.typed);
        // Going on works with the exact number, not with the one that is shown.
        self.typed = match self.k.mode {
            Mode::Bits => a.replace(' ', ""),
            _ => work(&sum, self.k.degrees).map(|v| if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-9) { format!("{v:e}").replace('e', "E") } else { show(v) }).unwrap_or_default(),
        };
        if self.k.mode != Mode::Bits && self.k.past.first().is_none_or(|p| p.0 != sum) {
            self.k.past.insert(0, (sum.clone(), a));
            self.k.past.truncate(60);
            self.save();
        }
        self.was = Some(sum);
    }
    fn turned(&self, v: f64) -> Option<f64> {
        let (a, b) = (&self.k.units.0, &self.k.units.1);
        if self.k.kind == MONEY {
            let r = self.rates.as_ref()?;
            return Some(v / r.of.get(a)? * r.of.get(b)?);
        }
        between(v, a, b)
    }
    fn units(&self) -> Vec<String> {
        match Kind::ALL.get(self.k.kind) {
            Some(k) => k.units().into_iter().map(String::from).collect(),
            None => self.rates.iter().flat_map(|r| r.of.keys().cloned()).collect(),
        }
    }
    fn ask_rates(&mut self, e: &Env, h: isize) {
        self.may_ask = Config::load(&util::data_dir().join("config.toml")).search.rates;
        if self.k.kind != MONEY || self.rates.is_some() || !self.may_ask {
            return;
        }
        let link = e.link.clone();
        util::thread("rates", move || {
            let r = rancor_platform::web::get("https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml").ok().and_then(|t| Rates::read(&t));
            tell::<Sums>(&link, h, move |b, _, f| {
                if r.is_none() {
                    f.say(tr("The rates cannot be fetched now"));
                }
                b.rates = r;
            });
        });
    }
    fn fit(&self, f: &Face) {
        if !f.s.big() && f.s.w > 0.0 {
            let (w, h) = match self.k.mode {
                Mode::Basic | Mode::Units => (340.0, 560.0),
                Mode::Science => (380.0, 700.0),
                Mode::Bits => (400.0, 720.0),
            };
            f.s.resize((w, h), Some(f.h()));
        }
    }
    fn act_now(&mut self, e: &Env, f: &mut Face, a: Act) -> Result<()> {
        match a {
            Mode(m) => {
                let v = if self.was.is_some() || self.k.mode == self::Mode::Units { self.typed.clone() } else { String::new() };
                self.k.mode = m;
                (self.was, self.wrong) = (None, false);
                // An answer is taken along where it means the same.
                self.typed = if m == self::Mode::Bits && v.parse::<i64>().is_err() { String::new() } else { v };
                if m == self::Mode::Units {
                    self.ask_rates(e, f.h());
                    if self.typed.is_empty() {
                        self.typed = "1".into();
                    }
                }
                self.fit(f);
                self.save();
            }
            Key(k) => self.press(e, f, k),
            Degrees => {
                self.k.degrees ^= true;
                self.save();
            }
            Base(b) => {
                let v = self.whole();
                self.k.base = self::Base::ALL.iter().position(|x| *x == b).unwrap_or(1) as u8;
                self.typed = if v == 0 { String::new() } else { bits::show(v, b, self.k.bits).replace(' ', "") };
                self.was = None;
                self.save();
            }
            Wide(n) => {
                let v = self.whole();
                self.k.bits = n;
                self.typed = if v == 0 { String::new() } else { bits::show(bits::fit(v, n, self.k.signed), self.base(), n).replace(' ', "") };
                self.was = None;
                self.save();
            }
            Signed => {
                let v = self.whole();
                self.k.signed ^= true;
                self.typed = if v == 0 { String::new() } else { bits::show(bits::fit(v, self.k.bits, self.k.signed), self.base(), self.k.bits).replace(' ', "") };
                self.save();
            }
            Bit(n) => {
                let v = bits::fit(self.whole() ^ (1i128 << n), self.k.bits, self.k.signed);
                self.typed = if v == 0 { String::new() } else { bits::show(v, self.base(), self.k.bits).replace(' ', "") };
                self.was = None;
            }
            Past => {
                let mut v: Vec<Entry<Act>> = self.k.past.iter().take(12).enumerate().map(|(i, (s, a))| entry(' ', &local(&format!("{} = {a}", pretty(s))), "", Again(i))).collect();
                if v.is_empty() {
                    f.say(tr("Nothing worked out yet"));
                } else {
                    v.push(entry(g::DELETE, tr("Forget them"), "", Forget));
                }
                f.pop_under(e, &Past, v)?;
            }
            Again(i) => {
                if let Some((s, _)) = self.k.past.get(i) {
                    (self.typed, self.was) = (s.clone(), None);
                }
            }
            Forget => {
                self.k.past.clear();
                self.save();
            }
            Copy => {
                let s = if self.k.mode == self::Mode::Units { number(&self.typed).and_then(|v| self.turned(v)).map(show) } else { self.answer().map(|a| a.replace(['\u{202f}', ' '], "")) };
                if let Some(s) = s {
                    clipboard::write(f.h(), &Clip::Text(local(&s)));
                    f.say(tr("Copied"));
                }
            }
            Kinds => {
                let v = (0..=MONEY).map(|i| tick(self.k.kind == i, kind_name(i), Sort(i))).collect();
                f.pop_under(e, &Kinds, v)?;
            }
            Sort(i) => {
                self.k.kind = i;
                self.k.units = match Kind::ALL.get(i) {
                    Some(k) => (k.first().0.into(), k.first().1.into()),
                    None => ("EUR".into(), if rancor_core::i18n::polish() { "PLN" } else { "USD" }.into()),
                };
                self.ask_rates(e, f.h());
                self.save();
            }
            Unit(low) => {
                let now = if low { &self.k.units.1 } else { &self.k.units.0 };
                let all: Vec<Entry<Act>> = self.units().into_iter().map(|u| tick(*now == u, &u, To(low, u.clone()))).collect();
                // A long list goes into smaller ones, by the letters they begin with.
                let v = if all.len() > 16 {
                    let units = self.units();
                    let mut all = all.into_iter().zip(units);
                    let mut v = vec![];
                    loop {
                        let part: Vec<_> = all.by_ref().take(8).collect();
                        let (Some(a), Some(b)) = (part.first().map(|p| p.1.clone()), part.last().map(|p| p.1.clone())) else { break };
                        v.push(sub(' ', &format!("{a} – {b}"), part.into_iter().map(|p| p.0).collect()));
                    }
                    v
                } else {
                    all
                };
                f.pop_under(e, &Unit(low), v)?;
            }
            To(low, u) => {
                if low {
                    self.k.units.1 = u;
                } else {
                    self.k.units.0 = u;
                }
                self.save();
            }
            Swap => {
                std::mem::swap(&mut self.k.units.0, &mut self.k.units.1);
                self.save();
            }
        }
        Ok(())
    }
    /// The keys in a grid that fills the place.
    fn keys(&self, t: &mut Sheet, a: Rect, rows: &[&[&'static str]], small: bool) {
        let c = t.c;
        let gap = if small { 6.0 } else { 9.0 };
        let h = (a.h - gap * (rows.len() - 1) as f32) / rows.len() as f32;
        for (y, row) in rows.iter().enumerate() {
            let w = (a.w - gap * (rows[0].len() - 1) as f32) / rows[0].len() as f32;
            for (x, k) in row.iter().copied().enumerate() {
                // The last one of a short row takes what is left.
                let more = if x + 1 == row.len() { rows[0].len() - row.len() } else { 0 };
                let r = rect(a.x + x as f32 * (w + gap), a.y + y as f32 * (h + gap), w + more as f32 * (w + gap), h);
                let point = local(".");
                let sign = matches!(k, "÷" | "×" | "−" | "+" | "=" | "⇅");
                let digit = k.chars().all(|c| c.is_ascii_digit() || c == '.') || self.k.mode == self::Mode::Bits && k.len() == 1 && k.chars().all(|c| c.is_ascii_hexdigit());
                let can = !digit || self.k.mode != self::Mode::Bits || k.chars().all(|c| self.base().allows(c));
                let wash = |a: f32| {
                    if c.stark {
                        c.wash(a)
                    } else if c.dark {
                        Color::WHITE.alpha(a)
                    } else {
                        Color::BLACK.alpha(a * 0.62)
                    }
                };
                let (bg, fg) = match () {
                    _ if sign => (c.accent, c.on_accent),
                    _ if digit && !c.dark && !c.stark => (Color::WHITE, c.text),
                    _ if digit => (wash(0.15), c.text),
                    _ => (wash(if small { 0.075 } else { 0.27 }), c.text),
                };
                let lit = self.lit == Some(k);
                let q = (h / 2.0).min(w / 2.0).min(if small { 11.0 } else { 40.0 });
                let size = if small { 13.0 } else { (h * 0.42).clamp(15.0, 27.0) };
                let size = if k.chars().count() > 1 && !small { (size * 0.72).max(12.5) } else { size };
                t.draw(r, move |p| {
                    let bg = if can { bg } else { bg.alpha(bg.a * 0.4) };
                    if digit && !c.dark {
                        p.fill(r.offset(0.0, 1.0), q, Color::BLACK.alpha(0.09));
                    }
                    p.fill(r, q, bg);
                    if lit {
                        p.fill(r, q, if c.dark { Color::WHITE.alpha(0.25) } else { Color::BLACK.alpha(0.14) });
                    }
                    let fg = if can { fg } else { c.faint };
                    match k {
                        "⌫" => p.icon('\u{E750}', r, size.min(20.0), fg),
                        "⇅" => p.icon('\u{E8CB}', r, 18.0, fg),
                        _ => p.text(
                            if k == "." { &point } else { k },
                            r.offset(0.0, if sign { -1.0 } else { 0.0 }),
                            super::kit::style(size, if small { 500 } else { 450 }, fg, rancor_compose::Align::Center),
                        ),
                    }
                });
                if can {
                    let name = match k {
                        "⌫" => tr("Delete"),
                        "AC" => tr("Clear"),
                        "⇅" => tr("Swap"),
                        "." => &local("."),
                        k => k,
                    };
                    t.place(r, name, q, Key(k));
                }
            }
        }
    }
    /// What is typed, as large as it fits, and what it comes to.
    fn display(&self, t: &mut Sheet, a: Rect) {
        let c = t.c;
        let bits = self.k.mode == Mode::Bits;
        let big = match &self.typed {
            s if s.is_empty() => "0".to_string(),
            s if bits && self.was.is_some() => bits::show(self.whole(), self.base(), self.k.bits).replace(' ', "\u{202f}").chars().take(90).collect::<String>() + if s.is_empty() { " " } else { "" },
            s if self.was.is_some() => self.answer().unwrap_or(s.clone()),
            s if bits => s.clone(),
            s => pretty(s),
        };
        let small = match (&self.was, self.answer()) {
            (Some(w), _) => format!("{} =", if bits { w.clone() } else { pretty(w) }),
            (None, Some(v)) if self.typed.parse::<f64>().is_err() && !bits || self.typed.contains(|c: char| !c.is_ascii_hexdigit()) => format!("= {v}"),
            _ => String::new(),
        };
        let (big, small) = (local(&big), local(&small));
        let mut size = 54.0;
        while size > 20.0 && t.wide(&big, size, 300) > a.w - 8.0 {
            size -= 2.0;
        }
        t.right(&small, rect(a.x, a.bottom() - 92.0, a.w - 4.0, 24.0), 16.0, 400, c.dim);
        let ink = if self.wrong { c.bad } else { c.text };
        // The end is what is typed at, so a sum that is too long loses its beginning.
        let mut s = big.as_str();
        while t.wide(s, size, 300) > a.w - 4.0 && s.chars().count() > 1 {
            s = &s[s.chars().next().unwrap().len_utf8()..];
        }
        let r = rect(a.x, a.bottom() - 70.0, a.w - 4.0, 66.0);
        t.right(s, r, size, 300, ink);
        t.place(r, tr("Copy"), -1.0, Copy);
    }
}

impl super::sheet::Acts for Act {}
impl Body for Sums {
    type Act = Act;
    const WHICH: Which = Which::Sums;
    const SIZE: (f32, f32) = (340.0, 560.0);
    const LEAST: (f32, f32) = (320.0, 500.0);
    const HAS_SIDE: bool = false;
    const BARE: bool = true;
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self> {
        let mut s = Sums { k: store::load(&file()), typed: String::new(), was: None, wrong: false, lit: None, rates: None, may_ask: false };
        s.open(e, f, what);
        s.fit(f);
        f.s.measure();
        s.ask_rates(e, f.h());
        if s.k.mode == Mode::Units {
            s.typed = "1".into();
        }
        Ok(s)
    }
    fn open(&mut self, _: &mut Env, _: &mut Face, what: &str) {
        match what {
            "basic" => self.k.mode = self::Mode::Basic,
            "science" => self.k.mode = self::Mode::Science,
            "programmer" => self.k.mode = self::Mode::Bits,
            "units" => self.k.mode = self::Mode::Units,
            s if !s.is_empty() => (self.typed, self.was) = (s.replace('*', "×").replace('/', "÷"), None),
            _ => {}
        }
    }
    fn title(&self) -> String {
        // The buttons say it all.
        String::new()
    }
    fn bar(&self, _: &Env, t: &mut Sheet) {
        let m = self.k.mode;
        let a = t.area;
        let b = |glyph, name, mode| (glyph, name, true, m == mode, Mode(mode));
        let x = t.tools(
            a.right(),
            28.0,
            vec![
                b(g::CALC, tr("Basic"), self::Mode::Basic),
                b('\u{E94C}', tr("Science"), self::Mode::Science),
                b(g::CODE, tr("Programmer"), self::Mode::Bits),
                b('\u{ECC6}', tr("Units"), self::Mode::Units),
            ],
        );
        if matches!(m, self::Mode::Basic | self::Mode::Science) {
            t.tools(x - 8.0, 28.0, vec![('\u{E81C}', tr("Earlier sums"), true, false, Past)]);
        }
    }
    fn page(&self, _: &Env, t: &mut Sheet) {
        let c = t.c;
        let a = t.area.inset(14.0, 0.0);
        let low = a.bottom() - 14.0;
        match self.k.mode {
            Mode::Basic | Mode::Science => {
                let science = self.k.mode == self::Mode::Science;
                let extra = if science { 4.0 * 32.0 + 3.0 * 6.0 + 10.0 } else { 0.0 };
                let top = ((a.h - extra) * 0.27).max(100.0);
                self.display(t, rect(a.x, a.y, a.w, top));
                let mut y = a.y + top + 8.0;
                if science {
                    let r = rect(a.x + 2.0, a.y + 6.0, 74.0, 24.0);
                    t.button(r, None, if self.k.degrees { tr("Degrees") } else { tr("Radians") }, Look::Plain, Degrees);
                    self.keys(t, rect(a.x, y, a.w, extra - 10.0), SCIENCE, true);
                    y += extra;
                }
                self.keys(t, rect(a.x, y, a.w, low - y), BASIC, false);
            }
            Mode::Bits => {
                self.display(t, rect(a.x, a.y, a.w, 104.0));
                let mut y = a.y + 112.0;
                let v = self.whole();
                for b in self::Base::ALL {
                    let on = self.base() == b;
                    let r = rect(a.x, y, a.w, 24.0);
                    if on {
                        t.fill(r, 7.0, c.accent.alpha(0.18));
                    }
                    let name = ["HEX", "DEC", "OCT", "BIN"][b as usize];
                    t.text(name, rect(r.x + 9.0, r.y, 40.0, r.h), 11.0, 700, if on { c.accent } else { c.dim });
                    let s = bits::show(v, b, self.k.bits);
                    let size = if s.len() > 60 {
                        8.0
                    } else if s.len() > 38 {
                        9.5
                    } else {
                        12.5
                    };
                    t.right(&s, rect(r.x + 44.0, r.y, r.w - 53.0, r.h), size, 400, c.text);
                    t.place(r, name, 7.0, Base(b)).kind = Sort::Pick(on);
                    y += 26.0;
                }
                y += 6.0;
                t.choice(rect(a.x, y, a.w - 92.0, 28.0), [8, 16, 32, 64].map(|n| (n.to_string(), self.k.bits == n, Wide(n))).into());
                t.button(rect(a.right() - 84.0, y, 84.0, 28.0), None, if self.k.signed { tr("Signed") } else { tr("Unsigned") }, Look::Plain, Signed);
                y += 38.0;
                // Every bit can be turned over.
                let n = self.k.bits;
                let cell = a.w / 32.0;
                for i in 0..n {
                    let k = n - 1 - i;
                    let (cx, cy) = ((32 - n.min(32) + i % 32) as f32, (i / 32) as f32);
                    let shift = ((cx / 4.0).floor() - 3.5) * 2.0;
                    let r = rect(a.x + cx * (cell - 0.45) + shift + 7.0, y + cy * 17.0, cell - 2.0, 14.0);
                    let on = v >> k & 1 == 1;
                    t.fill(r, 3.0, if on { c.accent } else { c.track });
                    t.place(r, &format!("Bit {k}"), 3.0, Bit(k)).kind = Sort::Switch(on);
                }
                y += if n == 64 { 42.0 } else { 25.0 };
                self.keys(t, rect(a.x, y, a.w, low - y), BITS, false);
            }
            Mode::Units => {
                let v = number(&self.typed);
                let mut y = a.y + 8.0;
                t.drop(rect(a.x, y, a.w, 34.0), kind_name(self.k.kind), Kinds);
                y += 46.0;
                let money = self.k.kind == MONEY;
                for low in [false, true] {
                    let r = rect(a.x, y, a.w, 78.0);
                    t.card(r);
                    let u = if low { &self.k.units.1 } else { &self.k.units.0 };
                    let uw = (t.wide(u, 13.0, 600) + 44.0).max(64.0);
                    t.drop(rect(r.x + 10.0, r.cy() - 16.0, uw, 32.0), u, Unit(low));
                    let s = match (low, v) {
                        (false, _) if self.typed.is_empty() => "0".into(),
                        (false, _) => pretty(&self.typed),
                        (true, Some(v)) => self.turned(v).map_or("–".into(), |v| {
                            // As many digits as mean something.
                            let d = if money { 2 } else { (6 - v.abs().max(1.0).log10().floor() as i32).clamp(0, 9) };
                            let p = 10f64.powi(d);
                            if v != 0.0 && v.abs() < 1e-6 {
                                format!("{v:.4e}")
                            } else {
                                grouped((v * p).round() / p)
                            }
                        }),
                        _ => "–".into(),
                    };
                    let s = local(&s);
                    let room = r.w - uw - 34.0;
                    let mut size = 32.0;
                    while size > 13.0 && t.wide(&s, size, 300) > room {
                        size -= 1.0;
                    }
                    let place = rect(r.x + uw + 16.0, r.y, room + 4.0, r.h);
                    t.right(&s, place, size, 300, if low { c.accent } else { c.text });
                    if low {
                        t.place(place, tr("Copy"), -1.0, Copy);
                    }
                    y += 86.0;
                }
                if money {
                    let s = match &self.rates {
                        Some(r) => tr("European Central Bank, {}").replace("{}", &r.day),
                        None if !self.may_ask => tr("Allow currency rates in Settings, Search").into(),
                        None => tr("Fetching the rates…").into(),
                    };
                    t.center(&s, rect(a.x, y - 4.0, a.w, 18.0), 11.5, 400, c.dim);
                    y += 16.0;
                }
                self.keys(t, rect(a.x, y + 4.0, a.w, low - y - 4.0), PAD, false);
            }
        }
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Act) -> Result<()> {
        self.act_now(e, f, a)
    }
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &super::win::Ev) -> Result<bool> {
        let super::win::Ev::Char(ch) = ev else { return Ok(false) };
        if f.busy() || held(VK_CONTROL) && !held(VK_MENU) || *ch < ' ' {
            return Ok(false);
        }
        let bits = self.k.mode == Mode::Bits;
        let k: &'static str = match ch.to_ascii_uppercase() {
            '*' | '×' => "×",
            '/' | '÷' | ':' => "÷",
            '-' | '−' => "−",
            ',' | '.' if !bits => ".",
            '=' => "=",
            '(' => "(",
            ')' => ")",
            '&' if bits => "AND",
            '|' if bits => "OR",
            '^' if bits => "XOR",
            '~' if bits => "NOT",
            '<' if bits => "<<",
            '>' if bits => ">>",
            '%' if bits => "mod",
            '^' => "xʸ",
            '!' => "x!",
            c => {
                let s = c.to_string();
                match BITS.iter().chain(BASIC).flat_map(|r| r.iter()).find(|k| **k == s && (bits || !c.is_ascii_alphabetic())) {
                    Some(k) => k,
                    None => {
                        // The name of a function, letter by letter.
                        if self.k.mode == Mode::Science && ch.is_ascii_alphabetic() {
                            if self.was.take().is_some() {
                                self.typed.clear();
                            }
                            self.typed.push(ch.to_ascii_lowercase());
                            f.fresh = true;
                        }
                        return Ok(true);
                    }
                }
            }
        };
        if bits && k.len() == 1 && k.chars().all(|c| c.is_ascii_hexdigit() && !self.base().allows(c)) {
            return Ok(true);
        }
        self.lit = Some(k);
        f.timer(1, Some(110));
        f.fresh = true;
        self.press(e, f, k);
        Ok(true)
    }
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, _: bool) -> Result<bool> {
        let k = match k {
            VK_RETURN => "=",
            VK_BACK => "⌫",
            VK_ESCAPE | VK_DELETE => "AC",
            VK_C if ctrl => return self.act_now(e, f, Copy).map(|_| true),
            VK_V if ctrl => {
                if let Some(Clip::Text(s)) = clipboard::read(f.h()) {
                    let s: String = s.trim().chars().filter(|c| !c.is_whitespace() && *c != '\u{202f}').take(100).collect();
                    let s = s.replace('*', "×").replace('/', "÷").replace('-', "−");
                    if self.was.take().is_some() || self.k.mode == Mode::Units {
                        self.typed.clear();
                    }
                    self.typed.push_str(&s);
                }
                return Ok(true);
            }
            VK_1 | VK_2 | VK_3 | VK_4 if ctrl => {
                let m = [self::Mode::Basic, self::Mode::Science, self::Mode::Bits, self::Mode::Units][(k.0 - VK_1.0) as usize];
                return self.act_now(e, f, Mode(m)).map(|_| true);
            }
            _ => return Ok(false),
        };
        self.lit = Some(k);
        f.timer(1, Some(110));
        self.press(e, f, k);
        Ok(true)
    }
    fn tick(&mut self, _: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        f.timer(id, None);
        if id == 1 {
            self.lit = None;
        } else {
            self.wrong = false;
        }
        f.fresh = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn after(mode: Mode, keys: &[&str]) -> String {
        let mut s = Sums { k: Kept { mode, ..Default::default() }, typed: String::new(), was: None, wrong: false, lit: None, rates: None, may_ask: false };
        keys.iter().for_each(|k| s.put(k));
        format!("{} = {}", s.typed, s.answer().unwrap_or_default())
    }
    #[test]
    fn what_the_keys_write() {
        assert_eq!(after(Mode::Basic, &["1", "2", "+", "×", "3"]), "12×3 = 36");
        assert_eq!(after(Mode::Basic, &[".", "5", ".", "×", "()", "2", "+", "2", "()"]), "0.5×(2+2) = 2");
        assert_eq!(after(Mode::Science, &["9", "√", "+", "2", "xʸ", "5"]), "√(9)+2^5 = 35");
        assert_eq!(after(Mode::Science, &["2", "+", "sin", "9", "0"]), "2+sin(90 = 3");
        assert_eq!(after(Mode::Basic, &["8", "0", "+", "1", "0", "%"]), "80+10% = 88");
        assert_eq!(after(Mode::Bits, &["1", "2", "AND", "6"]), "12 AND 6 = 4");
    }
    #[test]
    fn thousands() {
        assert_eq!(pretty("1234567.25+12"), "1\u{202f}234\u{202f}567.25 + 12");
        assert_eq!(closed("sin((2"), "sin((2))");
    }
}

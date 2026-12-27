//! The small bar that comes when text is marked with the mouse, in any program: copy it, look for it, translate it, keep
//! it. Windows is asked what is marked; nothing is copied before somebody presses the button.
use crate::app::{App, Tick};
use crate::files::kit::style;
use crate::jobs::Msg;
use crate::state::*;
use crate::ui::g;
use crate::win::{self, Button, Ev, Look};
use rancor_compose::{Actor, Align, Stage};
use rancor_core::color::Color;
use rancor_core::i18n::tr;
use rancor_core::letters::{translation, Marked};
use rancor_core::{rect, search, Rect};
use rancor_platform::reader::{self, Chosen};
use rancor_platform::{arrange, keys, seek, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::core::Result;

const HIGH: f32 = 38.0;
const CELL: f32 = 38.0;
/// Room for the shadow, and above for the name of what the pointer is on.
const PAD: f32 = 24.0;
const NAME: f32 = 36.0;
/// As wide as it ever gets.
const WIDE: f32 = 420.0;
/// So far away it is from the text.
const OFF: f32 = 10.0;
/// Whoever does not go near it does not want it.
const STAYS: Duration = Duration::from_millis(6000);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Open,
    Copy,
    Search,
    Translate,
    Note,
    /// Only for those who have set the assistant up.
    Ask,
    More,
    Never,
    Settings,
}
const ALL: [Hit; 6] = [Hit::Copy, Hit::Search, Hit::Translate, Hit::Note, Hit::Ask, Hit::More];
const LINK: [Hit; 4] = [Hit::Open, Hit::Copy, Hit::Note, Hit::More];
fn hits(link: bool) -> Vec<Hit> {
    let ask = crate::files::chat::ready().is_some();
    let all: &[Hit] = if link { &LINK } else { &ALL };
    all.iter().copied().filter(|h| *h != Hit::Ask || ask).collect()
}
fn looks(h: Hit) -> (char, &'static str) {
    match h {
        Hit::Open => (g::GLOBE, tr("Open")),
        Hit::Copy => (g::COPY, tr("Copy")),
        Hit::Search => (g::SEARCH, tr("Search the web")),
        Hit::Translate => (g::TRANSLATE, tr("Translate in the browser")),
        Hit::Note => (g::STASH, tr("Note")),
        Hit::Ask => (g::CHAT, tr("Ask the assistant")),
        Hit::More => (g::MORE, tr("More")),
        Hit::Never => (g::HIDE, ""),
        Hit::Settings => (g::SETTINGS, ""),
    }
}

pub struct Bar {
    show: isize,
    input: isize,
    stage: Stage,
    pic: Actor,
    scale: f32,
    /// Its windows, on the desktop.
    at: Rect,
    what: Chosen,
    link: Option<String>,
    name: String,
    cells: Vec<(Hit, Rect, String)>,
    lit: Option<Hit>,
    press: Option<Hit>,
    since: Instant,
    /// Somebody has been there.
    met: bool,
    seen: f32,
}

/// These put a small menu of their own above it.
const OWN: [&str; 7] = ["msedge", "winword", "excel", "powerpnt", "outlook", "onenote", "olk"];

/// Where the middle of the lower edge of the bar goes: above what is marked, close to where the mouse is; below it if there
/// is no room.
fn place(mark: Option<Rect>, to: (i32, i32), free: Rect, k: f32, under: bool) -> (f32, f32) {
    let (x, y) = (to.0 as f32, to.1 as f32);
    let high = HIGH * k;
    let mark = mark.unwrap_or(rect(x, y - 10.0 * k, 1.0, 20.0 * k));
    // Of a long text only the part around the mouse matters.
    let top = mark.y.max(y - 120.0 * k);
    let bottom = mark.bottom().min(y + 60.0 * k);
    let (above, below) = (top - OFF * k, bottom + OFF * k + high);
    let y = if above - high < free.y || under && below <= free.bottom() { below.min(free.bottom()) } else { above };
    (x, y)
}

impl Bar {
    fn new(a: &App, what: Chosen) -> Result<Bar> {
        let on = util::monitor_at(what.by.to.0, what.by.to.1);
        let s = a.screens.iter().find(|s| s.m.id == on).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let free = arrange::free(m.id).unwrap_or(rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32));
        let link = search::as_url(what.text.trim());
        let wide = (hits(link.is_some()).len() as f32 * CELL + 8.0) * k;
        let under = OWN.contains(&util::file_stem(&what.exe).to_lowercase().as_str());
        let (x, y) = place(what.around, what.by.to, free, k, under);
        let x = (x - wide / 2.0).clamp(free.x + 6.0 * k, (free.right() - wide - 6.0 * k).max(free.x));
        let at = rect((x - PAD * k).round(), (y - (HIGH + NAME) * k).round(), (WIDE * k).ceil(), ((NAME + HIGH + PAD) * k).ceil());
        let (show, input) = win::pair(at.x as i32, at.y as i32, at.w as i32, at.h as i32, true)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, show)?;
            let pic = stage.actor((8.0, 8.0))?;
            let name = Some(wins::describe(&what.exe)).filter(|n| !n.is_empty()).unwrap_or_else(|| util::file_stem(&what.exe));
            let mut b = Bar { show, input, stage, pic, scale: k, at, what, link, name, cells: vec![], lit: None, press: None, since: Instant::now(), met: false, seen: 1.0 };
            b.fill(a, false);
            Ok(b)
        })();
        made.inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    /// What is in it: the signs, or what hides behind the last of them.
    fn fill(&mut self, a: &App, more: bool) {
        let mut x = PAD + 4.0;
        self.cells = if more {
            let all = [(Hit::Never, tr("Not in {}").replace("{}", &self.name)), (Hit::Settings, tr("Settings").to_string())];
            all.into_iter()
                .map(|(h, t)| {
                    let w = (a.gfx.shared.measure(&t, 12.5, 550, None).0 + 44.0).ceil().min(230.0);
                    x += w;
                    (h, rect(x - w, NAME, w, HIGH), t)
                })
                .collect()
        } else {
            hits(self.link.is_some())
                .into_iter()
                .map(|h| {
                    x += CELL;
                    (h, rect(x - CELL, NAME, CELL, HIGH), String::new())
                })
                .collect()
        };
        (self.lit, self.press) = (None, None);
        let r = self.plate().scale(self.scale);
        win::region(self.input, &[(r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (HIGH / 2.0 * self.scale) as i32)]);
    }
    fn plate(&self) -> Rect {
        rect(PAD, NAME, self.cells.last().map_or(0.0, |c| c.1.right()) + 4.0 - PAD, HIGH)
    }
    fn paint(&mut self, a: &App) -> Result<()> {
        let (c, r, lit, cells) = (&a.st.pal, self.plate(), self.lit, &self.cells);
        self.stage.paint(&mut self.pic, (WIDE, NAME + HIGH + PAD), self.scale, |p| {
            for i in 0..12 {
                let by = 18.0 - i as f32 * 1.5;
                p.fill(r.offset(0.0, 4.0).inset(-by, -by), HIGH / 2.0 + by, Color::BLACK.alpha(if c.dark { 0.022 } else { 0.012 }));
            }
            p.fill(r, HIGH / 2.0, crate::snap::plate(c));
            p.stroke_gradient(r.inset(0.5, 0.5), HIGH / 2.0, 1.0, &[(0.0, c.text.alpha(0.24)), (1.0, c.text.alpha(0.08))], false);
            for (h, b, t) in cells {
                let (sign, name) = looks(*h);
                if lit == Some(*h) {
                    p.fill(b.inset(1.0, 4.0), (HIGH - 8.0) / 2.0, c.text.alpha(0.11));
                }
                if t.is_empty() {
                    p.icon(sign, *b, 15.0, c.text.alpha(if *h == Hit::More { 0.6 } else { 0.92 }));
                } else {
                    p.icon(sign, rect(b.x + 6.0, b.y, 26.0, b.h), 14.0, c.text.alpha(0.8));
                    p.text(t, rect(b.x + 32.0, b.y, b.w - 38.0, b.h), style(12.5, 550, c.text, Align::Left));
                }
                if lit == Some(*h) && !name.is_empty() {
                    let w = p.measure(name, 12.0, 600) + 22.0;
                    let q = rect((b.cx() - w / 2.0).max(2.0), 3.0, w, 26.0);
                    p.fill(q, 13.0, crate::snap::plate(c));
                    p.stroke(q.inset(0.5, 0.5), 13.0, 1.0, c.text.alpha(0.12));
                    p.text(name, q, style(12.0, 600, c.text, Align::Center));
                }
            }
        })
    }
    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        self.cells.iter().find(|c| c.1.contains(x, y)).map(|c| c.0)
    }
    /// How far the pointer is from it, in its own units.
    fn away(&self) -> f32 {
        let (x, y) = util::cursor();
        let r = self.plate();
        let (x, y) = ((x as f32 - self.at.x) / self.scale, (y as f32 - self.at.y) / self.scale);
        let (dx, dy) = ((r.x - x).max(x - r.right()).max(0.0), (r.y - y).max(y - r.bottom()).max(0.0));
        dx.hypot(dy)
    }
}

impl App {
    /// Does somebody want the bar, and is there nothing else going on?
    pub fn bar_wanted(&self) -> bool {
        self.st.cfg.text.on && !self.run.hands_off && !self.game
    }
    /// The mouse may have marked some text.
    pub fn text_marked(&mut self, m: Marked) {
        let busy = self.snap.is_some() || self.mission.is_some() || self.cleaning.is_some() || self.ring.is_some() || self.sketch_on() || self.roll.is_some() || self.letters.is_some();
        if self.bar_wanted() && !busy {
            reader::marked(m, self.st.cfg.text.off.clone(), self.link.post(Msg::Words));
        }
    }
    pub fn text_chosen(&mut self, what: Chosen) {
        // A button may have gone down again since, or another window come up.
        if !self.bar_wanted() || wins::foreground() != what.window || util::holds(windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON) {
            return;
        }
        self.end_bar();
        let Ok(mut b) = Bar::new(self, what) else { return };
        if b.paint(self).is_err() {
            return self.drop_bar(b);
        }
        let now = Instant::now();
        let all = rect(0.0, 0.0, b.at.w, b.at.h);
        let spring = self.motion.follow();
        let _ = b.pic.go(now, all.offset(0.0, if spring.is_some() { 7.0 * b.scale } else { 0.0 }), None);
        let _ = b.pic.go(now, all, spring);
        let _ = b.pic.fade(now, 1.0, spring);
        b.stage.commit();
        for w in [b.show, b.input] {
            win::visible(w, true);
            win::raise(w);
        }
        self.textbar = Some(b);
        keys::NEXT.store(true, Relaxed);
        seek::NEXT.store(true, Relaxed);
        self.after(Tick::Words, 120);
    }
    /// Whoever goes away from it, or does something else, does not want it.
    pub fn bar_tick(&mut self) {
        let Some(mut b) = self.textbar.take() else { return };
        let far = b.away();
        b.met |= far < 4.0;
        let late = b.since.elapsed() > STAYS && far > 4.0;
        if far > 260.0 || late || wins::foreground() != b.what.window {
            self.textbar = Some(b);
            return self.end_bar();
        }
        let seen = (1.0 - (far - 90.0) / 170.0).clamp(0.0, 1.0);
        if (seen - b.seen).abs() > 0.02 {
            b.seen = seen;
            let _ = b.pic.fade(Instant::now(), seen, self.motion.follow());
            b.stage.commit();
        }
        self.textbar = Some(b);
        self.after(Tick::Words, 90);
    }
    /// A button went down somewhere, or the wheel was turned.
    pub fn mouse_next(&mut self) {
        self.end_letters();
        if self.textbar.as_ref().is_some_and(|b| b.away() > 0.0) {
            self.end_bar();
        } else if self.textbar.is_some() {
            seek::NEXT.store(true, Relaxed);
        }
    }
    pub fn end_bar(&mut self) {
        self.cancel(Tick::Words);
        keys::NEXT.store(false, Relaxed);
        if let Some(b) = self.textbar.take() {
            self.drop_bar(b);
        }
    }
    fn drop_bar(&mut self, b: Bar) {
        let (show, input) = (b.show, b.input);
        win::visible(input, false);
        win::visible(show, false);
        drop(b);
        win::destroy(input);
        win::destroy(show);
    }
    pub fn bar_event(&mut self, e: &Ev) -> bool {
        let Some(mut b) = self.textbar.take() else { return false };
        let mine = b.input;
        let (mut lit, mut done) = (b.lit, None);
        let ours = match *e {
            Ev::Move(h, x, y) if h == mine => {
                win::pointer(Look::Arrow);
                lit = b.hit(x, y);
                true
            }
            Ev::Leave(h) if h == mine => {
                lit = None;
                true
            }
            Ev::Press(h, _, x, y) if h == mine => {
                b.press = b.hit(x, y);
                true
            }
            Ev::Release(h, button, x, y) if h == mine => {
                done = b.press.take().filter(|p| b.hit(x, y) == Some(*p) && button == Button::Left);
                true
            }
            _ => false,
        };
        if lit != b.lit {
            b.lit = lit;
            let _ = b.paint(self);
            b.stage.commit();
        }
        self.textbar = Some(b);
        if let Some(h) = done {
            self.bar_do(h);
        }
        ours
    }
    fn bar_do(&mut self, h: Hit) {
        if h == Hit::More {
            if let Some(mut b) = self.textbar.take() {
                b.fill(self, true);
                let _ = b.paint(self);
                b.stage.commit();
                self.textbar = Some(b);
            }
            return;
        }
        let Some(b) = &self.textbar else { return };
        let (t, exe, link) = (b.what.text.clone(), b.what.exe.clone(), b.link.clone());
        self.end_bar();
        let act = match h {
            Hit::Open => Act::Url(link.unwrap_or_default()),
            Hit::Copy => Act::Copy(t),
            Hit::Search => Act::Url(self.st.cfg.search.engine.url(&t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1500).collect::<String>())),
            Hit::Translate => Act::Url(translation(&t, &util::tongue())),
            Hit::Ask => Act::Own(crate::files::Which::Chat, format!("about {}", t.chars().take(20_000).collect::<String>())),
            Hit::Note => Act::Jot(crate::notes::Jot::Add(t)),
            Hit::Never => Act::Set(std::rc::Rc::new(move |c| c.text.off.push(exe.clone()))),
            Hit::Settings => Act::Open(What::Settings(Page::Input)),
            Hit::More => return,
        };
        let at = self.keyboard();
        self.act(act, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_does_not_cover_the_text() {
        let free = rect(0.0, 30.0, 1920.0, 1000.0);
        let mark = rect(300.0, 400.0, 200.0, 20.0);
        let (x, y) = place(Some(mark), (500, 410), free, 1.0, false);
        assert_eq!((x, y), (500.0, 390.0));
        // No room above: below it.
        let (_, y) = place(Some(rect(300.0, 40.0, 200.0, 20.0)), (500, 50), free, 1.0, false);
        assert_eq!(y - HIGH, 70.0);
        // A long text: near the mouse, not at its far end.
        let (_, y) = place(Some(rect(300.0, 100.0, 200.0, 800.0)), (500, 890), free, 1.0, false);
        assert!(y > 700.0 && y < 890.0);
        // A program with a menu of its own there.
        let (_, y) = place(Some(mark), (500, 410), free, 1.0, true);
        assert_eq!(y - HIGH, 430.0);
        // A program that does not say where it is.
        let (_, y) = place(None, (500, 410), free, 1.0, false);
        assert!(y < 402.0);
    }
}

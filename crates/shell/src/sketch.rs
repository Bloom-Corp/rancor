//! Drawing on the screen itself, over whatever is there. What is drawn stays until it is wiped away, or fades by itself
//! after a few seconds. Whoever holds still at the end of a line gets the shape that was meant.
use crate::app::{App, Tick};
use crate::files::ink::{self, Tool};
use crate::files::kit::style;
use crate::ui::g;
use crate::win::{self, Button, Ev, Look};
use rancor_compose::{Actor, Align, Stage};
use rancor_core::color::{rgb, Color};
use rancor_core::i18n::tr;
use rancor_core::marks::{tidy, At, Mark, Shape, Sheet};
use rancor_core::{rect, Rect};
use rancor_motion::Spring;
use rancor_platform::{arrange, keys, util, wins};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The first one is for everything but drawing: the clicks go through.
const TOOLS: [Tool; 8] = [Tool::Select, Tool::Pen, Tool::Marker, Tool::Arrow, Tool::Line, Tool::Box, Tool::Oval, Tool::Text];
const COLORS: usize = 8;
const WIDTHS: [f32; 3] = [3.0, 5.5, 10.0];
const SIZES: [f32; 3] = [20.0, 30.0, 48.0];
/// So long it is to be seen, and so long it takes to go, when it goes by itself.
const STAYS: Duration = Duration::from_millis(3000);
const GOES: Duration = Duration::from_millis(900);
/// Holding still for so long asks for a tidy shape.
const STILL: u64 = 420;
/// The keys are asked for again and again, so that they come back to everybody if we are gone.
const KEYS: u64 = 40_000;

const HIGH: f32 = 52.0;
/// Above the row there is room for the name of what the pointer is on; around it for the shadow.
const NAME: f32 = 40.0;
const PAD: f32 = 26.0;
const CELL: f32 = 36.0;
const DOT: f32 = 27.0;
const GAP: f32 = 15.0;

/// What was used last.
#[derive(Clone, Copy)]
pub struct Pens {
    tool: Tool,
    color: usize,
    width: usize,
    fades: bool,
}
impl Default for Pens {
    fn default() -> Self {
        Pens { tool: Tool::Pen, color: 0, width: 1, fades: false }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Tool(Tool),
    Color(usize),
    Width(usize),
    Fades,
    Undo,
    Clear,
    Done,
}
struct Going {
    actor: Actor,
    since: Instant,
    /// It is on its way.
    off: bool,
}
pub struct Sketch {
    show: isize,
    input: isize,
    stage: Stage,
    /// Everything that stays, the one that is being drawn, and the row of tools.
    paper: Actor,
    fresh: Actor,
    bar: Actor,
    going: Vec<Going>,
    scale: f32,
    /// Its screen, in pixels of the desktop.
    screen: Rect,
    /// Where the row is, in its own units like everything that is drawn.
    row: Rect,
    sheet: Sheet,
    live: Option<Mark>,
    writes: bool,
    draws: bool,
    /// The shape was made tidy, and is only pulled now.
    neat: bool,
    lit: Option<Hit>,
    press: Option<Hit>,
    before: Option<isize>,
    gone: bool,
}

/// The row: what is where, and how wide all of it is.
fn places() -> (Vec<(Hit, Rect)>, Vec<f32>, f32) {
    let (mut v, mut lines, mut x) = (vec![], vec![], 8.0);
    let y = (HIGH - CELL) / 2.0;
    let mut row = |all: &[Hit], w: f32, last: bool| {
        for h in all {
            v.push((*h, rect(x, y, w, CELL)));
            x += w;
        }
        if !last {
            lines.push(x + GAP / 2.0);
            x += GAP;
        }
    };
    row(&TOOLS.map(Hit::Tool), CELL, false);
    row(&std::array::from_fn::<_, COLORS, _>(Hit::Color), DOT, false);
    row(&[0, 1, 2].map(Hit::Width), CELL, false);
    row(&[Hit::Fades, Hit::Undo, Hit::Clear], CELL, false);
    row(&[Hit::Done], CELL, true);
    (v, lines, x + 8.0)
}
fn name(h: Hit) -> &'static str {
    match h {
        Hit::Tool(Tool::Select) => tr("Use the computer"),
        Hit::Tool(Tool::Pen) => tr("Pen"),
        Hit::Tool(Tool::Marker) => tr("Highlighter"),
        Hit::Tool(Tool::Arrow) => tr("Arrow"),
        Hit::Tool(Tool::Line) => tr("Line"),
        Hit::Tool(Tool::Box) => tr("Rectangle"),
        Hit::Tool(Tool::Oval) => tr("Oval"),
        Hit::Tool(_) => tr("Text"),
        Hit::Color(_) => "",
        Hit::Width(n) => [tr("Thin"), tr("Medium"), tr("Thick")][n.min(2)],
        Hit::Fades => tr("Goes away by itself"),
        Hit::Undo => tr("Undo"),
        Hit::Clear => tr("Wipe all away"),
        Hit::Done => tr("Done"),
    }
}
fn letter(h: Hit) -> &'static str {
    match h {
        Hit::Tool(Tool::Select) => "V",
        Hit::Tool(Tool::Pen) => "P",
        Hit::Tool(Tool::Marker) => "H",
        Hit::Tool(Tool::Arrow) => "A",
        Hit::Tool(Tool::Line) => "L",
        Hit::Tool(Tool::Box) => "R",
        Hit::Tool(Tool::Oval) => "O",
        Hit::Tool(_) => "T",
        Hit::Fades => "F",
        Hit::Undo => "Z",
        Hit::Clear => "C",
        Hit::Done => "Esc",
        _ => "",
    }
}

impl Sketch {
    fn new(a: &App) -> Result<Sketch> {
        let at = util::cursor();
        let on = util::monitor_at(at.0, at.1);
        let s = a.screens.iter().find(|s| s.m.id == on).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let screen = rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
        let free = arrange::free(m.id).unwrap_or(screen).offset(-screen.x, -screen.y).scale(1.0 / k);
        let w = places().2;
        let row = rect((free.cx() - w / 2.0).round(), (free.bottom() - HIGH - 18.0).round(), w, HIGH);
        let (show, input) = win::pair(m.x, m.y, m.w, m.h, true)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, show)?;
            let (paper, fresh, bar) = (stage.actor((8.0, 8.0))?, stage.actor((8.0, 8.0))?, stage.actor((8.0, 8.0))?);
            Ok(Sketch {
                show,
                input,
                stage,
                paper,
                fresh,
                bar,
                going: vec![],
                scale: k,
                screen,
                row,
                sheet: Sheet::new((screen.w / k, screen.h / k)),
                live: None,
                writes: false,
                draws: false,
                neat: false,
                lit: None,
                press: None,
                before: None,
                gone: false,
            })
        })();
        made.inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    /// Where the picture of the row is, moved down by so much.
    fn bar_at(&self, down: f32) -> Rect {
        let r = self.row;
        rect(r.x - PAD, r.y - NAME + down, r.w + 2.0 * PAD, NAME + HIGH + PAD).scale(self.scale)
    }
    fn paint_bar(&mut self, a: &App) -> Result<()> {
        let (c, pens, lit, k) = (&a.st.pal, a.pens, self.lit, self.scale);
        let (undo, any) = (self.sheet.can().0, !self.sheet.marks().is_empty() || !self.going.is_empty());
        let (all, lines, w) = places();
        self.stage.paint(&mut self.bar, (w + 2.0 * PAD, NAME + HIGH + PAD), k, |p| {
            let r = rect(PAD, NAME, w, HIGH);
            for i in 0..12 {
                let by = 20.0 - i as f32 * 1.6;
                p.fill(r.offset(0.0, 5.0).inset(-by, -by), HIGH / 2.0 + by, Color::BLACK.alpha(if c.dark { 0.024 } else { 0.012 }));
            }
            p.fill(r, HIGH / 2.0, crate::snap::plate(c));
            p.stroke_gradient(r.inset(0.5, 0.5), HIGH / 2.0, 1.0, &[(0.0, c.text.alpha(0.24)), (1.0, c.text.alpha(0.08))], false);
            for x in lines {
                p.fill(rect(r.x + x - 0.5, r.y + 15.0, 1.0, HIGH - 30.0), 0.0, c.line);
            }
            for (h, b) in all {
                let b = b.offset(r.x, r.y);
                let on = match h {
                    Hit::Tool(t) => t == pens.tool,
                    Hit::Fades => pens.fades,
                    _ => false,
                };
                let off = h == Hit::Undo && !undo || h == Hit::Clear && !any;
                if on {
                    p.fill(b, CELL / 2.0, c.accent);
                } else if lit == Some(h) && !off && !matches!(h, Hit::Color(_)) {
                    p.fill(b, CELL / 2.0, c.text.alpha(0.1));
                }
                let ink = if on { Color::WHITE } else { c.text.alpha(if off { 0.28 } else { 0.92 }) };
                match h {
                    Hit::Tool(t) => ink::icon(p, t, b, ink),
                    Hit::Color(i) => {
                        let grown = if lit == Some(h) { 8.6 } else { 7.6 };
                        if i == pens.color {
                            p.ring(b.cx(), b.cy(), 11.0, 2.0, 0.0, c.accent, c.accent);
                        }
                        p.circle(b.cx(), b.cy(), grown, rgb(ink::COLORS[i]));
                        p.oval(b.center(2.0 * grown, 2.0 * grown), 1.0, c.text.alpha(0.2));
                    }
                    Hit::Width(i) => {
                        if i == pens.width {
                            p.fill(b.inset(2.0, 2.0), CELL / 2.0, c.text.alpha(0.13));
                        }
                        p.line((b.cx() - 8.0, b.cy()), (b.cx() + 8.0, b.cy()), WIDTHS[i] * 0.72, c.text);
                    }
                    Hit::Fades => p.icon(g::TIMER, b, 15.0, ink),
                    Hit::Undo => p.icon(g::UNDO, b, 15.0, ink),
                    Hit::Clear => p.icon(g::DELETE, b, 15.0, ink),
                    Hit::Done => p.icon(g::CLOSE, b, 12.0, ink),
                }
                if let Some(t) = Some(name(h)).filter(|t| lit == Some(h) && !t.is_empty()) {
                    let l = letter(h);
                    let (tw, lw) = (p.measure(t, 12.0, 600), if l.is_empty() { 0.0 } else { p.measure(l, 10.5, 650) + 15.0 });
                    let all = tw + lw + 22.0;
                    let q = rect((b.cx() - all / 2.0).clamp(4.0, w + 2.0 * PAD - all - 4.0), 4.0, all, 27.0);
                    p.fill(q, 13.5, crate::snap::plate(c));
                    p.stroke(q.inset(0.5, 0.5), 13.5, 1.0, c.text.alpha(0.12));
                    p.text(t, rect(q.x + 11.0, q.y, tw + 2.0, q.h), style(12.0, 600, c.text, Align::Left));
                    if !l.is_empty() {
                        let z = rect(q.right() - lw - 3.0, q.y + 5.5, lw - 4.0, 16.0);
                        p.fill(z, 5.0, c.text.alpha(0.12));
                        p.text(l, z, style(10.5, 650, c.dim, Align::Center));
                    }
                }
            }
        })
    }
    /// Everything that stays, once more.
    fn paint_paper(&mut self) -> Result<()> {
        let (now, size) = (Instant::now(), self.sheet.size);
        if self.sheet.marks().is_empty() {
            // Nothing of that size lies around for nothing.
            self.stage.paint(&mut self.paper, (8.0, 8.0), 1.0, |_| {})?;
            return self.paper.fade(now, 0.0, None);
        }
        let marks = self.sheet.marks();
        self.stage.paint(&mut self.paper, size, self.scale, |p| marks.iter().for_each(|m| ink::draw(p, m, None)))?;
        self.paper.go(now, self.paper.at().offset(-self.paper.at().x, -self.paper.at().y), None)?;
        self.paper.fade(now, 1.0, None)
    }
    /// The one that is being drawn, on a piece of paper that is just large enough.
    fn paint_live(&mut self, a: &App) -> Result<()> {
        let now = Instant::now();
        let Some(m) = &self.live else { return self.fresh.fade(now, 0.0, None) };
        let (k, c, writes) = (self.scale, &a.st.pal, self.writes);
        let room = if writes { 12.0 } else { 4.0 };
        let b = m.bounds().inset(-room, -room);
        // On whole pixels, or it would move by a hair when it is let go.
        let (x, y) = ((b.x * k).floor() / k, (b.y * k).floor() / k);
        let (w, h) = (b.right() - x, b.bottom() - y);
        self.stage.paint(&mut self.fresh, (w, h), k, |p| {
            p.inner(rect(-x, -y, x + w, y + h), |p| {
                if let (true, Shape::Text(at, t, s)) = (writes, &m.shape) {
                    let r = rect(at.0, at.1, s.0, s.1).inset(-8.0, -3.0);
                    p.fill(r, 8.0, Color::BLACK.alpha(0.16));
                    p.stroke(r, 8.0, 1.4, c.accent.alpha(0.9));
                    let last = t.rsplit('\n').next().unwrap_or("");
                    let line = ink::measure(p.shared(), "x", m.width).1;
                    let wide = if last.is_empty() { 0.0 } else { ink::measure(p.shared(), last, m.width).0 - 1.0 };
                    let n = t.matches('\n').count() as f32;
                    p.fill(rect(at.0 + wide, at.1 + n * line + line * 0.12, 2.4, line * 0.76), 1.2, c.accent);
                }
                ink::draw(p, m, None);
            });
        })?;
        let at = rect((x * k).round(), (y * k).round(), (w * k).ceil(), (h * k).ceil());
        self.fresh.go(now, at, None)?;
        self.fresh.fade(now, 1.0, None)
    }
    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        places().0.into_iter().find(|(_, r)| r.offset(self.row.x, self.row.y).contains(x, y)).map(|h| h.0)
    }
    fn on_row(&self, x: f32, y: f32) -> bool {
        self.row.inset(-4.0, -4.0).contains(x, y)
    }
    /// Which part of the screen is ours: all of it, or only the row.
    fn region(&self, all: bool) {
        let r = if all { rect(0.0, 0.0, self.screen.w, self.screen.h) } else { self.row.scale(self.scale) };
        let q = if all { 0 } else { (HIGH / 2.0 * self.scale) as i32 };
        win::region(self.input, &[(r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, q)]);
    }
    /// Out of the way while something is drawn below it.
    fn dodge(&mut self, a: &App, on: bool) {
        let _ = self.bar.fade(Instant::now(), if on { 0.22 } else { 1.0 }, a.motion.follow());
        self.stage.commit();
    }
}
fn drop_it(s: Sketch) {
    let (show, input) = (s.show, s.input);
    win::visible(input, false);
    win::visible(show, false);
    drop(s);
    win::destroy(input);
    win::destroy(show);
}

impl App {
    fn with_sketch(&mut self, f: impl FnOnce(&mut App, &mut Sketch)) {
        if let Some(mut s) = self.board.take() {
            f(self, &mut s);
            self.board = Some(s);
        }
    }
    pub fn sketch_on(&self) -> bool {
        self.board.as_ref().is_some_and(|s| !s.gone)
    }
    pub fn toggle_sketch(&mut self) {
        if self.sketch_on() {
            return self.end_sketch();
        }
        if self.run.hands_off || self.snap.is_some() || self.mission.is_some() || self.cleaning.is_some() {
            return;
        }
        self.drop_ring();
        self.drop_sketch();
        self.close(false);
        self.hide_tip();
        if self.pens.tool == Tool::Select {
            self.pens.tool = Tool::Pen;
        }
        let Ok(mut s) = Sketch::new(self) else { return };
        if s.paint_bar(self).is_err() {
            return drop_it(s);
        }
        s.region(true);
        let now = Instant::now();
        let spring = self.motion.follow().map(|_| Spring::new(22.0, 0.78));
        let _ = s.bar.go(now, s.bar_at(if spring.is_some() { 60.0 } else { 0.0 }), None);
        let _ = s.bar.go(now, s.bar_at(0.0), spring);
        let _ = s.bar.fade(now, 1.0, self.motion.follow());
        s.stage.commit();
        for w in [s.show, s.input] {
            win::visible(w, true);
            win::raise(w);
        }
        self.board = Some(s);
        win::pointer(Look::Cross);
        self.board_keys(true);
        crate::uia::announce(self, tr("Drawing on the screen"));
    }
    /// The letters choose the tools while something can be drawn, and go to everybody else otherwise.
    fn board_keys(&mut self, on: bool) {
        self.cancel(Tick::Keys);
        let trial = self.deaf();
        let Some(s) = &mut self.board else { return };
        if !on {
            keys::take(0);
            if let Some(h) = s.before.take().filter(|h| wins::exists(*h)) {
                wins::front(h);
            }
        } else if s.writes || trial {
            keys::take(0);
            if win::in_front() != s.input {
                s.before.get_or_insert(wins::foreground());
                win::focus(s.input);
            }
        } else {
            if let Some(h) = s.before.take().filter(|h| wins::exists(*h)) {
                wins::front(h);
            }
            keys::take(KEYS);
            self.after(Tick::Keys, KEYS / 2);
        }
    }
    /// Still drawing, so the keys are still wanted.
    pub fn board_keys_again(&mut self) {
        if self.sketch_on() && self.pens.tool != Tool::Select {
            self.board_keys(true);
        }
    }
    /// Another program needs the screen and the keys; what is drawn stays.
    pub fn sketch_rests(&mut self) {
        if self.sketch_on() && self.pens.tool != Tool::Select {
            self.board_do(Hit::Tool(Tool::Select));
        }
    }
    /// Windows that come forward do not cover it.
    pub fn sketch_up(&self) {
        if let Some(s) = self.board.as_ref().filter(|s| !s.gone) {
            win::raise(s.show);
            win::raise(s.input);
        }
    }
    pub fn end_sketch(&mut self) {
        self.board_finish();
        self.board_keys(false);
        win::pointer(Look::Arrow);
        win::capture(None);
        let calm = self.motion.follow().map(|_| Spring::new(20.0, 1.0));
        let Some(s) = &mut self.board else { return };
        win::visible(s.input, false);
        if calm.is_none() {
            return self.drop_sketch();
        }
        s.gone = true;
        let now = Instant::now();
        let to = s.bar_at(40.0);
        let _ = s.bar.go(now, to, calm);
        for x in [&mut s.bar, &mut s.paper, &mut s.fresh].into_iter().chain(s.going.iter_mut().map(|g| &mut g.actor)).filter(|x| x.seen()) {
            let _ = x.fade(now, 0.0, calm);
        }
        s.stage.commit();
        self.cancel(Tick::Board);
        self.after(Tick::Board, 320);
    }
    pub fn drop_sketch(&mut self) {
        for t in [Tick::Board, Tick::Keys, Tick::Tidy] {
            self.cancel(t);
        }
        if let Some(s) = self.board.take() {
            if !s.gone {
                keys::take(0);
                win::pointer(Look::Arrow);
            }
            drop_it(s);
        }
    }
    /// What goes by itself goes now.
    pub fn board_tick(&mut self) {
        let Some(s) = &mut self.board else { return };
        if s.gone {
            return self.drop_sketch();
        }
        let now = Instant::now();
        let calm = self.motion.follow().map(|_| Spring::new(7.0, 1.0));
        s.going.retain(|g| !g.off || now < g.since + STAYS + GOES);
        for g in s.going.iter_mut().filter(|g| !g.off && now >= g.since + STAYS) {
            g.off = true;
            let _ = g.actor.fade(now, 0.0, calm);
        }
        s.stage.commit();
        let next = s.going.iter().map(|g| g.since + STAYS + if g.off { GOES } else { Duration::ZERO }).min();
        match next {
            Some(t) => self.at(Tick::Board, t),
            None => self.with_sketch(|a, s| {
                let _ = s.paint_bar(a);
                s.stage.commit();
            }),
        }
    }
    /// The pointer has been still for a moment, with the button down.
    pub fn board_tidy(&mut self) {
        self.with_sketch(|a, s| {
            if !s.draws || s.neat {
                return;
            }
            let Some(m) = &mut s.live else { return };
            let new = match &m.shape {
                Shape::Pen(v) => tidy(v),
                Shape::Marker(v) => tidy(v).and_then(|t| if let Shape::Line(a, b) = t { Some(Shape::Marker(vec![a, b])) } else { None }),
                _ => None,
            };
            if let Some(n) = new {
                m.shape = n;
                s.neat = true;
                let _ = s.paint_live(a);
                // A short breath says that something has happened.
                if a.motion.follow().is_some() {
                    let now = Instant::now();
                    let _ = s.fresh.fade(now, 0.45, None);
                    let _ = s.fresh.fade(now, 1.0, Some(Spring::new(16.0, 1.0)));
                }
                s.stage.commit();
            }
        });
    }
    /// What was being drawn or written is done.
    fn board_finish(&mut self) {
        self.cancel(Tick::Tidy);
        let fades = self.pens.fades;
        let mut later = false;
        let mut wrote = false;
        self.with_sketch(|a, s| {
            wrote = std::mem::take(&mut s.writes);
            (s.draws, s.neat) = (false, false);
            let Some(m) = s.live.take().filter(|m| !m.empty()) else {
                let _ = s.fresh.fade(Instant::now(), 0.0, None);
                s.stage.commit();
                return;
            };
            if fades {
                s.live = Some(m);
                let _ = s.paint_live(a);
                s.live = None;
                if let Ok(mut fresh) = s.stage.actor((8.0, 8.0)) {
                    std::mem::swap(&mut fresh, &mut s.fresh);
                    s.going.push(Going { actor: fresh, since: Instant::now(), off: false });
                    later = true;
                }
            } else {
                s.sheet.add(m);
                let _ = s.paint_paper();
                let _ = s.fresh.fade(Instant::now(), 0.0, None);
            }
            let _ = s.paint_bar(a);
            s.stage.commit();
        });
        if later {
            self.after(Tick::Board, STAYS.as_millis() as u64);
        }
        if wrote {
            self.board_keys(self.pens.tool != Tool::Select);
        }
    }
    fn board_do(&mut self, h: Hit) {
        if self.board.as_ref().is_some_and(|s| s.writes) && !matches!(h, Hit::Color(_) | Hit::Width(_)) {
            self.board_finish();
        }
        match h {
            Hit::Done => return self.end_sketch(),
            Hit::Tool(t) => {
                let was = std::mem::replace(&mut self.pens.tool, t);
                let draws = t != Tool::Select;
                if let Some(s) = self.board.as_ref().filter(|_| (was != Tool::Select) != draws) {
                    s.region(draws);
                    self.board_keys(draws);
                }
                crate::uia::announce(self, name(h));
            }
            Hit::Color(i) => self.pens.color = i,
            Hit::Width(i) => self.pens.width = i,
            Hit::Fades => self.pens.fades ^= true,
            Hit::Undo => self.with_sketch(|_, s| {
                s.sheet.undo();
                let _ = s.paint_paper();
            }),
            Hit::Clear => self.with_sketch(|a, s| {
                let now = Instant::now();
                let calm = a.motion.follow().map(|_| Spring::new(18.0, 1.0));
                if !s.sheet.marks().is_empty() {
                    s.sheet.note();
                    while !s.sheet.marks().is_empty() {
                        s.sheet.take(0);
                    }
                    if let Ok(mut old) = s.stage.actor((8.0, 8.0)) {
                        std::mem::swap(&mut old, &mut s.paper);
                        s.going.push(Going { actor: old, since: now, off: false });
                    }
                }
                for g in &mut s.going {
                    (g.off, g.since) = (true, now.checked_sub(STAYS).unwrap_or(now));
                    let _ = g.actor.fade(now, 0.0, calm);
                }
            }),
        }
        if h == Hit::Clear {
            self.after(Tick::Board, GOES.as_millis() as u64);
        }
        let (pens, sh) = (self.pens, self.gfx.clone());
        self.with_sketch(|a, s| {
            if let Some(m) = s.live.as_mut().filter(|_| s.writes) {
                m.color = pens.color;
                m.width = SIZES[pens.width];
                if let Shape::Text(_, t, size) = &mut m.shape {
                    *size = ink::measure(&sh.shared, t, m.width);
                }
                let _ = s.paint_live(a);
            }
            let _ = s.paint_bar(a);
            s.stage.commit();
        });
    }
    /// A key, whoever it came from. Letters of a text come another way.
    pub fn board_key(&mut self, vk: u16, shift: bool) {
        let k = VIRTUAL_KEY(vk);
        if self.board.as_ref().is_some_and(|s| s.writes) {
            let ctrl = win::held(VK_CONTROL);
            return match k {
                VK_ESCAPE => self.board_finish(),
                VK_RETURN if !shift => self.board_finish(),
                VK_RETURN => self.board_write(|t| t.push('\n')),
                VK_BACK if ctrl => self.board_write(|t| {
                    let n = t.trim_end().rfind(char::is_whitespace).map_or(0, |i| i + 1);
                    t.truncate(n);
                }),
                VK_BACK => self.board_write(|t| _ = t.pop()),
                _ => {}
            };
        }
        let h = match k {
            VK_ESCAPE => Hit::Done,
            VK_V | VK_SPACE => Hit::Tool(Tool::Select),
            VK_P => Hit::Tool(Tool::Pen),
            VK_H | VK_M => Hit::Tool(Tool::Marker),
            VK_A => Hit::Tool(Tool::Arrow),
            VK_L => Hit::Tool(Tool::Line),
            VK_R | VK_B => Hit::Tool(Tool::Box),
            VK_O => Hit::Tool(Tool::Oval),
            VK_T => Hit::Tool(Tool::Text),
            VK_F => Hit::Fades,
            VK_Z | VK_BACK => Hit::Undo,
            VK_C | VK_DELETE => Hit::Clear,
            VK_OEM_4 => Hit::Width(self.pens.width.saturating_sub(1)),
            VK_OEM_6 => Hit::Width((self.pens.width + 1).min(2)),
            _ if (VK_1.0..VK_1.0 + COLORS as u16).contains(&vk) => Hit::Color((vk - VK_1.0) as usize),
            _ => return,
        };
        self.board_do(h);
    }
    fn board_write(&mut self, f: impl FnOnce(&mut String)) {
        let gfx = self.gfx.clone();
        self.with_sketch(|a, s| {
            if let Some(Mark { shape: Shape::Text(_, t, size), width, .. }) = &mut s.live {
                f(t);
                *size = ink::measure(&gfx.shared, t, *width);
            }
            let _ = s.paint_live(a);
            s.stage.commit();
        });
    }
    fn board_press(&mut self, at: At) {
        if self.board.as_ref().is_some_and(|s| s.writes) {
            // A click beside it ends the text, and nothing else.
            return self.board_finish();
        }
        let (pens, gfx) = (self.pens, self.gfx.clone());
        let shape = match pens.tool {
            Tool::Pen => Shape::Pen(vec![at]),
            Tool::Marker => Shape::Marker(vec![at]),
            Tool::Arrow => Shape::Arrow(at, at),
            Tool::Line => Shape::Line(at, at),
            Tool::Box => Shape::Box(at, at),
            Tool::Oval => Shape::Oval(at, at),
            Tool::Text => {
                let s = ink::measure(&gfx.shared, "", SIZES[pens.width]);
                Shape::Text((at.0, at.1 - s.1 / 2.0), String::new(), s)
            }
            _ => return,
        };
        let writes = pens.tool == Tool::Text;
        let width = match pens.tool {
            Tool::Text => SIZES[pens.width],
            Tool::Marker => WIDTHS[pens.width] * 4.0,
            _ => WIDTHS[pens.width],
        };
        self.with_sketch(|a, s| {
            s.live = Some(Mark { shape, color: pens.color, width });
            (s.draws, s.writes, s.neat) = (!writes, writes, false);
            let _ = s.paint_live(a);
            if s.draws {
                win::capture(Some(s.input));
                s.dodge(a, true);
            }
            s.stage.commit();
        });
        if writes {
            self.board_keys(true);
        }
    }
    pub fn sketch_event(&mut self, e: &Ev) -> bool {
        let Some(s) = self.board.as_mut().filter(|s| !s.gone) else { return false };
        let mine = s.input;
        let k = s.scale;
        let there = |x: i32, y: i32| (x as f32 / k, y as f32 / k);
        match *e {
            Ev::Move(h, x, y) if h == mine => {
                let at = there(x, y);
                if s.draws {
                    let (even, neat) = (keys::held(VK_SHIFT), s.neat);
                    let was = s.live.clone();
                    if let Some(m) = &mut s.live {
                        // A shape that was made tidy is pulled larger or smaller from here on.
                        if !(neat && matches!(m.shape, Shape::Marker(_))) {
                            m.draw(at, even);
                        }
                    }
                    if s.live != was {
                        self.with_sketch(|a, s| {
                            let _ = s.paint_live(a);
                            s.stage.commit();
                        });
                        self.later(Tick::Tidy, STILL);
                    }
                    return true;
                }
                let (lit, on) = (s.hit(at.0, at.1), s.on_row(at.0, at.1));
                win::pointer(match self.pens.tool {
                    _ if on => Look::Arrow,
                    Tool::Select => Look::Arrow,
                    Tool::Text => Look::Text,
                    _ => Look::Cross,
                });
                self.board_light(lit);
                true
            }
            Ev::Leave(h) if h == mine => {
                self.board_light(None);
                true
            }
            Ev::Press(h, b, x, y) if h == mine => {
                let at = there(x, y);
                if s.on_row(at.0, at.1) {
                    s.press = s.hit(at.0, at.1);
                } else if b == Button::Left {
                    self.board_press(at);
                }
                true
            }
            Ev::Release(h, b, x, y) if h == mine => {
                let at = there(x, y);
                if s.draws && b == Button::Left {
                    win::capture(None);
                    self.board_finish();
                    self.with_sketch(|a, s| s.dodge(a, false));
                } else if let Some(p) = s.press.take() {
                    if s.hit(at.0, at.1) == Some(p) {
                        self.board_do(p);
                    }
                }
                true
            }
            Ev::Wheel(h, by, ..) if h == mine => {
                // Thicker or thinner, without a way to the row.
                let n = self.pens.width as i32 + by.signum();
                if (0..3).contains(&n) {
                    self.board_do(Hit::Width(n as usize));
                }
                true
            }
            Ev::Key(key) if win::in_front() == mine => {
                self.board_key(key, win::held(VK_SHIFT));
                true
            }
            Ev::Char(c) if win::in_front() == mine => {
                if s.writes && !c.is_control() {
                    self.board_write(|t| t.push(c));
                }
                true
            }
            Ev::Active(h, on) if h == mine => {
                if !on && s.writes {
                    // Somebody else has the keyboard now, and keeps it.
                    s.before = None;
                    self.board_finish();
                }
                true
            }
            Ev::Display => {
                self.drop_sketch();
                false
            }
            _ => false,
        }
    }
    fn board_light(&mut self, to: Option<Hit>) {
        self.with_sketch(|a, s| {
            if s.lit != to {
                s.lit = to;
                let _ = s.paint_bar(a);
                s.stage.commit();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_tool_has_a_place_of_its_own() {
        let (all, lines, w) = places();
        assert!(all.windows(2).all(|p| p[0].1.right() <= p[1].1.x + 0.01));
        assert_eq!((all.len(), lines.len()), (TOOLS.len() + COLORS + 3 + 3 + 1, 4));
        assert!(all.last().unwrap().1.right() + 8.0 <= w + 0.01, "{w}");
        // The narrowest there is: 1280 points across at 150 %.
        assert!(w <= 1280.0 / 1.5 - 16.0, "{w}");
        // One letter for each.
        let mut keys: Vec<_> = all.iter().map(|h| letter(h.0)).filter(|l| !l.is_empty()).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n);
    }
}

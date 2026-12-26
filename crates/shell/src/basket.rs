//! A small shelf right beside the pointer: files that are shaken while they are dragged find it there. Whatever is let go
//! on it stays until all of it is taken somewhere else.
use crate::app::{App, Tick};
use crate::files::kit::style;
use crate::icons::SHELF;
use crate::ui::g;
use crate::win::{self, Button, Ev};
use rancor_compose::{Actor, Align, Bitmap, Stage};
use rancor_core::color::Color;
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use rancor_motion::Spring;
use rancor_platform::util;
use std::rc::Rc;
use std::time::Instant;
use windows::core::Result;

const SIZE: (f32, f32) = (176.0, 138.0);
/// Room for its shadow.
const PAD: f32 = 34.0;
const ALL: (f32, f32) = (SIZE.0 + 2.0 * PAD, SIZE.1 + 2.0 * PAD);
const ROUND: f32 = 26.0;
/// What the pointer has in the hand when all of it is dragged out.
pub const HAND: u64 = u64::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Shut,
    /// It can be pulled around by this.
    Grip,
    /// What can be done with them?
    Ring,
    Files,
}
struct Press {
    on: Hit,
    /// On the window, and where that was, on the desktop.
    at: (i32, i32),
    win: (i32, i32),
    moved: bool,
}
pub struct Basket {
    show: isize,
    input: isize,
    stage: Stage,
    face: Actor,
    scale: f32,
    at: (i32, i32),
    pub files: Vec<String>,
    lit: Option<Hit>,
    /// Something is held over it.
    over: bool,
    press: Option<Press>,
    /// Its own files were let go on it again.
    back: bool,
    gone: bool,
}
fn buttons() -> [(Hit, Rect); 3] {
    [(Hit::Shut, rect(8.0, 8.0, 24.0, 24.0)), (Hit::Ring, rect(SIZE.0 - 32.0, 8.0, 24.0, 24.0)), (Hit::Grip, rect(40.0, 0.0, SIZE.0 - 80.0, 26.0))]
}
impl Basket {
    fn new(a: &App, near: (i32, i32)) -> Result<Basket> {
        let on = util::monitor_at(near.0, near.1);
        let s = a.screens.iter().find(|s| s.m.id == on).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let (w, h) = ((ALL.0 * k).ceil() as i32, (ALL.1 * k).ceil() as i32);
        let inside = |v: i32, from: i32, all: i32, n: i32| v.clamp(from, (from + all - n).max(from));
        let off = ((16.0 - PAD) * k) as i32;
        let at = (inside(near.0 + off, m.x, m.w, w), inside(near.1 + off, m.y, m.h, h));
        let (show, input) = win::pair(at.0, at.1, w, h, true)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, show)?;
            let face = stage.actor((8.0, 8.0))?;
            Result::Ok(Basket { show, input, stage, face, scale: k, at, files: vec![], lit: None, over: false, press: None, back: false, gone: false })
        })();
        let b: Basket = made.inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })?;
        let p = |v: f32| (v * k) as i32;
        win::region(input, &[(p(PAD), p(PAD), p(PAD + SIZE.0), p(PAD + SIZE.1), p(ROUND))]);
        crate::drop::accept_all(input);
        Ok(b)
    }
    fn whole(&self, by: f32) -> Rect {
        let (w, h) = (ALL.0 * self.scale, ALL.1 * self.scale);
        rect(w * (1.0 - by) / 2.0, h * (1.0 - by) / 2.0, w * by, h * by)
    }
    fn paint(&mut self, a: &App) -> Result<()> {
        let (c, k, lit) = (&a.st.pal, self.scale, self.lit);
        let pics: Vec<Option<Rc<Bitmap>>> = self.files.iter().rev().take(3).map(|f| a.st.icons.borrow().get(&format!("{SHELF}{f}")).cloned().flatten()).collect();
        let (files, over) = (&self.files, self.over);
        self.stage.paint(&mut self.face, ALL, k, |p| {
            let r = rect(PAD, PAD, SIZE.0, SIZE.1);
            for i in 0..14 {
                let by = 24.0 - i as f32 * 1.7;
                p.fill(r.offset(0.0, 5.0).inset(-by, -by), ROUND + by, Color::BLACK.alpha(if c.dark { 0.022 } else { 0.012 }));
            }
            p.fill(r, ROUND, crate::snap::plate(c));
            p.stroke_gradient(r.inset(0.5, 0.5), ROUND, 1.0, &[(0.0, c.text.alpha(0.24)), (1.0, c.text.alpha(0.07))], false);
            p.inner(r, |p| {
                if over {
                    p.fill(p.area().inset(3.0, 3.0), ROUND - 3.0, c.accent.alpha(0.16));
                    p.stroke(p.area().inset(4.0, 4.0), ROUND - 4.0, 1.6, c.accent.alpha(0.9));
                }
                p.fill(rect(SIZE.0 / 2.0 - 13.0, 8.0, 26.0, 3.5), 1.75, c.text.alpha(if lit == Some(Hit::Grip) { 0.45 } else { 0.2 }));
                for (h, b) in buttons() {
                    let glyph = match h {
                        Hit::Shut => g::CLOSE,
                        Hit::Ring if !files.is_empty() => g::MORE,
                        _ => continue,
                    };
                    p.circle(b.cx(), b.cy(), 12.0, c.text.alpha(if lit == Some(h) { 0.18 } else { 0.08 }));
                    p.icon(glyph, b, if h == Hit::Shut { 9.0 } else { 12.0 }, c.text.alpha(if lit == Some(h) { 1.0 } else { 0.7 }));
                }
                if files.is_empty() {
                    p.icon(g::SHELF, rect(0.0, 40.0, SIZE.0, 34.0), 26.0, c.dim);
                    return p.text(tr("Drop files here"), rect(8.0, 84.0, SIZE.0 - 16.0, 20.0), style(12.5, 550, c.dim, Align::Center));
                }
                let n = pics.len();
                for (i, b) in pics.iter().enumerate().rev() {
                    // The last one lies on top and straight, the others look out from under it.
                    let (dx, turn) = [(0.0, 0.0), (-20.0, -7.0), (20.0, 7.0)][i];
                    let small = if i == 0 { 64.0 } else { 56.0 };
                    // Alone it may be as wide as there is room.
                    let wide = if n == 1 { 116.0 } else { small };
                    let q = rect(SIZE.0 / 2.0 - wide / 2.0 + if n == 1 { 0.0 } else { dx }, 35.0 + (64.0 - small) / 2.0, wide, small);
                    p.turned(turn, (q.cx(), q.cy()), |p| match b {
                        Some(b) => p.image_fit(b, q, 1.0),
                        None => p.icon(g::FILE, q, 38.0, c.dim),
                    });
                }
                let t = crate::ring::called(files);
                p.text(&t, rect(12.0, 106.0, SIZE.0 - 24.0, 18.0), style(12.0, 600, c.text, Align::Center));
            });
        })?;
        self.stage.commit();
        Ok(())
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        let (x, y) = (x as f32 / self.scale - PAD, y as f32 / self.scale - PAD);
        buttons().into_iter().find(|b| b.1.contains(x, y)).map_or(Hit::Files, |b| b.0)
    }
}
fn gone(b: Basket) {
    let (show, input) = (b.show, b.input);
    crate::drop::refuse(input);
    win::visible(input, false);
    win::visible(show, false);
    drop(b);
    win::destroy(input);
    win::destroy(show);
}

impl App {
    fn with_basket(&mut self, f: impl FnOnce(&mut App, &mut Basket)) {
        if let Some(mut b) = self.basket.take() {
            f(self, &mut b);
            self.basket = Some(b);
        }
    }
    pub fn paint_basket(&mut self) {
        self.with_basket(|a, b| {
            let _ = b.paint(a);
        });
    }
    pub fn toggle_basket(&mut self) {
        match &self.basket {
            Some(b) if !b.gone => self.end_basket(),
            _ => self.open_basket(util::cursor()),
        }
    }
    fn open_basket(&mut self, near: (i32, i32)) {
        if self.run.hands_off {
            return;
        }
        if self.basket.as_ref().is_some_and(|b| b.gone) {
            self.drop_basket();
        }
        if self.basket.is_some() {
            return;
        }
        let Ok(mut b) = Basket::new(self, near) else { return };
        let now = Instant::now();
        if b.paint(self).is_err() {
            return gone(b);
        }
        let spring = self.motion.follow().map(|_| Spring::new(24.0, 0.76));
        let _ = b.face.go(now, b.whole(if spring.is_some() { 0.7 } else { 1.0 }), None);
        let _ = b.face.go(now, b.whole(1.0), spring);
        let _ = b.face.fade(now, 1.0, self.motion.follow());
        b.stage.commit();
        for w in [b.show, b.input] {
            win::visible(w, true);
            win::raise(w);
        }
        self.basket = Some(b);
    }
    /// These lie on it now.
    pub fn basket_add(&mut self, files: Vec<String>) {
        self.open_basket(util::cursor());
        let Some(b) = &mut self.basket else { return };
        if files == b.files {
            b.back = true;
        }
        for f in files {
            if !b.files.contains(&f) {
                self.st.wanted.borrow_mut().insert(format!("{SHELF}{f}"));
                b.files.push(f);
            }
        }
        self.dirty |= crate::views::topic::ICONS;
        self.paint_basket();
    }
    /// Dragged files are being shaken.
    pub fn shaken_hand(&mut self) {
        if self.st.cfg.ring.shake && self.basket.as_ref().is_none_or(|b| b.gone) && self.taking.is_none() {
            self.ring_catch_for(true);
        }
    }
    /// There are files on the pointer: it comes out beside them.
    pub fn basket_comes(&mut self) {
        self.open_basket(util::cursor());
    }
    /// All of them were taken somewhere.
    pub fn basket_taken(&mut self) {
        match &mut self.basket {
            Some(b) if b.back => b.back = false,
            _ => self.end_basket(),
        }
    }
    pub fn end_basket(&mut self) {
        let calm = self.motion.follow().map(|_| Spring::new(32.0, 1.0));
        let Some(b) = &mut self.basket else { return };
        if calm.is_none() {
            return self.drop_basket();
        }
        b.gone = true;
        win::visible(b.input, false);
        let now = Instant::now();
        let to = b.whole(0.8);
        let _ = b.face.go(now, to, calm);
        let _ = b.face.fade(now, 0.0, calm);
        b.stage.commit();
        self.after(Tick::Basket, 240);
    }
    pub fn drop_basket(&mut self) {
        self.cancel(Tick::Basket);
        if let Some(b) = self.basket.take() {
            gone(b);
        }
    }
    pub fn basket_event(&mut self, e: &Ev) -> bool {
        let Some(b) = &mut self.basket else { return false };
        let mine = b.input;
        match *e {
            Ev::Move(h, x, y) if h == mine => {
                let far = |p: &Press| (x - p.at.0).abs().max((y - p.at.1).abs()) as f32 > 5.0 * b.scale;
                let hit = b.hit(x, y);
                match &mut b.press {
                    Some(p) if p.on == Hit::Grip => {
                        let (cx, cy) = util::cursor();
                        b.at = (cx - p.at.0, cy - p.at.1);
                        let _ = p.win;
                        for w in [b.show, b.input] {
                            win::carry(w, b.at.0, b.at.1);
                        }
                    }
                    Some(p) if matches!(p.on, Hit::Files | Hit::Ring) && !p.moved && far(p) && !b.files.is_empty() => {
                        p.moved = true;
                        let (files, k) = (b.files.clone(), b.scale);
                        b.press = None;
                        win::capture(None);
                        self.take_files(HAND, files, k);
                    }
                    Some(_) => {}
                    None if b.lit != Some(hit) => {
                        b.lit = Some(hit);
                        self.paint_basket();
                    }
                    None => {}
                }
                true
            }
            Ev::Leave(h) if h == mine => {
                b.lit = None;
                self.paint_basket();
                true
            }
            Ev::Press(h, button, x, y) if h == mine => {
                if button == Button::Left {
                    b.press = Some(Press { on: b.hit(x, y), at: (x, y), win: b.at, moved: false });
                    win::capture(Some(mine));
                } else if !b.files.is_empty() {
                    let files = b.files.clone();
                    self.ring_for(files);
                }
                true
            }
            Ev::Release(h, _, x, y) if h == mine => {
                win::capture(None);
                let hit = b.hit(x, y);
                let files = b.files.clone();
                match b.press.take().filter(|p| p.on == hit) {
                    Some(p) if p.on == Hit::Shut => self.end_basket(),
                    Some(p) if matches!(p.on, Hit::Ring | Hit::Files) && !files.is_empty() => self.ring_for(files),
                    _ => {}
                }
                true
            }
            Ev::Drag(h, at) if h == mine => {
                let over = at.is_some();
                if over != b.over {
                    b.over = over;
                    self.paint_basket();
                }
                true
            }
            Ev::Drop(h, ref files, ref text, _) if h == mine => {
                b.over = false;
                match text {
                    Some(t) if files.is_empty() => self.keep(rancor_core::stash::StashKind::Text(t.clone())),
                    _ => self.basket_add(files.clone()),
                }
                self.paint_basket();
                true
            }
            Ev::Wheel(h, ..) if h == mine => true,
            Ev::Display => {
                self.drop_basket();
                false
            }
            _ => false,
        }
    }
}

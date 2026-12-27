//! A film or a sound being changed in the preview: which part of it stays, how fast it goes, what is cut off its edges,
//! and where it comes closer. Everything is seen at once; the file is only read.
use super::kit::{self, spot, style, Pane};
use super::look::Act;
use super::win::Stage;
use super::Env;
use crate::ui::g;
use rancor_compose::{Align, Layer, Painter};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::tr;
use rancor_core::marks::{edges, pulled, At, Edges};
use rancor_core::media::{self, Order, Part, Zoom};
use rancor_core::order::Order as _;
use rancor_core::{date, rect, Rect};
use windows::core::Result;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Crop,
    Turn,
    Speed(f32),
    Mute,
    /// Come closer at this moment.
    Zoom,
    /// Take hold of one of those: its middle, its beginning or its end.
    Take(usize, i8),
}
const SPEEDS: [f32; 6] = [0.5, 1.0, 1.25, 1.5, 2.0, 4.0];
const LEAST: f64 = 0.8;

#[derive(Clone, Copy)]
enum Grab {
    Crop(Edges, Rect, At),
    /// The frame of a zoom, and where in it the pointer is.
    Frame(At),
    Zoom(usize, i8, f64),
}

pub struct Reel {
    pub from: f32,
    pub until: f32,
    /// What stays of the picture, as parts of it as it is seen.
    pub crop: Rect,
    pub turn: u8,
    pub speed: f32,
    pub mute: bool,
    pub zooms: Vec<Zoom>,
    pub chosen: Option<usize>,
    pub cropping: bool,
    video: bool,
    grab: Option<Grab>,
    pub guide: Layer,
    /// Where the whole picture is in the window, or would be.
    pub place: Rect,
    /// The line of the time, and how long all of it is.
    line: Rect,
    length: f32,
}
const ALL: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

/// A part of the picture as it is seen, as one of the picture in the file.
fn own(r: Rect, turn: u8) -> Rect {
    match turn % 4 {
        0 => r,
        1 => rect(r.y, 1.0 - r.x - r.w, r.h, r.w),
        2 => rect(1.0 - r.x - r.w, 1.0 - r.y - r.h, r.w, r.h),
        _ => rect(1.0 - r.y - r.h, r.x, r.h, r.w),
    }
}
fn is_all(r: Rect) -> bool {
    r.x < 0.004 && r.y < 0.004 && r.w > 0.992 && r.h > 0.992
}

impl Reel {
    pub fn new(e: &Env, video: bool, length: f32, zooms: Vec<Zoom>) -> Result<Reel> {
        Ok(Reel {
            from: 0.0,
            until: length,
            crop: ALL,
            turn: 0,
            speed: 1.0,
            mute: false,
            zooms,
            chosen: None,
            cropping: false,
            video,
            grab: None,
            guide: e.gfx.layer()?,
            place: Rect::default(),
            line: Rect::default(),
            length,
        })
    }
    /// How much of the window the tools take at its lower edge.
    pub fn high(&self) -> f32 {
        110.0 + if self.zooms.is_empty() { 0.0 } else { 30.0 }
    }
    pub fn changed(&self) -> bool {
        self.only_cut() || !self.whole()
    }
    fn whole(&self) -> bool {
        is_all(self.crop) && self.turn == 0 && self.speed == 1.0 && !self.mute && self.zooms.is_empty()
    }
    /// Nothing but the ends is different, so the film can stay as good as it is.
    pub fn only_cut(&self) -> bool {
        self.whole() && (self.from > 0.01 || self.until < self.length - 0.01)
    }
    /// What is to be made of it.
    pub fn order(&self, path: &str, kind: media::Kind) -> Order {
        let until = if self.until >= self.length - 0.01 { 0.0 } else { self.until as f64 };
        let c = own(self.crop, self.turn);
        Order {
            parts: vec![Part { path: path.into(), from: self.from as f64, until }],
            kind,
            crop: (!is_all(self.crop)).then_some([c.x, c.y, c.w, c.h]),
            turn: self.turn,
            speed: self.speed,
            mute: self.mute,
            zooms: self.zooms.clone(),
            ..Default::default()
        }
    }
    /// Which part of the picture is to be seen at that moment.
    pub fn seen(&self, at: f32, on: bool) -> Rect {
        if self.cropping {
            return ALL;
        }
        if self.zooms.is_empty() || (self.chosen.is_some() && !on) {
            return self.crop;
        }
        let v = media::view(&self.zooms, at as f64);
        let c = self.crop;
        rect(c.x + v.x * c.w, c.y + v.y * c.h, v.w * c.w, v.h * c.h)
    }
    /// It moves by itself while it plays.
    pub fn lively(&self) -> bool {
        !self.zooms.is_empty() && !self.cropping
    }

    pub fn act(&mut self, d: Do, at: f32) {
        match d {
            Do::Crop => {
                self.cropping = !self.cropping;
                self.chosen = None;
            }
            Do::Turn => {
                let r = self.crop;
                self.turn = (self.turn + 1) % 4;
                self.crop = rect(1.0 - r.y - r.h, r.x, r.h, r.w);
                self.zooms.iter_mut().for_each(|z| (z.x, z.y) = (1.0 - z.y, z.x));
            }
            Do::Speed(s) => self.speed = s,
            Do::Mute => self.mute = !self.mute,
            Do::Zoom => {
                self.cropping = false;
                let all = self.length as f64;
                // After the one it would lie on, if there is room.
                let last = (self.until as f64 - 2.0).max(self.from as f64);
                let mut from = (at as f64).clamp(self.from as f64, last);
                for z in &self.zooms {
                    if from + 0.3 > z.from && from < z.until {
                        from = z.until;
                    }
                }
                let next = self.zooms.iter().map(|z| z.from).filter(|f| *f >= from).fold(all, f64::min);
                let until = (from + 2.5).min(next);
                if until - from >= LEAST {
                    self.zooms.push(Zoom { from, until, x: 0.5, y: 0.5, by: 1.8 });
                    self.zooms.order_by(|a, b| a.from.total_cmp(&b.from));
                    self.chosen = self.zooms.iter().position(|z| z.from == from);
                }
            }
            Do::Take(i, side) => self.take(i, side, 0.0),
        }
    }
    pub fn take(&mut self, i: usize, side: i8, x: f32) {
        let Some(z) = self.zooms.get(i) else { return };
        (self.chosen, self.cropping) = (Some(i), false);
        let t = self.time(x);
        self.grab = Some(Grab::Zoom(i, side, t - if side == 1 { z.until } else { z.from }));
    }
    /// The chosen one goes. `false`: there is none.
    pub fn remove(&mut self) -> bool {
        let Some(i) = self.chosen.take().filter(|i| *i < self.zooms.len()) else { return false };
        self.zooms.remove(i);
        true
    }
    pub fn drags(&self) -> bool {
        self.grab.is_some()
    }
    pub fn release(&mut self) {
        self.grab = None;
    }
    fn time(&self, x: f32) -> f64 {
        ((x - self.line.x) / self.line.w.max(1.0) * self.length) as f64
    }
    /// The part a zoom shows, in the window. The whole picture that stays is at `place` then.
    fn frame(&self, i: usize) -> Rect {
        let z = self.zooms[i];
        let (p, s) = (self.place, 1.0 / z.by);
        let at = |c: f32| (c - s / 2.0).clamp(0.0, 1.0 - s);
        rect(p.x + at(z.x) * p.w, p.y + at(z.y) * p.h, s * p.w, s * p.h)
    }
    /// Pressed on the picture. `false`: it means nothing there.
    pub fn press(&mut self, x: f32, y: f32) -> bool {
        let p = self.place;
        if self.cropping {
            let r = rect(p.x + self.crop.x * p.w, p.y + self.crop.y * p.h, self.crop.w * p.w, self.crop.h * p.h);
            self.grab = edges(r, (x, y), 12.0).map(|e| Grab::Crop(e, r, (x, y)));
            return true;
        }
        if let Some(i) = self.chosen {
            let r = self.frame(i);
            let hold = if r.contains(x, y) { (x - r.cx(), y - r.cy()) } else { (0.0, 0.0) };
            self.grab = Some(Grab::Frame(hold));
            self.moved(x, y);
            return true;
        }
        false
    }
    pub fn moved(&mut self, x: f32, y: f32) {
        let p = self.place;
        match self.grab {
            Some(Grab::Crop(e, was, at)) => {
                let r = pulled(was.offset(-p.x, -p.y), e, (x - at.0, y - at.1), (p.w, p.h), 24.0);
                self.crop = rect(r.x / p.w, r.y / p.h, r.w / p.w, r.h / p.h);
            }
            Some(Grab::Frame(hold)) => {
                if let Some(z) = self.chosen.and_then(|i| self.zooms.get_mut(i)) {
                    let half = 0.5 / z.by;
                    let at = |v: f32| v.clamp(half, 1.0 - half);
                    (z.x, z.y) = (at((x - hold.0 - p.x) / p.w), at((y - hold.1 - p.y) / p.h));
                }
            }
            Some(Grab::Zoom(i, side, off)) => {
                let t = self.time(x) - off;
                let before = if i > 0 { self.zooms[i - 1].until } else { 0.0 };
                let after = self.zooms.get(i + 1).map_or(self.length as f64, |z| z.from);
                let z = &mut self.zooms[i];
                match side {
                    -1 => z.from = t.max(before).min(z.until - LEAST),
                    1 => z.until = t.min(after).max(z.from + LEAST),
                    _ => {
                        let long = z.until - z.from;
                        z.from = t.min(after - long).max(before);
                        z.until = z.from + long;
                    }
                }
            }
            None => {}
        }
    }
    /// The wheel over the picture brings the chosen one closer.
    pub fn wheel(&mut self, d: i32) -> bool {
        let Some(z) = self.chosen.filter(|_| !self.cropping).and_then(|i| self.zooms.get_mut(i)) else { return false };
        z.by = (z.by * 1.0012f32.powi(d)).clamp(1.2, 5.0);
        let half = 0.5 / z.by;
        (z.x, z.y) = (z.x.clamp(half, 1.0 - half), z.y.clamp(half, 1.0 - half));
        true
    }
    /// What can be done now, in words.
    pub fn says(&self) -> String {
        if self.cropping {
            return tr("Pull the corners").into();
        }
        if self.chosen.is_some() {
            return tr("Drag to move, scroll to zoom, Delete to remove").into();
        }
        let long = (self.until - self.from) / self.speed;
        format!("{} – {}  ·  {}", date::countdown(self.from as i64), date::countdown(self.until as i64), date::countdown(long.round() as i64))
    }

    /// What lies on the picture.
    pub fn paint_guide(&self, s: &Stage, c: &Palette, on: bool) -> Result<()> {
        let frame = self.chosen.filter(|i| !on && *i < self.zooms.len());
        let shown = self.cropping || frame.is_some();
        self.guide.visual.SetOpacity(shown as u8 as f32)?;
        if !shown {
            return Ok(());
        }
        let p = self.place;
        let r = match frame {
            Some(i) if !self.cropping => self.frame(i),
            _ => rect(p.x + self.crop.x * p.w, p.y + self.crop.y * p.h, self.crop.w * p.w, self.crop.h * p.h),
        };
        let cropping = self.cropping;
        self.guide.paint(s.w, s.hgt, s.scale, |q| shaded(q, p, r, cropping, c.accent))
    }
    pub fn paint_bar(&mut self, bar: &mut Pane<Act>, s: &Stage, c: &Palette, at: f32, on: bool) -> Result<()> {
        let bw = (s.w - 32.0).min(760.0);
        let bh = self.high() - 18.0;
        let b = rect((s.w - bw) / 2.0, s.hgt - bh - 12.0, bw, bh);
        let length = self.length.max(0.001);
        let t = rect(b.x + 104.0, b.y + 24.0 - 2.5, bw - 104.0 - 62.0, 5.0);
        self.line = t;
        let video = self.video;
        let c = if video { Palette::new(true, c.accent, 0.5) } else { *c };
        bar.paint(s, b, |p, v| {
            p.fill(b, 22.0, if video { rgb(0x1c1c1f).alpha(0.94) } else { c.well });
            p.stroke_gradient(b.inset(0.5, 0.5), 22.0, 1.0, &[(0.0, Color::WHITE.alpha(0.25)), (1.0, Color::WHITE.alpha(0.08))], false);
            let play = rect(b.x + 8.0, b.y + 6.0, 36.0, 36.0);
            p.icon(if on { g::PAUSE } else { g::PLAY }, play, 16.0, c.text);
            spot(v, play, 18.0, Act::Play);
            p.text(&date::countdown(at as i64), rect(play.right() + 2.0, play.y, 46.0, 36.0), style(12.0, 500, c.dim, Align::Center));
            p.text(&date::countdown(length as i64), rect(b.right() - 56.0, play.y, 46.0, 36.0), style(12.0, 500, c.dim, Align::Center));
            let x = |s: f32| t.x + t.w * (s / length).clamp(0.0, 1.0);
            p.fill(t, 2.5, c.track);
            let (l, r) = (x(self.from), x(self.until));
            p.fill(rect(l, t.y, r - l, t.h), 2.5, c.text.alpha(0.5));
            let yellow = rgb(0xffd60a);
            let q = rect(l - 9.0, b.y + 9.0, r - l + 18.0, 30.0);
            p.stroke(q.inset(1.0, 1.0), 7.0, 2.0, yellow);
            p.fill(rect(x(at) - 1.0, q.y + 4.0, 2.0, q.h - 8.0), 1.0, Color::WHITE);
            for (x, last) in [(q.x, false), (q.right() - 9.0, true)] {
                let e = rect(x, q.y, 9.0, q.h);
                p.fill(e, 4.0, yellow);
                p.fill(e.center(1.5, 10.0), 0.75, Color::BLACK.alpha(0.55));
                spot(v, e.inset(-5.0, -4.0), kit::DARK, Act::End(last));
            }
            spot(v, rect(t.x - 4.0, b.y + 8.0, t.w + 8.0, 32.0), kit::DARK, Act::Seek);
            let mut y = b.y + 48.0;
            if !self.zooms.is_empty() {
                p.icon(g::SEARCH, rect(b.x + 60.0, y, 28.0, 24.0), 12.0, c.dim);
                p.fill(rect(t.x, y + 2.0, t.w, 20.0), 6.0, c.text.alpha(0.05));
                for (i, z) in self.zooms.iter().enumerate() {
                    let r = rect(x(z.from as f32), y + 2.0, (x(z.until as f32) - x(z.from as f32)).max(6.0), 20.0);
                    let on = self.chosen == Some(i);
                    p.fill(r.inset(1.0, 0.0), 6.0, c.accent.alpha(if on { 1.0 } else { 0.55 }));
                    if on {
                        p.stroke(r.inset(1.5, 0.5), 6.0, 1.5, Color::WHITE.alpha(0.9));
                    }
                    if r.w > 40.0 {
                        p.text(&format!("{:.1}×", z.by), r, style(10.5, 600, Color::WHITE, Align::Center));
                    }
                    let side = 7.0f32.min(r.w / 4.0);
                    spot(v, rect(r.x - 2.0, r.y, side + 2.0, r.h), kit::DARK, Act::Reel(Do::Take(i, -1)));
                    spot(v, rect(r.right() - side, r.y, side + 2.0, r.h), kit::DARK, Act::Reel(Do::Take(i, 1)));
                    spot(v, r, if on { kit::CHOSEN } else { kit::CHOICE }, Act::Reel(Do::Take(i, 0)));
                }
                y += 30.0;
            }
            // The tools, in the middle.
            let tools: &[(char, Do, bool)] =
                &[(g::CROP, Do::Crop, self.cropping), (g::TURN, Do::Turn, self.turn != 0), (g::ZOOM, Do::Zoom, false), (if self.mute { g::MUTE } else { g::VOLUME[2] }, Do::Mute, self.mute)];
            let tools = if video { tools } else { &[] };
            let chip = 46.0;
            let all = tools.len() as f32 * 38.0 + if video { 18.0 } else { 0.0 } + SPEEDS.len() as f32 * chip;
            let mut x = b.cx() - all / 2.0;
            for (icon, d, on) in tools {
                let r = rect(x, y - 1.0, 36.0, 36.0);
                if *on {
                    p.fill(r, 18.0, c.accent);
                }
                p.icon(*icon, r, 15.0, if *on { c.on() } else { c.text });
                spot(v, r, if *on { -1.0 } else { 18.0 }, Act::Reel(*d));
                x += 38.0;
            }
            if video {
                p.fill(rect(x + 8.0, y + 8.0, 1.0, 18.0), 0.0, c.line);
                x += 18.0;
            }
            for n in SPEEDS {
                let r = rect(x, y + 3.0, chip - 2.0, 28.0);
                let on = n == self.speed;
                if on {
                    p.fill(r, 14.0, c.text.alpha(0.16));
                }
                p.text(&format!("{n}×"), r, style(12.0, if on { 650 } else { 500 }, if on { c.text } else { c.dim }, Align::Center));
                spot(v, r, if on { -1.0 } else { 14.0 }, Act::Reel(Do::Speed(n)));
                x += chip;
            }
        })
    }
}

/// All of it dark but one part, with a frame that can be pulled.
fn shaded(p: &Painter, all: Rect, r: Rect, corners: bool, accent: Color) {
    let dark = Color::BLACK.alpha(0.52);
    p.fill(rect(all.x, all.y, all.w, r.y - all.y), 0.0, dark);
    p.fill(rect(all.x, r.bottom(), all.w, all.bottom() - r.bottom()), 0.0, dark);
    p.fill(rect(all.x, r.y, r.x - all.x, r.h), 0.0, dark);
    p.fill(rect(r.right(), r.y, all.right() - r.right(), r.h), 0.0, dark);
    if !corners {
        return p.stroke(r.inset(-1.0, -1.0), 4.0, 2.0, accent);
    }
    for i in [1.0, 2.0] {
        let thin = Color::WHITE.alpha(0.28);
        p.fill(rect(r.x + r.w * i / 3.0, r.y, 1.0, r.h), 0.0, thin);
        p.fill(rect(r.x, r.y + r.h * i / 3.0, r.w, 1.0), 0.0, thin);
    }
    kit::corners(p, r);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_part_that_is_seen_is_found_in_the_file() {
        let r = rect(0.1, 0.2, 0.3, 0.4);
        // The place of a point after turning it to the right, and back through `own`.
        for turn in 0..4u8 {
            let (mut x, mut y, mut w, mut h) = (r.x, r.y, r.w, r.h);
            for _ in 0..turn {
                (x, y, w, h) = (1.0 - y - h, x, h, w);
            }
            let o = own(rect(x, y, w, h), turn);
            assert!((o.x - r.x).abs() + (o.y - r.y).abs() + (o.w - r.w).abs() + (o.h - r.h).abs() < 1e-5, "{turn}: {o:?}");
        }
    }
}

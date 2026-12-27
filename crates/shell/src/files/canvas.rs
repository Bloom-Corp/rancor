//! The paper of a board: everything that lies on it is painted in square pieces, which the screen moves about on its own.
//! Only pieces on which something has changed are painted again.
use rancor_compose::painter::Shared;
use rancor_compose::{Align, Bitmap, Gfx, Laid, Layer, Painter, TextStyle, Trace};
use rancor_core::board::{on_dark, turned, Fill, Font, Kind, State, Thing, NONE};
use rancor_core::color::{rgb, Color};
use rancor_core::marks::At;
use rancor_core::order::Order as _;
use rancor_core::{rect, Rect};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::Vector3;

pub fn family(f: Font) -> &'static str {
    match f {
        Font::Hand => "Ink Free",
        Font::Plain => "Segoe UI",
        Font::Code => "Cascadia Mono",
    }
}
pub fn shade(hex: &str, dark: bool) -> Color {
    let c = match hex.trim_start_matches('#') {
        h if h.len() == 3 => Color::parse(&h.chars().flat_map(|c| [c, c]).collect::<String>()),
        h => Color::parse(h.get(..6).unwrap_or(h)),
    }
    .unwrap_or(rgb(0x1e1e1e));
    if dark {
        let [r, g, b] = on_dark([c.r, c.g, c.b]);
        Color { r, g, b, a: 1.0 }
    } else {
        c
    }
}
pub fn lay(sh: &Shared, t: &str, f: Font, size: f32, lead: f32, w: Option<f32>, align: i8) -> Option<Laid<'static>> {
    sh.page(
        t,
        family(f),
        // Its letters are smaller than those of others with the same name for their size.
        if f == Font::Hand { size * 1.1 } else { size },
        size * lead,
        w,
        match align {
            0 => Align::Center,
            1 => Align::Right,
            _ => Align::Left,
        },
    )
}
/// How large the writing is; the end of a line that has nothing after it yet counts.
pub fn measure(sh: &Shared, t: &str, f: Font, size: f32, lead: f32, w: Option<f32>) -> At {
    let (tw, _) = lay(sh, t, f, size, lead, w, -1).map_or((0.0, 0.0), |l| l.size());
    let broken = w.and_then(|_| lay(sh, t, f, size, lead, w, -1)).map(|l| l.broken());
    let lines = broken.as_deref().unwrap_or(t).split('\n').count();
    (tw.max(1.0).ceil(), lines as f32 * size * lead)
}

/// What is needed to paint one thing, kept as long as it stays as it is.
struct Art {
    of: Rc<Thing>,
    lines: Option<Trace>,
    inner: Option<Trace>,
    hatch: Option<Trace>,
    heads: Vec<(Trace, bool)>,
    laid: Option<Laid<'static>>,
}
impl Art {
    fn new(gfx: &Gfx, t: &Rc<Thing>) -> Art {
        let mut a = Art { of: t.clone(), lines: None, inner: None, hatch: None, heads: vec![], laid: None };
        match t.kind {
            Kind::Text => {
                a.laid = lay(&gfx.shared, &t.text, t.font, t.size, t.lead, None, t.align);
                // Whoever wrote it may have had other letters. Ours are not to stick out.
                if let Some((w, _)) = a.laid.as_ref().map(|l| l.size()).filter(|s| s.0 > t.r.w * 1.02 && t.r.w > 1.0) {
                    let k = (t.r.w / w).max(0.5);
                    a.laid = lay(&gfx.shared, &t.text, t.font, t.size * k, t.lead / k, None, t.align);
                }
            }
            Kind::Image | Kind::Frame | Kind::Other => {}
            _ => {
                if t.filled() {
                    a.inner = Trace::new(gfx, &[t.outline()], true, false);
                    let h: Vec<Vec<At>> = t.hatch().into_iter().map(|(a, b)| vec![a, b]).collect();
                    a.hatch = (!h.is_empty()).then(|| Trace::new(gfx, &h, false, false)).flatten();
                }
                if t.ink != NONE {
                    a.lines = Trace::new(gfx, &t.strokes(), false, t.kind == Kind::Pen || t.rough >= 0.5 && t.kind != Kind::Oval && !t.round);
                    a.heads = t.heads().into_iter().filter_map(|(v, full)| Some((Trace::new(gfx, &[v], full, false)?, full))).collect();
                }
            }
        }
        a
    }
}
#[derive(Default)]
pub struct Arts {
    all: HashMap<String, Art>,
    /// Pictures of the file. Nothing: it is still being read, or cannot be.
    pub pictures: HashMap<String, Option<Rc<Bitmap>>>,
    pub dark: bool,
}
impl Arts {
    fn ready(&mut self, gfx: &Gfx, t: &Rc<Thing>) {
        if !self.all.get(&t.id).is_some_and(|a| Rc::ptr_eq(&a.of, t)) {
            self.all.insert(t.id.clone(), Art::new(gfx, t));
        }
    }
    fn paint(&self, p: &Painter, t: &Thing) {
        let Some(a) = self.all.get(&t.id) else { return };
        if t.angle != 0.0 && t.kind != Kind::Frame {
            p.turned(t.angle, t.center(), |p| self.draw(p, t, a));
        } else {
            self.draw(p, t, a);
        }
    }
    fn draw(&self, p: &Painter, t: &Thing, a: &Art) {
        let ink = shade(&t.ink, self.dark).alpha(t.alpha);
        let back = || {
            let c = shade(&t.back, self.dark);
            // What is light on white paper would be next to nothing on black.
            if self.dark { c.mix(shade(&t.back, false), 0.16) } else { c }.alpha(t.alpha)
        };
        match t.kind {
            Kind::Text => {
                if let Some(l) = &a.laid {
                    let x = match t.align {
                        0 => (t.r.w - l.size().0) / 2.0,
                        1 => t.r.w - l.size().0,
                        _ => 0.0,
                    };
                    p.laid(l, t.r.x + x, t.r.y, ink);
                }
            }
            Kind::Image => match t.file.as_ref().and_then(|f| self.pictures.get(f)) {
                Some(Some(b)) => p.image_part(b, t.r, t.part, t.alpha),
                _ => {
                    p.fill(t.r, 8.0, Color { a: 0.12, ..rgb(0x808085) });
                    p.icon(crate::ui::g::PICTURE, t.r, (t.r.w.min(t.r.h) * 0.3).min(40.0), rgb(0x808085));
                }
            },
            Kind::Frame => {
                let c = rgb(0x8a8a90);
                p.stroke(t.r, 8.0, 1.5, c);
                p.text(t.name(), rect(t.r.x + 2.0, t.r.y - 22.0, t.r.w.max(60.0), 18.0), TextStyle { size: 13.0, weight: 500, align: Align::Left, color: c, wrap: false });
            }
            _ => {
                if let Some(i) = &a.inner {
                    match &a.hatch {
                        Some(h) if t.fill != Fill::Solid => p.trace(h, (t.wide * 0.6).max(1.0), back()),
                        _ => p.inside(i, back()),
                    }
                }
                if let Some(l) = &a.lines {
                    // Two lines beside each other are as strong as one drawn with a ruler.
                    let twice = t.rough >= 0.5 && t.kind != Kind::Pen;
                    p.trace(l, t.wide * if twice { 0.8 } else { 1.0 }, ink);
                }
                for (h, full) in &a.heads {
                    if *full {
                        p.inside(h, ink);
                    }
                    p.trace(h, t.wide, ink);
                }
            }
        }
    }
    /// All of these from the lowest to the uppermost. The painter counts in units of the board.
    pub fn show(&mut self, gfx: &Gfx, p: &Painter, all: &[Rc<Thing>]) {
        for t in all.iter().filter(|t| p.sees(t.bounds())) {
            self.ready(gfx, t);
            self.paint(p, t);
        }
    }
    /// A picture of all of them on their paper, `k` pixels for each unit.
    pub fn picture(&mut self, gfx: &Gfx, all: &[Rc<Thing>], r: Rect, k: f32, paper: Option<Color>) -> Result<(u32, u32, Vec<u8>)> {
        all.iter().for_each(|t| self.ready(gfx, t));
        let (w, h) = ((r.w * k).ceil().max(1.0) as u32, (r.h * k).ceil().max(1.0) as u32);
        let bgra = gfx.offscreen(w, h, k, |p| {
            if let Some(c) = paper {
                p.fill(p.area(), 0.0, c);
            }
            p.inner(rect(-r.x, -r.y, r.w, r.h), |p| all.iter().for_each(|t| self.paint(p, t)));
        })?;
        Ok((w, h, bgra))
    }
}

/// The side of a piece, in units of the interface.
const SIDE: f32 = 384.0;
struct Tile {
    /// Nothing is painted where nothing lies.
    layer: Option<Layer>,
    old: bool,
}
/// Pieces painted at one size.
struct Sheet {
    z: f32,
    root: ContainerVisual,
    tiles: HashMap<(i32, i32), Tile>,
}
/// What is to be seen: where on the board the upper left corner is, how large a unit is, and how large the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub at: At,
    pub z: f32,
    pub size: At,
    /// Pixels for a unit of the interface.
    pub k: f32,
}
impl View {
    pub fn world(&self, (x, y): At) -> At {
        (self.at.0 + x / self.z, self.at.1 + y / self.z)
    }
    pub fn screen(&self, (x, y): At) -> At {
        ((x - self.at.0) * self.z, (y - self.at.1) * self.z)
    }
    pub fn seen(&self, r: Rect) -> Rect {
        let (x, y) = self.screen((r.x, r.y));
        rect(x, y, r.w * self.z, r.h * self.z)
    }
    pub fn area(&self) -> Rect {
        rect(self.at.0, self.at.1, self.size.0 / self.z, self.size.1 / self.z)
    }
}
pub struct Canvas {
    pub root: ContainerVisual,
    sheets: Vec<Sheet>,
    shown: State,
    spare: Vec<Layer>,
    pub arts: Arts,
}
impl Canvas {
    pub fn new(gfx: &Gfx) -> Result<Canvas> {
        Ok(Canvas { root: gfx.compositor.CreateContainerVisual()?, sheets: vec![], shown: vec![], spare: vec![], arts: Arts::default() })
    }
    /// Everything is to be painted again.
    pub fn spoil(&mut self) {
        self.sheets.iter_mut().flat_map(|s| s.tiles.values_mut()).for_each(|t| t.old = true);
    }
    pub fn pictured(&mut self, file: &str) {
        let v: Vec<Rect> = self.shown.iter().filter(|t| t.file.as_deref() == Some(file)).map(|t| t.bounds()).collect();
        self.spoil_at(&v);
    }
    fn spoil_at(&mut self, v: &[Rect]) {
        for s in &mut self.sheets {
            let side = SIDE / s.z;
            for ((x, y), t) in &mut s.tiles {
                let r = rect(*x as f32 * side, *y as f32 * side, side, side);
                t.old |= v.iter().any(|b| b.meets(&r));
            }
        }
    }
    /// `calm`: nothing is being zoomed any more, so it can be painted as sharp as it gets. True when more is to be painted
    /// in a moment.
    pub fn update(&mut self, gfx: &Rc<Gfx>, v: &View, things: State, calm: bool) -> Result<bool> {
        let gone = changes(&self.shown, &things);
        if !gone.is_empty() {
            self.spoil_at(&gone);
            if self.arts.all.len() > things.len() * 2 + 200 {
                let there: HashSet<&str> = things.iter().map(|t| t.id.as_str()).collect();
                self.arts.all.retain(|k, _| there.contains(k.as_str()));
            }
        }
        self.shown = things;
        let far = self.sheets.last().is_none_or(|s| s.z != v.z && (calm || !(0.55..1.8).contains(&(v.z / s.z))));
        if far {
            let root = gfx.compositor.CreateContainerVisual()?;
            self.root.Children()?.InsertAtTop(&root)?;
            self.sheets.push(Sheet { z: v.z, root, tiles: HashMap::new() });
            while self.sheets.len() > 2 {
                let old = self.sheets.remove(self.sheets.len() - 2);
                self.root.Children()?.Remove(&old.root)?;
                self.spare.extend(old.tiles.into_values().filter_map(|t| t.layer));
            }
        }
        for s in &self.sheets {
            let q = v.z / s.z;
            let (mut x, mut y) = (-v.at.0 * v.z * v.k, -v.at.1 * v.z * v.k);
            if q == 1.0 {
                // On whole pixels it is sharp.
                (x, y) = (x.round(), y.round());
            }
            s.root.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
            s.root.SetScale(Vector3 { X: q, Y: q, Z: 1.0 })?;
        }
        let Some(s) = self.sheets.last_mut() else { return Ok(false) };
        let side = SIDE / s.z;
        let a = v.area();
        let (l, t, r, b) = ((a.x / side).floor() as i32, (a.y / side).floor() as i32, (a.right() / side).floor() as i32, (a.bottom() / side).floor() as i32);
        let mut want: Vec<(i32, i32)> = (t..=b).flat_map(|y| (l..=r).map(move |x| (x, y))).filter(|k| s.tiles.get(k).is_none_or(|t| t.old)).collect();
        // First what has changed, as that has to be there at once, then the middle.
        let mid = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
        let away = |k: &(i32, i32)| (k.0 as f32 - mid.0).hypot(k.1 as f32 - mid.1);
        want.order_by(|a, b| (!s.tiles.contains_key(a), away(a)).partial_cmp(&(!s.tiles.contains_key(b), away(b))).unwrap());
        let since = Instant::now();
        let mut more = false;
        let boxes: Vec<Rect> = if want.is_empty() { vec![] } else { self.shown.iter().map(|t| t.bounds()).collect() };
        for key in want {
            if !s.tiles.contains_key(&key) && since.elapsed() > Duration::from_millis(7) {
                more = true;
                break;
            }
            let at = rect(key.0 as f32 * side, key.1 as f32 * side, side, side);
            let on: Vec<Rc<Thing>> = boxes.iter().zip(&self.shown).filter(|(b, _)| b.meets(&at)).map(|(_, t)| t.clone()).collect();
            let old = s.tiles.remove(&key).and_then(|t| t.layer);
            let layer = if on.is_empty() {
                if let Some(o) = old {
                    s.root.Children()?.Remove(&o.visual)?;
                    self.spare.push(o);
                }
                None
            } else {
                let fresh = old.is_none();
                let l = match old.or_else(|| self.spare.pop()) {
                    Some(l) => l,
                    None => gfx.layer()?,
                };
                on.iter().for_each(|t| self.arts.ready(gfx, t));
                let arts = &self.arts;
                l.paint(side * 0.99999, side * 0.99999, v.k * s.z, |p| p.inner(rect(-at.x, -at.y, side, side), |p| on.iter().for_each(|t| arts.paint(p, t))))?;
                let px = (SIDE * v.k).round();
                l.visual.SetOffset(Vector3 { X: key.0 as f32 * px, Y: key.1 as f32 * px, Z: 0.0 })?;
                if fresh {
                    s.root.Children()?.InsertAtTop(&l.visual)?;
                }
                Some(l)
            };
            s.tiles.insert(key, Tile { layer, old: false });
        }
        // What is far away goes, or a long walk over the board would fill the memory.
        let (w, h) = (r - l + 1, b - t + 1);
        let out: Vec<(i32, i32)> = s.tiles.keys().filter(|(x, y)| *x < l - w || *x > r + w || *y < t - h || *y > b + h).copied().collect();
        for k in out {
            if let Some(l) = s.tiles.remove(&k).and_then(|t| t.layer) {
                s.root.Children()?.Remove(&l.visual)?;
                self.spare.push(l);
            }
        }
        self.spare.truncate(12);
        if !more && self.sheets.len() > 1 {
            for old in self.sheets.drain(..self.sheets.len() - 1) {
                self.root.Children()?.Remove(&old.root)?;
                self.spare.extend(old.tiles.into_values().filter_map(|t| t.layer));
            }
        }
        Ok(more)
    }
}
/// Where something is different now.
fn changes(a: &State, b: &State) -> Vec<Rect> {
    let same = |x: &(&Rc<Thing>, &Rc<Thing>)| Rc::ptr_eq(x.0, x.1);
    let head = a.iter().zip(b).take_while(same).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(same).count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let names = |v: &[Rc<Thing>]| v.iter().map(Rc::as_ptr).collect::<HashSet<_>>();
    let (na, nb) = (names(a), names(b));
    let mut out: Vec<Rect> = a.iter().filter(|t| !nb.contains(&Rc::as_ptr(t))).chain(b.iter().filter(|t| !na.contains(&Rc::as_ptr(t)))).map(|t| t.bounds()).collect();
    // Another order counts as well.
    let (l, r) = (a.iter().filter(|t| nb.contains(&Rc::as_ptr(t))), b.iter().filter(|t| na.contains(&Rc::as_ptr(t))));
    out.extend(l.zip(r).filter(|x| !same(x)).flat_map(|(a, b)| [a.bounds(), b.bounds()]));
    out
}
/// The four corners of something as it is turned.
pub fn frame(r: Rect, angle: f32) -> [At; 4] {
    let c = (r.cx(), r.cy());
    [(r.x, r.y), (r.right(), r.y), (r.right(), r.bottom()), (r.x, r.bottom())].map(|p| turned(p, c, angle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rancor_core::board::{Board, Pen};
    #[test]
    fn only_what_changed_is_painted_again() {
        let mut b = Board::default();
        for i in 0..5 {
            let t = Thing::new(Kind::Box, rect(i as f32 * 1000.0, 0.0, 100.0, 60.0), &Pen::default(), &mut b.random);
            b.add(t);
        }
        let old = b.things.clone();
        assert!(changes(&old, &b.things).is_empty());
        let id = b.things[1].id.clone();
        b.shift(std::slice::from_ref(&id), (0.0, 500.0));
        let v = changes(&old, &b.things);
        assert_eq!(v.len(), 2);
        assert!(v.iter().all(|r| r.x > 900.0 && r.right() < 1200.0));
        b.things = old.clone();
        b.raise(&[id], true);
        assert!(changes(&old, &b.things).len() >= 2);
        assert_eq!(changes(&vec![], &old).len(), 5);
    }
}

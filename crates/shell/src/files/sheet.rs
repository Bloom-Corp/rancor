//! A page as a list of what is on it. An app says once what stands where; what the scroller needs
//! of it is painted from the list, and whatever can be clicked is found in it.
use super::kit;
use super::Env;
use crate::ui::g;
use rancor_compose::painter::Shared;
use rancor_compose::{Align, Bitmap, Painter, TextStyle};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::listing::Item;
use rancor_core::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;

/// What an app can be told to do. Each app has its own list of these.
pub trait Acts: Clone + PartialEq + 'static {}
trait Any: 'static {
    fn same(&self, o: &dyn Any) -> bool;
    fn any(&self) -> &dyn std::any::Any;
}
impl<A: Acts> Any for A {
    fn same(&self, o: &dyn Any) -> bool {
        o.any().downcast_ref::<A>() == Some(self)
    }
    fn any(&self) -> &dyn std::any::Any {
        self
    }
}
/// One of them, whichever app it belongs to. So the frame around the apps is in the program once and not once for each.
#[derive(Clone)]
pub struct Deed(Rc<dyn Any>);
impl Deed {
    pub fn of<A: Acts>(&self) -> Option<A> {
        self.0.any().downcast_ref::<A>().cloned()
    }
}
impl<A: Acts> From<A> for Deed {
    fn from(a: A) -> Deed {
        Deed(Rc::new(a))
    }
}
impl PartialEq for Deed {
    fn eq(&self, o: &Deed) -> bool {
        self.0.same(&*o.0)
    }
}
/// What a place does when it is pressed.
#[derive(Clone, PartialEq)]
pub enum Does {
    Act(Deed),
    /// A value from 0 to 1 that is pulled.
    Slide(u16),
    /// A field that is typed in.
    Field(u16),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Button,
    Switch(bool),
    Pick(bool),
    Slider(f32),
    Field,
}
#[derive(Clone)]
pub struct Place {
    pub r: Rect,
    pub does: Does,
    /// Corner radius of the light under the pointer; negative: none.
    pub glow: f32,
    /// What it is called, for those who cannot see it.
    pub name: String,
    pub kind: Kind,
}

type Draw = Box<dyn Fn(&mut Painter)>;
enum Thing {
    Draw(Draw),
    /// The picture of a file: how round, how many pixels wide, and whether it fills the place or fits in it.
    File(Item, f32, u32, bool),
    /// The same, but nothing at all as long as there is no picture.
    Art(Item, f32, u32),
}

/// Where a field with text is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Written {
    pub id: u16,
    pub at: Rect,
    pub size: f32,
    /// It may have several lines.
    pub lines: bool,
}

pub struct List {
    things: Vec<(Rect, Thing)>,
    pub places: Vec<Place>,
    pub fields: Vec<Written>,
    pub high: f32,
}
impl Default for List {
    fn default() -> Self {
        List { things: vec![], places: vec![], fields: vec![], high: 0.0 }
    }
}
/// What a picture was asked for with, and the picture when it is there.
pub type Faces = HashMap<(String, u32), Rc<Bitmap>>;
impl List {
    /// The pictures of files between two heights.
    pub fn faces(&self, e: &mut Env, from: f32, to: f32) -> Faces {
        let mut v = Faces::new();
        for (r, t) in &self.things {
            if let Thing::File(i, _, px, _) | Thing::Art(i, _, px) = t {
                if r.bottom() >= from && r.y <= to {
                    if let Some(b) = e.thumb(i, *px) {
                        v.insert((i.path.clone(), *px), b);
                    }
                }
            }
        }
        v
    }
    /// The files whose picture was not there yet, by path.
    pub fn shows(&self, path: &str) -> impl Iterator<Item = Rect> + '_ {
        let path = path.to_string();
        self.things.iter().filter(move |(_, t)| matches!(t, Thing::File(i, ..) | Thing::Art(i, ..) if i.path == path)).map(|t| t.0)
    }
    pub fn paint(&self, p: &mut Painter, pal: &Palette, faces: &Faces) {
        for (r, t) in &self.things {
            if !p.sees(r.inset(-24.0, -24.0)) {
                continue;
            }
            match t {
                Thing::Draw(f) => f(p),
                Thing::Art(i, q, px) => {
                    if let Some(b) = faces.get(&(i.path.clone(), *px)) {
                        p.image(b, *r, *q, 1.0);
                    }
                }
                Thing::File(i, q, px, fill) => match faces.get(&(i.path.clone(), *px)) {
                    Some(b) if *fill => p.image(b, *r, *q, 1.0),
                    Some(b) => {
                        let k = (r.w / b.w as f32).min(r.h / b.h as f32);
                        p.image(b, r.center(b.w as f32 * k, b.h as f32 * k), *q, 1.0);
                    }
                    None if *fill => p.fill(*r, *q, pal.well),
                    None => super::browser::draw_picture(p, i, None, *r, 1.0, None),
                },
            }
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<&Place> {
        // What was put there last lies on top.
        self.places.iter().rev().find(|s| s.r.contains(x, y))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Strong,
    Plain,
    Quiet,
    /// It takes something away.
    Bad,
}

pub struct Tabbed<A> {
    pub name: String,
    pub on: bool,
    /// Something is new or not saved in it.
    pub dot: bool,
    pub act: A,
    pub shut: A,
}
/// What an app writes on.
pub struct Sheet<'a> {
    pub c: Palette,
    pub sh: &'a Shared,
    /// Everything there is to use. For a page its height is what can be seen at once.
    pub area: Rect,
    /// Where the next line goes, for those who write one below the other.
    pub y: f32,
    pub texts: &'a HashMap<u16, TextBox>,
    pub focus: Option<u16>,
    pub h24: bool,
    pub list: List,
}
impl<'a> Sheet<'a> {
    pub fn new(e: &'a Env, area: Rect, texts: &'a HashMap<u16, TextBox>, focus: Option<u16>) -> Self {
        Sheet { c: e.pal, sh: &e.gfx.shared, area, y: area.y, texts, focus, h24: e.h24, list: List::default() }
    }
    pub fn done(mut self) -> List {
        self.list.high = self.list.high.max(self.y);
        self.list
    }
    /// Room at the end of the page.
    pub fn reach(&mut self, y: f32) {
        self.list.high = self.list.high.max(y);
    }
    pub fn draw(&mut self, r: Rect, f: impl Fn(&mut Painter) + 'static) {
        self.reach(r.bottom());
        self.list.things.push((r, Thing::Draw(Box::new(f))));
    }
    pub fn file(&mut self, i: &Item, r: Rect, q: f32, px: u32, fill: bool) {
        self.reach(r.bottom());
        self.list.things.push((r, Thing::File(i.clone(), q, px, fill)));
    }
    /// The picture of a file over whatever is painted there for those without one.
    pub fn art(&mut self, i: &Item, r: Rect, q: f32, px: u32) {
        self.reach(r.bottom());
        self.list.things.push((r, Thing::Art(i.clone(), q, px)));
    }
    pub fn fill(&mut self, r: Rect, q: f32, c: Color) {
        self.draw(r, move |p| p.fill(r, q, c));
    }
    pub fn line(&mut self, x: f32, y: f32, w: f32) {
        let c = self.c.line;
        self.fill(rect(x, y, w, 1.0), 0.0, c);
    }
    pub fn text(&mut self, s: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.put(s, r, TextStyle { size, weight, align: Align::Left, color: c, wrap: false });
    }
    pub fn center(&mut self, s: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.put(s, r, TextStyle { size, weight, align: Align::Center, color: c, wrap: false });
    }
    pub fn right(&mut self, s: &str, r: Rect, size: f32, weight: u16, c: Color) {
        self.put(s, r, TextStyle { size, weight, align: Align::Right, color: c, wrap: false });
    }
    pub fn put(&mut self, s: &str, r: Rect, t: TextStyle) {
        if !s.is_empty() {
            let s = s.to_string();
            self.draw(r, move |p| p.text(&s, r, t));
        }
    }
    /// Over as many lines as it needs. Answers how high it is.
    pub fn para(&mut self, s: &str, at: (f32, f32), w: f32, size: f32, weight: u16, c: Color) -> f32 {
        let h = self.sh.measure(s, size, weight, Some(w)).1;
        self.put(s, rect(at.0, at.1, w, h + 2.0), TextStyle { size, weight, align: Align::Left, color: c, wrap: true });
        h
    }
    pub fn wide(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.sh.measure(s, size, weight, None).0
    }
    pub fn icon(&mut self, i: char, r: Rect, size: f32, c: Color) {
        self.draw(r, move |p| p.icon(i, r, size, c));
    }
    pub fn place(&mut self, r: Rect, name: &str, glow: f32, act: impl Into<Deed>) -> &mut Place {
        self.does(r, name, glow, Does::Act(act.into()), Kind::Button)
    }
    fn does(&mut self, r: Rect, name: &str, glow: f32, does: Does, kind: Kind) -> &mut Place {
        self.list.places.push(Place { r, does, glow, name: name.into(), kind });
        self.list.places.last_mut().unwrap()
    }

    /// A quiet plate that things belonging together lie on.
    pub fn card(&mut self, r: Rect) {
        let c = self.c;
        self.draw(r, move |p| card(p, &c, r, 14.0));
    }
    /// How many things there are so far, for a plate that is put below what comes next once its height is known.
    pub fn list_len(&self) -> usize {
        self.list.things.len()
    }
    pub fn card_at(&mut self, i: usize, r: Rect) {
        self.card(r);
        let plate = self.list.things.pop().unwrap();
        self.list.things.insert(i, plate);
    }
    pub fn button(&mut self, r: Rect, glyph: Option<char>, label: &str, look: Look, act: impl Into<Deed>) {
        self.button_(r, glyph, label, look, act.into())
    }
    fn button_(&mut self, r: Rect, glyph: Option<char>, label: &str, look: Look, act: Deed) {
        let c = self.c;
        let clear = Color::BLACK.alpha(0.0);
        let (bg, fg) = match look {
            Look::Strong => (c.accent, c.on_accent),
            Look::Plain => (c.mark(0.10, 0.065), c.text),
            Look::Quiet => (clear, c.dim),
            Look::Bad => (c.bad.alpha(0.16), if c.dark { c.bad } else { c.bad.mix(Color::BLACK, 0.25) }),
        };
        let q = r.h / 2.0;
        let size = if r.h < 28.0 { 12.0 } else { 13.0 };
        let l = label.to_string();
        self.draw(r, move |p| {
            p.fill(r, q, bg);
            let style = |align| kit::style(size, 600, fg, align);
            match glyph {
                Some(gl) if l.is_empty() => p.icon(gl, r, 14.0, fg),
                Some(gl) => {
                    let w = p.measure(&l, size, 600) + 22.0;
                    let row = r.center(w.min(r.w - 12.0), r.h);
                    p.icon(gl, rect(row.x, row.y, 16.0, row.h), 13.5, fg);
                    p.text(&l, rect(row.x + 22.0, row.y, row.w - 20.0, row.h), style(Align::Left));
                }
                None => p.text(&l, r.inset(6.0, 0.0), style(Align::Center)),
            }
        });
        self.place(r, label, q, act);
    }
    /// A button as wide as its words. Answers its place.
    pub fn small(&mut self, at: (f32, f32), glyph: Option<char>, label: &str, look: Look, act: impl Into<Deed>) -> Rect {
        self.small_(at, glyph, label, look, act.into(), false)
    }
    fn small_(&mut self, at: (f32, f32), glyph: Option<char>, label: &str, look: Look, act: Deed, right: bool) -> Rect {
        let w = self.wide(label, 13.0, 600) + 30.0 + if glyph.is_some() { 20.0 } else { 0.0 };
        let r = rect(if right { at.0 - w } else { at.0 }, at.1, w, 30.0);
        self.button_(r, glyph, label, look, act);
        r
    }
    /// The same, ending at `x`.
    pub fn small_right(&mut self, x: f32, y: f32, glyph: Option<char>, label: &str, look: Look, act: impl Into<Deed>) -> Rect {
        self.small_((x, y), glyph, label, look, act.into(), true)
    }
    /// A button that a menu opens from.
    pub fn drop(&mut self, r: Rect, label: &str, act: impl Into<Deed>) {
        self.drop_(r, label, act.into())
    }
    fn drop_(&mut self, r: Rect, label: &str, act: Deed) {
        let c = self.c;
        let l = label.to_string();
        self.draw(r, move |p| {
            p.fill(r, r.h / 2.0, c.mark(0.10, 0.065));
            let w = p.measure(&l, 13.0, 600).min(r.w - 38.0);
            let row = r.center(w + 18.0, r.h);
            p.text(&l, rect(row.x, row.y, w + 2.0, row.h), kit::style(13.0, 600, c.text, Align::Left));
            p.icon(g::DOWN, rect(row.right() - 12.0, row.y + 1.0, 12.0, row.h), 9.5, c.dim);
        });
        self.place(r, label, r.h / 2.0, act);
    }
    pub fn toggle(&mut self, r: Rect, name: &str, on: bool, act: impl Into<Deed>) {
        self.toggle_(r, name, on, act.into())
    }
    fn toggle_(&mut self, r: Rect, name: &str, on: bool, act: Deed) {
        let c = self.c;
        let t = rect(r.right() - 44.0, r.cy() - 12.0, 44.0, 24.0);
        self.draw(t, move |p| {
            let (w, h) = (26.0, 20.0);
            let k = rect(if on { t.right() - w - 2.0 } else { t.x + 2.0 }, t.y + 2.0, w, h);
            p.fill(t, 12.0, if on { c.accent } else { c.track });
            p.fill(k.offset(0.0, 1.0), h / 2.0, Color::BLACK.alpha(0.16));
            p.fill(k, h / 2.0, if on || !c.dark { Color::WHITE } else { rgb(0xd9d9de) });
        });
        self.does(r, name, -1.0, Does::Act(act), Kind::Switch(on));
    }
    /// How far a song or a film is. It can be pulled.
    pub fn scrub(&mut self, r: Rect, name: &str, value: f32, id: u16) {
        let c = self.c;
        let v = value.clamp(0.0, 1.0);
        self.draw(r, move |p| {
            let line = rect(r.x + 8.0, r.cy() - 2.0, r.w - 16.0, 4.0);
            p.fill(line, 2.0, c.track);
            let x = line.x + line.w * v;
            p.fill(rect(line.x, line.y, (x - line.x).max(4.0), line.h), 2.0, c.accent);
            p.circle(x, r.cy() + 0.5, 6.0, Color::BLACK.alpha(0.18));
            p.circle(x, r.cy(), 5.5, if c.stark { c.text } else { Color::WHITE });
        });
        self.does(r, name, -1.0, Does::Slide(id), Kind::Slider(v));
    }
    /// Something else that a value is chosen on.
    pub fn along(&mut self, r: Rect, name: &str, value: f32, id: u16) {
        self.does(r, name, -1.0, Does::Slide(id), Kind::Slider(value.clamp(0.0, 1.0)));
    }
    /// One of a few.
    pub fn choice(&mut self, r: Rect, items: Vec<(String, bool, impl Acts)>) {
        self.choice_(r, items.into_iter().map(|(s, on, a)| (s, on, a.into())).collect())
    }
    fn choice_(&mut self, r: Rect, items: Vec<(String, bool, Deed)>) {
        let c = self.c;
        let q = r.h / 2.0;
        self.fill(r, q, c.well);
        let w = (r.w - 6.0) / items.len().max(1) as f32;
        for (i, (label, on, act)) in items.into_iter().enumerate() {
            let cell = rect(r.x + 3.0 + i as f32 * w, r.y + 3.0, w, r.h - 6.0);
            if on {
                self.draw(cell, move |p| {
                    p.fill(cell.offset(0.0, 1.0), q - 3.0, Color::BLACK.alpha(0.09));
                    p.fill(cell, q - 3.0, c.raised);
                });
            }
            self.center(&label, cell.inset(4.0, 0.0), 12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
            self.does(cell, &label, if on { -1.0 } else { q - 3.0 }, Does::Act(act), Kind::Pick(on));
        }
    }
    /// A field to type in. `hint` stands there as long as it is empty.
    pub fn field(&mut self, r: Rect, id: u16, hint: &str, glyph: Option<char>, size: f32) {
        let c = self.c;
        let on = self.focus == Some(id);
        let q = (r.h / 2.0).min(10.0);
        self.draw(r, move |p| {
            p.fill(r, q, c.sheet(Color::WHITE.alpha(0.07), Color::WHITE.alpha(0.85)));
            if on {
                p.stroke(r.inset(-1.0, -1.0), q + 1.0, 2.0, c.accent.alpha(0.75));
            } else {
                p.stroke(r.inset(0.5, 0.5), q, 1.0, c.line);
            }
        });
        let mut a = r.inset(11.0, 0.0);
        if let Some(gl) = glyph {
            self.icon(gl, rect(a.x - 1.0, a.y, 16.0, a.h), 13.0, c.dim);
            a = rect(a.x + 23.0, a.y, a.w - 23.0, a.h);
        }
        self.bare(a, id, hint, size);
        self.list.places.last_mut().unwrap().r = r;
    }
    /// The text of a field, and nothing around it.
    pub fn bare(&mut self, a: Rect, id: u16, hint: &str, size: f32) {
        let c = self.c;
        let on = self.focus == Some(id);
        let t = self.texts.get(&id).cloned().unwrap_or_default();
        if t.is_empty() {
            self.text(hint, a, size, 400, c.faint);
        }
        let mut shown = t;
        if !on {
            // Only the field that is typed in shows what is chosen, and it always shows its beginning otherwise.
            shown.caret = 0;
            shown.anchor = 0;
        }
        self.draw(a, move |p| {
            kit::edit(p, &c, &shown, a, size);
        });
        self.list.fields.push(Written { id, at: a, size, lines: false });
        self.does(a, hint, -1.0, Does::Field(id), Kind::Field);
    }
    /// The same over several lines. It is scrolled so that the caret stays in sight.
    pub fn lines(&mut self, a: Rect, id: u16, hint: &str, size: f32) {
        let c = self.c;
        let on = self.focus == Some(id);
        let t = self.texts.get(&id).cloned().unwrap_or_default();
        if t.is_empty() {
            self.text(hint, rect(a.x, a.y, a.w, size * kit::LEAD), size, 400, c.faint);
        }
        self.draw(a, move |p| kit::write(p, &c, &t, a, size, on));
        self.list.fields.push(Written { id, at: a, size, lines: true });
        self.does(a, hint, -1.0, Does::Field(id), Kind::Field);
    }
    pub fn typed(&self, id: u16) -> &str {
        self.texts.get(&id).map_or("", |t| t.text.as_str())
    }

    // For pages that are written from top to bottom.

    /// The part of the page that is easy to read, at most this wide.
    pub fn column(&self, most: f32) -> Rect {
        let w = (self.area.w - 48.0).min(most).max(60.0);
        rect(self.area.x + (self.area.w - w) / 2.0, self.y, w, self.area.h)
    }
    /// Nothing is here, and why.
    pub fn empty(&mut self, glyph: char, title: &str, sub: &str) {
        let c = self.c;
        let a = self.area;
        let y = a.y + (a.h * 0.42 - 70.0).max(20.0);
        self.icon(glyph, rect(a.x, y, a.w, 48.0), 38.0, c.faint);
        self.center(title, rect(a.x + 20.0, y + 58.0, a.w - 40.0, 24.0), 17.0, 650, c.text);
        let w = (a.w - 60.0).min(420.0);
        let h = self.sh.measure(sub, 13.0, 400, Some(w)).1;
        self.put(sub, rect(a.cx() - w / 2.0, y + 86.0, w, h + 4.0), TextStyle { size: 13.0, weight: 400, align: Align::Center, color: c.dim, wrap: true });
        self.y = y + 100.0 + h;
    }
    /// Tabs in the bar, from the beginning of the area to `end`.
    pub fn tabs(&mut self, end: f32, v: Vec<Tabbed<impl Acts>>) {
        self.tabs_(end, v.into_iter().map(|t| Tabbed { name: t.name, on: t.on, dot: t.dot, act: t.act.into(), shut: t.shut.into() }).collect())
    }
    fn tabs_(&mut self, end: f32, v: Vec<Tabbed<Deed>>) {
        let c = self.c;
        let a = self.area;
        let x = a.x - 6.0;
        let w = ((end - x) / v.len().max(1) as f32).clamp(38.0, 210.0);
        // The one that is open can always be seen.
        let fit = (((end - x) / w) as usize).max(1);
        let skip = v.iter().position(|t| t.on).map_or(0, |i| (i + 1).saturating_sub(fit));
        for (i, tab) in v.into_iter().skip(skip).take(fit).enumerate() {
            let r = rect(x + i as f32 * w, a.cy() - 15.0, w - 6.0, 30.0);
            if tab.on {
                self.draw(r, move |p| {
                    p.fill(r.offset(0.0, 1.0), 15.0, Color::BLACK.alpha(if c.dark { 0.25 } else { 0.07 }));
                    p.fill(r, 15.0, if c.stark { c.raised } else { c.sheet(Color::WHITE.alpha(0.14), Color::WHITE) });
                });
            }
            let wide = w > 90.0;
            if tab.dot {
                self.fill(rect(r.x + 6.0, r.cy() - 2.5, 5.0, 5.0), 2.5, c.accent);
            }
            self.text(&tab.name, rect(r.x + 14.0, r.y, r.w - if wide { 42.0 } else { 20.0 }, r.h), 12.5, if tab.on { 600 } else { 450 }, if tab.on { c.text } else { c.dim });
            self.place(r, &tab.name, if tab.on { -1.0 } else { 15.0 }, tab.act);
            if wide {
                let b = rect(r.right() - 25.0, r.cy() - 10.0, 20.0, 20.0);
                self.icon(g::CLOSE, b, 8.5, c.dim);
                self.place(b, tr("Close"), 10.0, tab.shut);
            }
        }
    }
    /// Buttons in one piece of glass at the right end of `x`. Answers where they begin.
    pub fn tools(&mut self, x: f32, cy: f32, items: Vec<(char, &str, bool, bool, impl Acts)>) -> f32 {
        self.tools_(x, cy, items.into_iter().map(|(g, n, can, on, a)| (g, n, can, on, a.into())).collect())
    }
    fn tools_(&mut self, x: f32, cy: f32, items: Vec<(char, &str, bool, bool, Deed)>) -> f32 {
        let c = self.c;
        let r = rect(x - items.len() as f32 * 36.0, cy - 16.0, items.len() as f32 * 36.0, 32.0);
        self.draw(r, move |p| kit::capsule(p, &c, r));
        for (i, (glyph, name, can, on, act)) in items.into_iter().enumerate() {
            let b = rect(r.x + i as f32 * 36.0, r.y, 36.0, r.h);
            if on {
                self.fill(b.inset(2.5, 2.5), 13.5, if c.dark { c.raised } else { Color::BLACK.alpha(0.085) });
            }
            self.icon(glyph, b, 14.0, if can { c.text } else { c.faint.alpha(c.faint.a * 0.6) });
            if can {
                self.place(b.inset(2.0, 2.0), name, 14.0, act);
            }
        }
        r.x
    }
}

/// A plate for things that belong together.
pub fn card(p: &Painter, c: &Palette, r: Rect, q: f32) {
    p.fill(r, q, c.sheet(Color::WHITE.alpha(0.05), Color::WHITE.alpha(0.75)));
    if c.stark {
        return p.stroke(r.inset(0.5, 0.5), q - 0.5, 1.0, c.line);
    }
    if !c.dark {
        p.stroke(r.inset(-0.5, -0.5), q + 0.5, 1.0, Color::BLACK.alpha(0.055));
    }
    let w = |a: f32| Color::WHITE.alpha(if c.dark { a } else { a * 3.0 });
    p.stroke_gradient(r.inset(0.5, 0.5), q - 0.5, 1.0, &[(0.0, w(0.13)), (0.3, w(0.06)), (1.0, w(0.045))], false);
}

/// One of the lines at the side.
pub enum Row<A> {
    Head(String),
    Go { glyph: char, label: String, note: String, color: Option<Color>, on: bool, act: A },
    Gap,
}
impl<A: Acts> Row<A> {
    pub fn plain(self) -> Row<Deed> {
        match self {
            Row::Head(s) => Row::Head(s),
            Row::Go { glyph, label, note, color, on, act } => Row::Go { glyph, label, note, color, on, act: act.into() },
            Row::Gap => Row::Gap,
        }
    }
}
impl<A> Row<A> {
    pub fn go(glyph: char, label: &str, on: bool, act: A) -> Row<A> {
        Row::Go { glyph, label: label.into(), note: String::new(), color: None, on, act }
    }
    pub fn note(self, s: impl Into<String>) -> Row<A> {
        match self {
            Row::Go { glyph, label, color, on, act, .. } => Row::Go { glyph, label, note: s.into(), color, on, act },
            r => r,
        }
    }
    pub fn color(self, c: Color) -> Row<A> {
        match self {
            Row::Go { glyph, label, note, on, act, .. } => Row::Go { glyph, label, note, color: Some(c), on, act },
            r => r,
        }
    }
    pub fn high(&self) -> f32 {
        match self {
            Row::Head(_) => 26.0,
            Row::Go { .. } => 29.0,
            Row::Gap => 10.0,
        }
    }
}

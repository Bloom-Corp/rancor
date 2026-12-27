//! The frame of our small programs: a window with a side bar, a bar at the top and a page that
//! scrolls. An app says what stands there and what happens; moving, clicking, typing and scrolling
//! are the same in all of them.
use super::kit::{self, style, Did, Entry, Lights, Menu};
use super::scroll::Scroll;
use super::sheet::{Acts, Deed, Does, Kind, List, Place, Row, Sheet, Written};
use super::win::{self, Button, Cursor, Ev, Stage};
use super::{Env, Link, Which};
use crate::ui::Role;
use crate::uia;
use crate::win::{capture, held};
use rancor_compose::painter::Heard;
use rancor_compose::parts::{behind, Caret, Frame, Frost};
use rancor_compose::{Align, Backdrop, Glass, GlassStyle, Layer, Painter, Shape};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::listing::{Item, Step};
use rancor_core::{rect, store, Rect};
use std::any::Any;
use std::cell::Cell;
use std::collections::HashMap;
use std::time::Duration;
use windows::core::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub const TOP: f32 = 56.0;
pub const SIDE: f32 = 224.0;
/// Timers of an app begin here; the ones below are ours.
pub const FREE: usize = 100;

/// One of our programs.
#[allow(unused_variables)]
pub trait Body: Sized + 'static {
    type Act: Acts;
    const WHICH: Which;
    const SIZE: (f32, f32) = (980.0, 680.0);
    const LEAST: (f32, f32) = (520.0, 420.0);
    const HAS_SIDE: bool = true;
    /// The page goes up to the edge of the window, below the bar, and is not scrolled by us.
    const BARE: bool = false;
    /// `what`: what it was started with, often nothing.
    fn new(e: &mut Env, f: &mut Face, what: &str) -> Result<Self>;
    /// It was asked for once more while it was open.
    fn open(&mut self, e: &mut Env, f: &mut Face, what: &str) {}
    fn title(&self) -> String {
        Self::WHICH.name().into()
    }
    fn side(&self, e: &Env) -> Vec<Row<Self::Act>> {
        vec![]
    }
    /// What stands in the bar. Its area is what is left beside the title.
    fn bar(&self, e: &Env, t: &mut Sheet) {}
    fn page(&self, e: &Env, t: &mut Sheet) {}
    /// How much higher the bar is, for what has to stay in sight above the page. `bar` paints that too, below `TOP`.
    fn head(&self, e: &Env, w: f32) -> f32 {
        0.0
    }
    /// How high the bar at the bottom is, and what stands in it.
    fn foot(&self, e: &Env, w: f32) -> f32 {
        0.0
    }
    fn in_foot(&self, e: &Env, t: &mut Sheet) {}
    /// Painted before what is on the page, for those with too much on it to put it into a list. It only has to paint
    /// what the painter sees.
    fn behind(&self, p: &mut Painter, pal: &Palette) {}
    /// The page is laid out, but nothing of it is painted yet: now it can be scrolled.
    fn placed(&mut self, f: &mut Face) {}
    /// The preview wants the next thing.
    fn step(&mut self, f: &mut Face, s: Step) -> Option<Item> {
        None
    }
    /// A window in the window: how wide it is, and what stands in it. As long as it is there nothing else can be done.
    fn panel(&self, e: &Env) -> Option<f32> {
        None
    }
    fn in_panel(&self, e: &Env, t: &mut Sheet) {}
    /// Escape, or a click beside the panel.
    fn shut_panel(&mut self, e: &mut Env, f: &mut Face) {}
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Self::Act) -> Result<()>;
    /// The text in a field is another one now.
    fn typed(&mut self, e: &mut Env, f: &mut Face, id: u16) {}
    /// Enter in a field.
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16) {}
    fn slid(&mut self, e: &mut Env, f: &mut Face, id: u16, v: f32, done: bool) {}
    /// Everything that happens comes here first. True: it is dealt with.
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool> {
        Ok(false)
    }
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<bool> {
        Ok(false)
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()> {
        Ok(())
    }
    /// A click with the right button, on something or beside it.
    fn context(&mut self, e: &mut Env, f: &mut Face, on: Option<Self::Act>) -> Vec<Entry<Self::Act>> {
        vec![]
    }
    fn dropped(&mut self, e: &mut Env, f: &mut Face, files: Vec<String>) {}
    /// Visuals of its own are put into `f.under` and `f.over`, which are empty now.
    fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()> {
        Ok(())
    }
    /// After everything else has been painted.
    fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()> {
        Ok(())
    }
    /// What it paints itself, for those who cannot see it, and which of it the keys are at.
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)> {
        None
    }
    /// They want something of the thing with this number in there. False: a press there will do.
    fn asked(&mut self, e: &mut Env, f: &mut Face, n: usize, a: &uia::Ask) -> bool {
        false
    }
    /// What has layers of its own paints them into a picture of the window here.
    fn portrait(&mut self, e: &Env, f: &Face, p: &mut Painter) {}
    /// It is made and painted, and is to be seen.
    fn show(&mut self, e: &mut Env, f: &mut Face) {
        f.s.show();
    }
    /// May the window be closed?
    fn shut(&mut self, e: &mut Env, f: &mut Face) -> bool {
        true
    }
}

/// A window of any of them.
pub trait Window {
    fn h(&self) -> isize;
    fn which(&self) -> Which;
    fn front(&self);
    fn open(&mut self, e: &mut Env, what: &str);
    fn event(&mut self, e: &mut Env, ev: Ev) -> Result<()>;
    fn paint(&mut self, e: &mut Env) -> Result<()>;
    fn restyle(&mut self, e: &Env);
    fn pictured(&mut self, path: &str);
    fn any(&mut self) -> &mut dyn Any;
    fn step(&mut self, s: Step) -> Option<Item>;
    /// What is in it, for those who cannot see it.
    fn read(&self) -> super::Read;
    /// One of them wants something of the thing with this number in this part. False: a press of the button there will do.
    fn asked(&mut self, e: &mut Env, part: usize, n: usize, a: &uia::Ask) -> bool;
}

enum Press {
    Place(Place),
    Slide(u16, Rect),
    Text(Written),
    Bar(f32, f32),
}
/// Where a place belongs.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    // In this order they are counted.
    Side,
    Top,
    Foot,
    Page,
    Panel,
}

/// The numbers after those of the parts: what an app paints itself, and the menus.
const ALOUD: usize = 5;
const MENU: usize = 8;

pub struct Face {
    pub s: Stage,
    /// Below and above what is painted on the page, but below the bar.
    pub under: ContainerVisual,
    pub over: ContainerVisual,
    pub scroll: Scroll,
    /// What can be typed in.
    pub texts: HashMap<u16, TextBox>,
    pub focus: Option<u16>,
    pub active: bool,
    pub pointer: Option<(f32, f32)>,
    /// What is written: at the side, at the top, at the bottom, on the page, in the panel. Only once somebody has it read.
    heard: [Vec<Heard>; 5],
    /// Everything is to be painted again.
    pub fresh: bool,
    /// Only the bar at the bottom is.
    pub foot_fresh: bool,
    /// The page goes up to the edges and is not scrolled by us.
    pub bare: bool,
    /// The bars are dark, whatever the rest is: a film is behind them.
    pub night: bool,
    nightly: bool,
    /// The bars are out of sight.
    veiled: bool,
    /// The window covers the screen.
    full: bool,
    /// The side bar is put away.
    pub narrow: bool,
    /// Without the three buttons, and not to be moved.
    pub plain: bool,
    which: Which,
    side: bool,
    /// How high the bars are.
    top: f32,
    foot: f32,
    side_y: f32,
    /// How far a step of the wheel goes, where the app rolls something of its own.
    pub pace: Cell<Option<f32>>,
    page: List,
    /// A page that does not scroll is painted in one piece.
    whole: Layer,
    spoilt: bool,
    /// At the side, at the top, at the bottom.
    lists: [List; 3],
    layers: [Layer; 3],
    base: ContainerVisual,
    frost: [Frost; 2],
    here: Frame,
    hover: Frame,
    ring: Frame,
    ringed: Option<(Part, usize)>,
    caret: Caret,
    lights: Lights,
    over_lights: bool,
    menu: Option<Menu<Deed>>,
    gone: Vec<Menu<Deed>>,
    press: Option<Press>,
    from: (f32, f32),
    word: Option<String>,
    said: Layer,
    panel: Option<Panel>,
    left: Option<(Glass, Layer)>,
}
struct Panel {
    glass: Glass,
    layer: Layer,
    list: List,
    r: Rect,
}

impl Face {
    fn new(e: &Env, which: Which, size: (f32, f32), least: (f32, f32), side: bool, bare: bool) -> Result<Face> {
        let keep: HashMap<String, (f32, f32)> = store::load(&sizes());
        let size = keep.get(which.id()).copied().filter(|s| s.0 >= least.0 && s.1 >= least.1).unwrap_or(size);
        let s = Stage::new(&e.gfx, which.name(), size, None)?;
        s.wear(which.app_id(), &e.gfx, which)?;
        let c = &e.gfx.compositor;
        let frame = |line| Frame::new(&e.gfx, (1.0, 1.0), line, Color::WHITE);
        let frost = || Frost::new(&e.gfx, 16.0 * s.scale, Color::BLACK, false);
        Ok(Face {
            under: c.CreateContainerVisual()?,
            over: c.CreateContainerVisual()?,
            scroll: Scroll::new(&e.gfx, e.pal.dark)?,
            texts: HashMap::new(),
            focus: None,
            active: true,
            pointer: None,
            heard: Default::default(),
            fresh: true,
            foot_fresh: false,
            bare,
            night: false,
            nightly: false,
            veiled: false,
            full: false,
            narrow: false,
            plain: false,
            which,
            side,
            top: TOP,
            foot: 0.0,
            side_y: 0.0,
            pace: Cell::new(None),
            page: List::default(),
            whole: e.gfx.layer()?,
            spoilt: true,
            lists: Default::default(),
            layers: [e.gfx.layer()?, e.gfx.layer()?, e.gfx.layer()?],
            base: c.CreateContainerVisual()?,
            frost: [frost()?, frost()?],
            here: frame(0.0)?,
            hover: frame(0.0)?,
            ring: frame(2.0)?,
            ringed: None,
            caret: Caret::new(&e.gfx, e.pal.accent)?,
            lights: Lights::new(e)?,
            over_lights: false,
            menu: None,
            gone: vec![],
            press: None,
            from: (0.0, 0.0),
            word: None,
            said: e.gfx.layer()?,
            panel: None,
            left: None,
            s,
        })
    }
    pub fn h(&self) -> isize {
        self.s.h
    }
    pub fn which(&self) -> Which {
        self.which
    }
    pub fn has_side(&self) -> bool {
        self.side && !self.narrow
    }
    /// Everything right of the side bar.
    pub fn area(&self) -> Rect {
        let x = if self.has_side() { SIDE } else { 0.0 };
        rect(x, 0.0, (self.s.w - x).max(1.0), self.s.hgt.max(1.0))
    }
    /// The same without the bars.
    pub fn room(&self) -> Rect {
        let a = self.area();
        rect(a.x, self.top, a.w, (a.h - self.top - self.foot).max(1.0))
    }
    /// The colours of the bars.
    fn pal(&self, e: &Env) -> Palette {
        if self.night {
            Palette::new(true, e.pal.accent, 0.5)
        } else {
            e.pal
        }
    }
    /// The bars go out of sight, or come back.
    pub fn veil(&mut self, on: bool) -> Result<()> {
        if self.veiled == on {
            return Ok(());
        }
        self.veiled = on;
        let c = self.base.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, if on { 0.0 } else { 1.0 })?;
        a.SetDuration(Duration::from_millis(if on { 420 } else { 160 }).into())?;
        let v: [Visual; 6] =
            [self.frost[0].visual.cast()?, self.frost[1].visual.cast()?, self.layers[1].visual.cast()?, self.layers[2].visual.cast()?, self.lights.layer.visual.cast()?, self.hover.visual.cast()?];
        v.iter().try_for_each(|v| v.StartAnimation(h!("Opacity"), &a))
    }
    pub fn full(&self) -> bool {
        self.full
    }
    /// Cover the whole screen, or be a window again.
    pub fn fill(&mut self, on: bool) {
        if self.full != on {
            self.full = on;
            self.s.fill(on);
            self.fresh = true;
        }
    }
    pub fn text(&self, id: u16) -> &str {
        self.texts.get(&id).map_or("", |t| t.text.as_str())
    }
    pub fn set(&mut self, id: u16, s: &str) {
        self.texts.insert(id, TextBox::new(s));
        self.fresh = true;
    }
    /// A field for a password.
    pub fn secret(&mut self, id: u16) {
        self.texts.insert(id, TextBox { secret: true, ..Default::default() });
        self.fresh = true;
    }
    /// Type there from now on, with everything in it chosen.
    pub fn go_to(&mut self, id: u16) {
        self.texts.entry(id).or_default().select_all();
        self.focus = Some(id);
        self.fresh = true;
    }
    pub fn no_focus(&mut self) {
        self.focus = None;
        self.fresh = true;
    }
    /// Tell something in a few words, for a moment.
    pub fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        uia::say(self.h(), &s);
        self.word = Some(s);
        self.s.timer(3, Some(2600));
        self.fresh = true;
    }
    pub fn timer(&self, id: usize, ms: Option<u32>) {
        self.s.timer(FREE + id, ms);
    }
    /// The page starts at the top again.
    pub fn rewind(&mut self) {
        let _ = self.scroll.to(0.0, None);
    }
    pub fn px(&self, r: Rect) -> Rect {
        let k = self.s.scale;
        rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round(), (r.h * k).round())
    }
    /// The pointer is over something of the app's own.
    pub fn no_hover(&mut self, e: &Env) -> Result<()> {
        self.light(e, false)?;
        self.hover.hide(Duration::from_millis(80))
    }
    /// Is there something to press at this point of the window?
    pub fn stands(&self, x: f32, y: f32) -> bool {
        self.hit(x, y).is_some()
    }
    /// Is something open that keeps everything else waiting?
    pub fn busy(&self) -> bool {
        self.menu.is_some() || self.panel.is_some()
    }
    pub fn pop(&mut self, e: &Env, at: (f32, f32), right: bool, v: Vec<Entry<impl Acts>>) -> Result<()> {
        self.pop_up(e, at, right, v.into_iter().map(Entry::plain).collect())
    }
    fn pop_up(&mut self, e: &Env, at: (f32, f32), right: bool, v: Vec<Entry<Deed>>) -> Result<()> {
        self.close_menu(e)?;
        if v.is_empty() {
            return Ok(());
        }
        let m = Menu::open(e, &self.s, at, right, v)?;
        kit::above(&self.s.root, &m.glass.root)?;
        self.menu = Some(m);
        self.hover.hide(Duration::ZERO)?;
        self.hold();
        Ok(())
    }
    /// A menu below what does `a`.
    pub fn pop_under<A: Acts>(&mut self, e: &Env, a: &A, v: Vec<Entry<A>>) -> Result<()> {
        let r = self.where_is(a).unwrap_or(rect(self.from.0, self.from.1, 0.0, 0.0));
        let right = r.cx() > self.s.w * 0.6;
        self.pop(e, (if right { r.right() } else { r.x }, r.bottom() + 6.0), right, v)
    }
    /// The place in the window of what does `a`.
    pub fn where_is(&self, a: &impl Acts) -> Option<Rect> {
        self.stands_at(Does::Act(a.clone().into()))
    }
    fn stands_at(&self, does: Does) -> Option<Rect> {
        let is = |p: &&Place| p.does == does;
        if let Some(p) = &self.panel {
            return p.list.places.iter().find(is).map(|x| x.r);
        }
        let there = self.lists.iter().flat_map(|l| &l.places).find(is).map(|p| p.r);
        there.or_else(|| self.page.places.iter().find(is).map(|p| self.seen(p.r)))
    }
    fn close_menu(&mut self, e: &Env) -> Result<()> {
        if let Some(m) = self.menu.take() {
            m.leave(e.motion.content_out())?;
            self.gone.push(m);
            self.s.timer(4, Some(260));
            self.hold();
        }
        Ok(())
    }
    /// A place of the page as one of the window.
    pub fn seen(&self, r: Rect) -> Rect {
        if self.bare {
            r
        } else {
            self.scroll.seen(r)
        }
    }
    fn dress(&mut self, e: &Env) -> Result<()> {
        let c = &e.pal;
        self.s.dark(c.dark);
        let root = self.s.root.clone();
        root.Children()?.RemoveAll()?;
        self.under.Children()?.RemoveAll()?;
        self.over.Children()?.RemoveAll()?;
        self.base = behind(&e.gfx, plate(c), e.clear)?;
        let mut scroll = Scroll::new(&e.gfx, c.dark)?;
        let y = self.scroll.goal();
        scroll.place(self.area(), (self.top, 16.0 + self.foot), self.page.high, self.s.scale)?;
        scroll.to(y, None)?;
        self.scroll = scroll;
        let c = &self.pal(e);
        let t = c.sheet(rgb(0x1f1f22).alpha(0.62), rgb(0xfafafc).alpha(0.70));
        let k = self.s.scale;
        let frost = || Frost::new(&e.gfx, 16.0 * k, t, e.clear);
        self.frost = [frost()?, frost()?];
        (self.nightly, self.veiled) = (self.night, false);
        for v in &self.layers {
            v.visual.SetOpacity(1.0)?;
        }
        self.lights.layer.visual.SetOpacity(1.0)?;
        let light = |a: f32| c.wash(a);
        self.here.color(&e.gfx, light(0.12))?;
        self.hover.color(&e.gfx, light(0.075))?;
        self.ring.color(&e.gfx, c.accent)?;
        self.caret = Caret::new(&e.gfx, c.accent)?;
        kit::above(&root, &self.base)?;
        kit::above(&root, &self.under)?;
        kit::above(&root, &self.scroll.root)?;
        kit::above(&root, &self.whole.visual)?;
        kit::above(&root, &self.over)?;
        kit::above(&root, self.scroll.bar())?;
        for i in [0, 1] {
            kit::above(&root, &self.frost[i].visual)?;
            kit::above(&root, &self.layers[i + 1].visual)?;
        }
        kit::above(&root, &self.here.visual)?;
        kit::above(&root, &self.layers[0].visual)?;
        kit::above(&root, &self.hover.visual)?;
        kit::above(&root, &self.lights.layer.visual)?;
        kit::above(&root, &self.said.visual)?;
        kit::above(&root, &self.ring.visual)?;
        kit::above(&root, &self.caret.visual)?;
        (self.menu, self.panel, self.left, self.fresh) = (None, None, None, true);
        self.gone.clear();
        Ok(())
    }
    /// Tell Windows where the window can be taken hold of.
    fn hold(&self) {
        let k = self.s.scale;
        let mut h = win::Hold { bar: vec![rect(0.0, 0.0, self.s.w, TOP).scale(k)], spots: vec![], big: self.lights.r[2].scale(k), fingers: None, pace: self.pace.get() };
        h.spots.extend(self.lists.iter().flat_map(|l| &l.places).map(|p| p.r.scale(k)));
        h.spots.push(self.lights.all().inset(-4.0, -4.0).scale(k));
        if self.busy() || self.plain || self.full {
            h.bar.clear();
            h.big = Rect::default();
        }
        win::hold(self.s.h, h);
    }
    fn light(&mut self, e: &Env, on: bool) -> Result<()> {
        if self.over_lights != on {
            self.over_lights = on;
            self.paint_lights(e)?;
        }
        Ok(())
    }
    fn paint_lights(&mut self, e: &Env) -> Result<()> {
        if self.plain {
            return self.lights.layer.visual.SetIsVisible(false);
        }
        self.lights.paint(&self.s, &self.pal(e), if self.has_side() { 24.0 } else { 20.0 }, 21.0, self.over_lights, self.active)
    }
    fn hit(&self, x: f32, y: f32) -> Option<(Part, &Place)> {
        if let Some(p) = &self.panel {
            return p.list.hit(x, y).map(|s| (Part::Panel, s));
        }
        if let Some(p) = self.lists[0].hit(x, y) {
            return Some((Part::Side, p));
        }
        if let Some(p) = self.lists[1].hit(x, y) {
            return Some((Part::Top, p));
        }
        if let Some(p) = self.lists[2].hit(x, y) {
            return Some((Part::Foot, p));
        }
        if y > self.s.hgt - self.foot {
            return None;
        }
        if self.has_side() && x < SIDE {
            return None;
        }
        let (x, y) = if self.bare { (x, y) } else { self.scroll.inside(x, y)? };
        self.page.hit(x, y).map(|p| (Part::Page, p))
    }
    fn at(&self, part: Part, r: Rect) -> Rect {
        if part == Part::Page {
            self.seen(r)
        } else {
            r
        }
    }
    /// The part of a place that can be seen.
    fn cut(&self, part: Part, r: Rect) -> Option<Rect> {
        let r = self.at(part, r);
        if part != Part::Page || self.bare {
            return Some(r);
        }
        let (a, b) = (r.y.max(self.top), r.bottom().min(self.s.hgt - self.foot));
        (b > a).then(|| rect(r.x, a, r.w, b - a))
    }
    fn look_under(&mut self, e: &Env) -> Result<()> {
        let k = self.s.scale;
        let Some((x, y)) = self.pointer else { return self.hover.hide(Duration::from_millis(80)) };
        let on = self.hit(x, y).map(|(part, p)| (part, p.r, p.glow, p.kind));
        win::cursor(if matches!(on, Some((.., Kind::Field))) { Cursor::Text } else { Cursor::Arrow });
        match on.filter(|o| o.2 >= 0.0).and_then(|(part, r, q, _)| Some((self.cut(part, r)?, q))) {
            Some((r, q)) => self.hover.go(self.px(r), q * k, None, Duration::from_millis(60)),
            None => {
                let _ = e;
                self.hover.hide(Duration::from_millis(80))
            }
        }
    }
    fn written(&self, id: u16) -> Option<Written> {
        if let Some(p) = &self.panel {
            return p.list.fields.iter().find(|f| f.id == id).copied();
        }
        let there = self.lists.iter().flat_map(|l| &l.fields).find(|f| f.id == id).copied();
        there.or_else(|| self.page.fields.iter().find(|f| f.id == id).map(|f| Written { at: self.seen(f.at), ..*f }))
    }
    fn paint_caret(&mut self, e: &Env) -> Result<()> {
        let at = self.focus.and_then(|id| Some((self.written(id)?, self.texts.get(&id)?)));
        let Some((Written { at: r, size, lines, .. }, t)) = at.filter(|_| self.active) else { return self.caret.visual.SetIsVisible(false) };
        let sh = &e.gfx.shared;
        let c = if let Some(l) = kit::flow(sh, t, r.w, size).filter(|_| lines) {
            let c = l.caret(t.caret);
            rect(r.x + c.x, r.y + c.y - kit::lift(&l, t, r.h) + (c.h - size * 1.3) / 2.0, 1.5, size * 1.3)
        } else {
            let x = sh.measure(&t.before(t.caret), size, 400, None).0 - kit::shift(sh, t, r.w, size);
            rect(r.x + x, r.cy() - size * 0.7, 1.5, size * 1.4)
        };
        let shown = t.selection().0 == t.selection().1 && (c.y > self.top - 6.0 || self.panel.is_some() || r.y < TOP);
        self.caret.visual.SetIsVisible(shown)?;
        self.caret.place(c.scale(self.s.scale))?;
        let k = self.s.scale;
        crate::win::caret(self.s.h, (c.x * k) as i32, (c.y * k) as i32, (c.h * k) as i32);
        Ok(())
    }
    /// The ring around what the keyboard is at.
    fn paint_ring(&mut self) -> Result<()> {
        let at = self.ringed.and_then(|(part, i)| {
            let p = self.of(part).places.get(i)?;
            Some((self.cut(part, p.r)?, p.glow.max(6.0)))
        });
        match at {
            Some((r, q)) => self.ring.go(self.px(r.inset(-3.0, -3.0)), (q + 3.0) * self.s.scale, None, Duration::from_millis(60)),
            None => self.ring.hide(Duration::from_millis(60)),
        }
    }
    fn of(&self, part: Part) -> &List {
        match part {
            Part::Side => &self.lists[0],
            Part::Top => &self.lists[1],
            Part::Foot => &self.lists[2],
            Part::Page => &self.page,
            Part::Panel => self.panel.as_ref().map_or(&self.page, |p| &p.list),
        }
    }
    /// What is in this part, for those who cannot see it.
    fn read(&self, part: Part, name: &str) -> uia::Group {
        let k = self.s.scale;
        let heard = &self.heard[part as usize];
        let thing = |p: &Place| {
            let role = match p.kind {
                Kind::Button => Role::Button,
                Kind::Switch(on) => Role::Toggle(on),
                Kind::Pick(on) => Role::Radio(on),
                Kind::Slider(_) => Role::Slider,
                Kind::Field => Role::Field,
            };
            let r = self.cut(part, p.r);
            let mut t = uia::Thing::new(r.unwrap_or_else(|| self.at(part, p.r)).scale(k), kit::called(p.r, Some(&p.name), heard), role);
            t.hidden = r.is_none();
            if let Kind::Slider(v) = p.kind {
                t.value = v;
            }
            if let Does::Field(id) = p.does {
                t.secret = self.texts.get(&id).is_some_and(|t| t.secret);
                t.text = Some(if t.secret { String::new() } else { self.text(id).into() });
            }
            t
        };
        let things = self.of(part).places.iter().map(thing).collect();
        let words = heard.iter().map(|h| (Heard { r: self.at(part, h.r).scale(k), ..h.clone() }, self.cut(part, h.r).is_some())).collect();
        uia::Group { name: name.into(), r: self.lies(part).scale(k), things, heard: words, ..Default::default() }
    }
    /// Where a part of the window is.
    fn lies(&self, part: Part) -> Rect {
        let a = self.area();
        match part {
            Part::Side => rect(0.0, 0.0, a.x, self.s.hgt),
            Part::Top => rect(a.x, 0.0, a.w, self.top),
            Part::Foot => rect(a.x, a.bottom() - self.foot, a.w, self.foot),
            Part::Page => rect(a.x, self.top, a.w, a.h - self.top - self.foot),
            Part::Panel => self.panel.as_ref().map_or(a, |p| p.r),
        }
    }
    /// On to the next place, or the one before.
    fn step(&mut self, e: &Env, back: bool) -> Result<()> {
        let parts: &[Part] = if self.panel.is_some() { &[Part::Panel] } else { &[Part::Side, Part::Top, Part::Page, Part::Foot] };
        let all: Vec<(Part, usize)> = parts.iter().flat_map(|p| (0..self.of(*p).places.len()).map(|i| (*p, i))).collect();
        if all.is_empty() {
            return Ok(());
        }
        let typing = self.focus.and_then(|f| all.iter().position(|(p, i)| self.of(*p).places[*i].does == Does::Field(f)));
        let now = self.ringed.and_then(|r| all.iter().position(|a| *a == r)).or(typing);
        let next = match now {
            Some(i) if back => (i + all.len() - 1) % all.len(),
            Some(i) => (i + 1) % all.len(),
            None => 0,
        };
        let (part, i) = all[next];
        let p = &self.of(part).places[i];
        let (r, field) = (p.r, if let Does::Field(f) = p.does { Some(f) } else { None });
        if part == Part::Page && !self.bare {
            self.scroll.show(r.y - 12.0, r.bottom() + 12.0, e.motion.follow())?;
        }
        self.ringed = Some((part, i)).filter(|_| field.is_none());
        match field {
            Some(f) => self.go_to(f),
            None => self.no_focus(),
        }
        self.paint_ring()
    }
}

fn plate(c: &Palette) -> Color {
    c.sheet(rgb(0x1b1b1e).alpha(0.86), rgb(0xfdfdfe).alpha(0.96))
}
fn sizes() -> std::path::PathBuf {
    rancor_platform::util::data_dir().join("windows.json")
}

/// An app as the frame sees it.
trait Inner {
    fn any(&mut self) -> &mut dyn Any;
    fn title(&self) -> String;
    fn side(&self, e: &Env) -> Vec<Row<Deed>>;
    fn bar(&self, e: &Env, t: &mut Sheet);
    fn page(&self, e: &Env, t: &mut Sheet);
    fn head(&self, e: &Env, w: f32) -> f32;
    fn foot(&self, e: &Env, w: f32) -> f32;
    fn in_foot(&self, e: &Env, t: &mut Sheet);
    fn behind(&self, p: &mut Painter, pal: &Palette);
    fn placed(&mut self, f: &mut Face);
    fn step(&mut self, f: &mut Face, s: Step) -> Option<Item>;
    fn panel(&self, e: &Env) -> Option<f32>;
    fn in_panel(&self, e: &Env, t: &mut Sheet);
    fn shut_panel(&mut self, e: &mut Env, f: &mut Face);
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Deed) -> Result<()>;
    fn typed(&mut self, e: &mut Env, f: &mut Face, id: u16);
    fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16);
    fn slid(&mut self, e: &mut Env, f: &mut Face, id: u16, v: f32, done: bool);
    fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool>;
    fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<bool>;
    fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()>;
    fn context(&mut self, e: &mut Env, f: &mut Face, on: Option<Deed>) -> Vec<Entry<Deed>>;
    fn dropped(&mut self, e: &mut Env, f: &mut Face, files: Vec<String>);
    fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()>;
    fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()>;
    fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)>;
    fn asked(&mut self, e: &mut Env, f: &mut Face, n: usize, a: &uia::Ask) -> bool;
    fn portrait(&mut self, e: &Env, f: &Face, p: &mut Painter);
    fn show(&mut self, e: &mut Env, f: &mut Face);
    fn shut(&mut self, e: &mut Env, f: &mut Face) -> bool;
    fn open(&mut self, e: &mut Env, f: &mut Face, what: &str);
}
macro_rules! same {
    ($(fn $n:ident(&self $(, $a:ident: $t:ty)*) $(-> $r:ty)?;)* mut $(fn $m:ident(&mut self $(, $b:ident: $u:ty)*) $(-> $s:ty)?;)*) => {
        $(fn $n(&self $(, $a: $t)*) $(-> $r)? { Body::$n(self $(, $a)*) })*
        $(fn $m(&mut self $(, $b: $u)*) $(-> $s)? { Body::$m(self $(, $b)*) })*
    };
}
impl<B: Body> Inner for B {
    fn any(&mut self) -> &mut dyn Any {
        self
    }
    fn side(&self, e: &Env) -> Vec<Row<Deed>> {
        Body::side(self, e).into_iter().map(Row::plain).collect()
    }
    fn act(&mut self, e: &mut Env, f: &mut Face, a: Deed) -> Result<()> {
        a.of().map_or(Ok(()), |a| Body::act(self, e, f, a))
    }
    fn context(&mut self, e: &mut Env, f: &mut Face, on: Option<Deed>) -> Vec<Entry<Deed>> {
        Body::context(self, e, f, on.and_then(|a| a.of())).into_iter().map(Entry::plain).collect()
    }
    same! {
        fn title(&self) -> String;
        fn bar(&self, e: &Env, t: &mut Sheet);
        fn page(&self, e: &Env, t: &mut Sheet);
        fn head(&self, e: &Env, w: f32) -> f32;
        fn foot(&self, e: &Env, w: f32) -> f32;
        fn in_foot(&self, e: &Env, t: &mut Sheet);
        fn behind(&self, p: &mut Painter, pal: &Palette);
        fn panel(&self, e: &Env) -> Option<f32>;
        fn in_panel(&self, e: &Env, t: &mut Sheet);
        fn aloud(&self, f: &Face) -> Option<(uia::Group, Option<usize>)>;
        mut
        fn asked(&mut self, e: &mut Env, f: &mut Face, n: usize, a: &uia::Ask) -> bool;
        fn placed(&mut self, f: &mut Face);
        fn step(&mut self, f: &mut Face, s: Step) -> Option<Item>;
        fn shut_panel(&mut self, e: &mut Env, f: &mut Face);
        fn typed(&mut self, e: &mut Env, f: &mut Face, id: u16);
        fn entered(&mut self, e: &mut Env, f: &mut Face, id: u16);
        fn slid(&mut self, e: &mut Env, f: &mut Face, id: u16, v: f32, done: bool);
        fn event(&mut self, e: &mut Env, f: &mut Face, ev: &Ev) -> Result<bool>;
        fn key(&mut self, e: &mut Env, f: &mut Face, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<bool>;
        fn tick(&mut self, e: &mut Env, f: &mut Face, id: usize) -> Result<()>;
        fn dropped(&mut self, e: &mut Env, f: &mut Face, files: Vec<String>);
        fn dress(&mut self, e: &Env, f: &mut Face) -> Result<()>;
        fn paint(&mut self, e: &mut Env, f: &mut Face) -> Result<()>;
        fn portrait(&mut self, e: &Env, f: &Face, p: &mut Painter);
        fn show(&mut self, e: &mut Env, f: &mut Face);
        fn shut(&mut self, e: &mut Env, f: &mut Face) -> bool;
        fn open(&mut self, e: &mut Env, f: &mut Face, what: &str);
    }
}

pub struct Room {
    f: Face,
    b: Box<dyn Inner>,
    /// The letter that comes with a key already dealt with.
    eat: bool,
}
impl Room {
    pub fn new<B: Body>(e: &mut Env, what: &str) -> Result<Room> {
        Self::other::<B>(e, what, B::WHICH)
    }
    /// The same app under another name.
    pub fn other<B: Body>(e: &mut Env, what: &str, which: Which) -> Result<Room> {
        let mut f = Face::new(e, which, B::SIZE, B::LEAST, B::HAS_SIDE, B::BARE)?;
        win::least(f.h(), B::LEAST);
        f.dress(e)?;
        let b = Box::new(B::new(e, &mut f, what)?);
        Room { f, b, eat: false }.ready(e)
    }
    fn ready(mut self, e: &mut Env) -> Result<Room> {
        self.b.dress(e, &mut self.f)?;
        super::drag::accept(self.f.h());
        Window::paint(&mut self, e)?;
        self.b.show(e, &mut self.f);
        Ok(self)
    }
    fn act(&mut self, e: &mut Env, a: Deed) -> Result<()> {
        self.f.fresh = true;
        self.b.act(e, &mut self.f, a)
    }
    fn paint_side(&mut self, e: &Env) -> Result<()> {
        let f = &mut self.f;
        let c = e.pal;
        f.layers[0].visual.SetIsVisible(f.has_side())?;
        if !f.has_side() {
            f.lists[0] = List::default();
            return f.here.hide(Duration::ZERO);
        }
        let rows = self.b.side(e);
        let card = rect(8.0, 8.0, SIDE - 8.0, f.s.hgt - 16.0);
        let (from, to) = (card.y + 44.0, card.bottom() - 6.0);
        let total: f32 = rows.iter().map(|r| r.high()).sum();
        f.side_y = f.side_y.clamp(0.0, (total - (to - from)).max(0.0));
        let mut t = Sheet::new(e, rect(card.x, from, card.w, to - from), &f.texts, f.focus);
        t.draw(card, move |p| {
            let q = 14.0;
            p.fill(card, q, if c.stark { c.solid.alpha(0.0) } else { c.sheet(Color::WHITE.alpha(0.055), Color::WHITE.alpha(0.55)) });
            if c.stark {
                return p.stroke(card.inset(0.5, 0.5), q - 0.5, 1.0, c.line);
            }
            let w = |a: f32| Color::WHITE.alpha(if c.dark { a } else { a * 3.0 });
            p.stroke(card.inset(-0.5, -0.5), q + 0.5, 1.0, Color::BLACK.alpha(if c.dark { 0.28 } else { 0.07 }));
            p.stroke_gradient(card.inset(0.5, 0.5), q - 0.5, 1.0, &[(0.0, w(0.24)), (0.3, w(0.08)), (0.7, w(0.05)), (1.0, w(0.12))], true);
        });
        let mut y = from - f.side_y;
        let mut here = None;
        for row in rows {
            let r = rect(card.x + 8.0, y, card.w - 16.0, 28.0);
            y += row.high();
            if r.y < from - 6.0 || r.bottom() > to + 6.0 {
                continue;
            }
            match row {
                Row::Gap => {}
                Row::Head(s) => t.text(&s, r.inset(9.0, 0.0), 12.0, 600, c.faint),
                Row::Go { glyph, label, note, color, on, act } => {
                    let sign = rect(r.x + 6.0, r.y, 24.0, r.h);
                    match color {
                        Some(k) if glyph == ' ' => t.fill(sign.center(11.0, 11.0), 5.5, k),
                        _ => t.icon(glyph, sign, 15.0, color.unwrap_or(if f.active { c.accent } else { c.dim })),
                    }
                    let nw = if note.is_empty() { 0.0 } else { t.wide(&note, 12.0, 400) + 10.0 };
                    t.right(&note, rect(r.x, r.y, r.w - 10.0, r.h), 12.0, 400, c.faint);
                    t.text(&label, rect(r.x + 36.0, r.y, r.w - 44.0 - nw, r.h), 13.0, if on { 600 } else { 400 }, c.text);
                    t.place(r, &label, if on { -1.0 } else { 8.0 }, act).kind = Kind::Pick(on);
                    if on {
                        here = Some(r);
                    }
                }
            }
        }
        let list = t.done();
        match here {
            Some(r) => f.here.go(f.px(r), 8.0 * f.s.scale, e.motion.follow(), Duration::from_millis(100))?,
            None => f.here.hide(Duration::from_millis(100))?,
        }
        let mut heard = vec![];
        f.layers[0].paint(SIDE + 2.0, f.s.hgt, f.s.scale, |p| heard = p.hear(uia::heard(), |p| list.paint(p, &c, &HashMap::new())))?;
        f.heard[0] = heard;
        f.lists[0] = list;
        Ok(())
    }
    fn paint_foot(&mut self, e: &mut Env) -> Result<()> {
        let f = &mut self.f;
        f.foot_fresh = false;
        f.layers[2].visual.SetIsVisible(f.foot > 0.0)?;
        f.frost[1].visual.SetIsVisible(f.foot > 0.0)?;
        if f.foot <= 0.0 {
            f.lists[2] = List::default();
            return Ok(());
        }
        let c = f.pal(e);
        let a = f.area();
        let r = rect(a.x, a.bottom() - f.foot, a.w, f.foot);
        let mut t = Sheet::new(e, r, &f.texts, f.focus);
        t.c = c;
        t.line(r.x, r.y, r.w);
        self.b.in_foot(e, &mut t);
        let list = t.done();
        let faces = list.faces(e, 0.0, f.s.hgt);
        f.layers[2].visual.SetOffset(Vector3 { X: (r.x * f.s.scale).round(), Y: (r.y * f.s.scale).round(), Z: 0.0 })?;
        let mut heard = vec![];
        f.layers[2].paint(r.w, r.h, f.s.scale, |p| p.inner(rect(-r.x, -r.y, f.s.w, f.s.hgt), |p| heard = p.hear(uia::heard(), |p| list.paint(p, &c, &faces))))?;
        f.heard[2] = heard;
        f.lists[2] = list;
        f.frost[1].place(f.px(r))
    }
    fn paint_top(&mut self, e: &Env) -> Result<()> {
        let f = &mut self.f;
        let c = f.pal(e);
        let a = f.area();
        let left = if f.has_side() || f.plain { a.x + 20.0 } else { 92.0 };
        let title = self.b.title();
        let mut t = Sheet::new(e, rect(left, 0.0, a.right() - 12.0 - left, TOP), &f.texts, f.focus);
        t.c = c;
        self.b.bar(e, &mut t);
        // The title gets what the buttons leave of the row.
        let end = t.list.places.iter().filter(|p| p.r.y < TOP - 8.0).map(|p| p.r.x).fold(a.right() - 12.0, f32::min) - 14.0;
        t.text(&title, rect(left, 0.0, (end - left).max(0.0), TOP), 15.5, 650, if f.active { c.text } else { c.dim });
        if f.scroll.goal() > 1.0 || f.bare && !title.is_empty() {
            t.line(a.x, f.top - 1.0, a.w);
        }
        let list = t.done();
        f.layers[1].visual.SetOffset(Vector3 { X: (a.x * f.s.scale).round(), Y: 0.0, Z: 0.0 })?;
        let mut heard = vec![];
        f.layers[1].paint(a.w, f.top, f.s.scale, |p| p.inner(rect(-a.x, 0.0, f.s.w, f.s.hgt), |p| heard = p.hear(uia::heard(), |p| list.paint(p, &c, &HashMap::new()))))?;
        f.heard[1] = heard;
        f.lists[1] = list;
        Ok(())
    }
    fn paint_page(&mut self, e: &mut Env) -> Result<()> {
        let f = &mut self.f;
        let a = f.area();
        let area = if f.bare { f.room() } else { rect(0.0, 0.0, a.w, (a.h - f.top - f.foot - 16.0).max(1.0)) };
        let mut t = Sheet::new(e, area, &f.texts, f.focus);
        self.b.page(e, &mut t);
        f.page = t.done();
        if f.bare {
            f.page.high = 1.0;
        }
        f.spoilt = true;
        f.heard[3].clear();
        f.scroll.spoil();
        f.whole.visual.SetIsVisible(f.bare)?;
        f.scroll.root.SetIsVisible(!f.bare)?;
        f.scroll.place(a, (f.top, 16.0 + f.foot), f.page.high, f.s.scale)
    }
    /// The bands of the page that can be seen and are not there yet.
    fn paint_bands(&mut self, e: &mut Env) -> Result<()> {
        let f = &mut self.f;
        let pal = e.pal;
        if f.bare {
            if !std::mem::take(&mut f.spoilt) && !f.whole.stale() {
                return Ok(());
            }
            let a = f.room();
            let faces = f.page.faces(e, 0.0, f.s.hgt);
            f.whole.visual.SetOffset(Vector3 { X: (a.x * f.s.scale).round(), Y: (a.y * f.s.scale).round(), Z: 0.0 })?;
            let mut heard = vec![];
            f.whole.paint(a.w, a.h, f.s.scale, |p| p.inner(rect(-a.x, -a.y, f.s.w, f.s.hgt), |p| heard = p.hear(uia::heard(), |p| f.page.paint(p, &pal, &faces))))?;
            f.heard[3] = heard;
            Ok(())
        } else {
            let (from, to) = f.scroll.alive();
            let faces = f.page.faces(e, from, to);
            let heard = &mut f.heard[3];
            f.scroll.paint(|p| {
                self.b.behind(p, &pal);
                for h in p.hear(uia::heard(), |p| f.page.paint(p, &pal, &faces)) {
                    // What lies across two bands is painted twice.
                    if !heard.contains(&h) {
                        heard.push(h);
                    }
                }
            })
        }
    }
    fn paint_panel(&mut self, e: &mut Env) -> Result<()> {
        let f = &mut self.f;
        let Some(w) = self.b.panel(e) else {
            if let Some(p) = f.panel.take() {
                p.glass.pop_out(e.motion.content_out())?;
                f.left = Some((p.glass, p.layer));
                f.s.timer(5, Some(260));
            }
            return Ok(());
        };
        let w = w.min(f.s.w - 40.0);
        // Its height is what stands in it; so it is written once to see how much that is.
        let mut t = Sheet::new(e, rect(0.0, 0.0, w, f.s.hgt), &f.texts, f.focus);
        self.b.in_panel(e, &mut t);
        let h = t.done().high.min(f.s.hgt - 40.0);
        let r = rect(((f.s.w - w) / 2.0).round(), ((f.s.hgt - h) * 0.42).round().max(20.0), w, h);
        let mut t = Sheet::new(e, r, &f.texts, f.focus);
        self.b.in_panel(e, &mut t);
        let list = t.done();
        let k = f.s.scale;
        let all = (f.s.w * k, f.s.hgt * k);
        let px = f.px(r);
        let same = f.panel.as_ref().is_some_and(|p| p.r.w == r.w);
        if !same {
            if let Some(p) = f.panel.take() {
                f.s.root.Children()?.Remove(&p.glass.root)?;
            }
            let glass = Glass::new(&e.gfx, all)?;
            glass.over()?;
            glass.style(&GlassStyle::new(&e.gfx, if e.clear { Backdrop::Live } else { Backdrop::Solid }, k, if e.pal.dark { 0.6 } else { 0.36 })?, &e.pal)?;
            glass.move_to(Shape { rect: px, radius: 20.0 * k }, None)?;
            let layer = e.gfx.layer()?;
            glass.content.Children()?.InsertAtTop(&layer.visual)?;
            kit::above(&f.s.root, &glass.root)?;
            // What belongs to it lies on it.
            for v in [&f.hover.visual, &f.ring.visual] {
                f.s.root.Children()?.Remove(v)?;
                kit::above(&f.s.root, v)?;
            }
            f.s.root.Children()?.Remove(&f.caret.visual)?;
            kit::above(&f.s.root, &f.caret.visual)?;
            glass.pop_in((px.cx(), px.cy()), 0.94, e.motion.popover().mul_f32(0.8))?;
            f.panel = Some(Panel { glass, layer, list: List::default(), r });
            f.ringed = None;
        }
        let faces = list.faces(e, 0.0, f.s.hgt);
        let p = f.panel.as_mut().unwrap();
        p.glass.move_to(Shape { rect: px, radius: 20.0 * k }, e.motion.follow())?;
        p.layer.visual.SetOffset(Vector3 { X: px.x, Y: px.y, Z: 0.0 })?;
        let mut heard = vec![];
        p.layer.paint(r.w, r.h, k, |q| q.inner(rect(-r.x, -r.y, f.s.w, f.s.hgt), |q| heard = q.hear(uia::heard(), |q| list.paint(q, &e.pal, &faces))))?;
        (p.list, p.r) = (list, r);
        f.heard[4] = heard;
        Ok(())
    }
    fn paint_word(&mut self, e: &Env) -> Result<()> {
        let f = &mut self.f;
        let Some(s) = &f.word else { return f.said.visual.SetIsVisible(false) };
        let c = e.pal;
        let a = f.area();
        let w = (e.gfx.shared.measure(s, 13.0, 500, None).0 + 40.0).min(a.w - 30.0);
        let r = rect(a.cx() - w / 2.0, a.bottom() - 58.0 - f.foot, w, 36.0);
        f.said.visual.SetIsVisible(true)?;
        f.said.visual.SetOffset(Vector3 { X: ((r.x - 8.0) * f.s.scale).round(), Y: ((r.y - 8.0) * f.s.scale).round(), Z: 0.0 })?;
        f.said.paint(r.w + 16.0, r.h + 16.0, f.s.scale, |p| {
            let r = rect(8.0, 8.0, r.w, r.h);
            p.fill(r.inset(-1.0, -1.0).offset(0.0, 1.5), 19.0, Color::BLACK.alpha(0.16));
            p.fill(r, 18.0, if c.dark { rgb(0x3a3a3f) } else { rgb(0x2c2c30) });
            p.text(s, r.inset(16.0, 0.0), style(13.0, 500, Color::WHITE, Align::Center));
        })
    }
    fn moved(&mut self, e: &mut Env, (x, y): (f32, f32)) -> Result<()> {
        let f = &mut self.f;
        if let Some(m) = &mut f.menu {
            return m.hover(e, &f.s, Some((x, y)));
        }
        match &f.press {
            Some(Press::Bar(from, at)) => {
                let (from, at) = (*from, *at);
                f.scroll.drag(from, y - at)?;
                return f.scroll.show_bar();
            }
            Some(Press::Slide(id, r)) => {
                let (id, v) = (*id, along(*r, x));
                f.fresh = true;
                self.b.slid(e, f, id, v, false);
                return Ok(());
            }
            Some(Press::Text(w)) => {
                let w = *w;
                if let Some(t) = f.texts.get_mut(&w.id) {
                    t.place(kit::letter(&e.gfx.shared, t, &w, (x, y), false), true);
                    f.fresh = true;
                }
                return Ok(());
            }
            Some(Press::Place(p)) => {
                if !p.r.contains(x, y) {
                    f.hover.hide(Duration::from_millis(80))?;
                }
                return Ok(());
            }
            None => {}
        }
        f.light(e, f.panel.is_none() && f.lights.all().inset(-6.0, -6.0).contains(x, y))?;
        if f.scroll.on_bar(x, y) {
            f.s.timer(1, Some(900));
        }
        f.look_under(e)
    }
    fn pressed(&mut self, e: &mut Env, b: Button, (x, y): (f32, f32), twice: bool) -> Result<()> {
        let f = &mut self.f;
        f.from = (x, y);
        if let Some(m) = &f.menu {
            if m.covers(x, y) {
                return Ok(());
            }
            f.close_menu(e)?;
            if b != Button::Right {
                return Ok(());
            }
        }
        if f.ringed.take().is_some() {
            f.paint_ring()?;
        }
        if f.panel.is_none() && !f.plain {
            if let Some(i) = f.lights.r.iter().position(|r| r.inset(-3.5, -3.5).contains(x, y)).filter(|_| b == Button::Left) {
                use windows::Win32::UI::WindowsAndMessaging::*;
                match i {
                    0 => e.link.event(f.h(), Ev::Close),
                    1 => f.s.command(SC_MINIMIZE),
                    _ => f.s.command(if f.s.big() { SC_RESTORE } else { SC_MAXIMIZE }),
                }
                return Ok(());
            }
        } else if f.panel.as_ref().is_some_and(|p| !p.r.contains(x, y)) {
            if b == Button::Left {
                f.fresh = true;
                self.b.shut_panel(e, f);
            }
            return Ok(());
        }
        if b == Button::Left && f.panel.is_none() && f.scroll.on_bar(x, y) {
            capture(Some(f.h()));
            f.press = Some(Press::Bar(f.scroll.goal(), y));
            return Ok(());
        }
        let on = f.hit(x, y).map(|(part, p)| {
            let mut p = p.clone();
            p.r = f.at(part, p.r);
            p
        });
        if b == Button::Right {
            let v = self.b.context(e, f, on.and_then(|p| if let Does::Act(a) = p.does { Some(a) } else { None }));
            f.fresh = true;
            return f.pop_up(e, (x, y), false, v);
        }
        let Some(p) = on.filter(|_| b == Button::Left) else {
            if f.focus.is_some() {
                f.no_focus();
            }
            return Ok(());
        };
        capture(Some(f.h()));
        match p.does {
            Does::Field(id) => {
                let Some(w) = f.written(id) else { return Ok(()) };
                let fresh = f.focus != Some(id);
                f.focus = Some(id);
                f.fresh = true;
                let t = f.texts.entry(id).or_default();
                if twice {
                    t.select_all();
                } else {
                    t.place(kit::letter(&e.gfx.shared, t, &w, (x, y), fresh), held(VK_SHIFT) && !fresh);
                }
                f.press = Some(Press::Text(w));
            }
            Does::Slide(id) => {
                f.press = Some(Press::Slide(id, p.r));
                f.fresh = true;
                self.b.slid(e, f, id, along(p.r, x), false);
            }
            Does::Act(_) => {
                f.hover.squeeze(1.0 * f.s.scale, e.motion.feedback())?;
                f.press = Some(Press::Place(p));
            }
        }
        Ok(())
    }
    fn released(&mut self, e: &mut Env, b: Button, (x, y): (f32, f32)) -> Result<()> {
        let f = &mut self.f;
        if let Some(m) = &mut f.menu {
            let far = (x - f.from.0).hypot(y - f.from.1) > 6.0;
            let fresh = std::mem::take(&mut m.fresh);
            if let Some(a) = m.pick(x, y).filter(|_| !fresh || far) {
                f.close_menu(e)?;
                return self.act(e, a);
            }
            return Ok(());
        }
        let p = f.press.take();
        if p.is_some() && b == Button::Left {
            capture(None);
        }
        match p {
            Some(Press::Place(p)) => {
                f.hover.squeeze(0.0, e.motion.feedback())?;
                if let (true, Does::Act(a)) = (p.r.contains(x, y), p.does) {
                    self.act(e, a)?;
                }
            }
            Some(Press::Slide(id, r)) => {
                f.fresh = true;
                self.b.slid(e, f, id, along(r, x), true);
            }
            Some(Press::Bar(..)) => f.s.timer(1, Some(900)),
            _ => {}
        }
        Ok(())
    }
    fn key(&mut self, e: &mut Env, k: VIRTUAL_KEY) -> Result<()> {
        let f = &mut self.f;
        if let Some(m) = &mut f.menu {
            return match m.key(e, &f.s, k)? {
                Did::Nothing => Ok(()),
                Did::Close => f.close_menu(e),
                Did::Act(a) => {
                    f.close_menu(e)?;
                    self.act(e, a)
                }
            };
        }
        let (ctrl, shift) = (held(VK_CONTROL) && !held(VK_MENU), held(VK_SHIFT));
        if ctrl && (k == VK_W || k == VK_Q) {
            e.link.event(f.h(), Ev::Close);
            return Ok(());
        }
        if k == VK_TAB && !ctrl {
            return f.step(e, shift);
        }
        if k == VK_ESCAPE && f.panel.is_some() {
            f.fresh = true;
            self.b.shut_panel(e, f);
            return Ok(());
        }
        if let Some(id) = f.focus {
            let lines = f.written(id).filter(|w| w.lines);
            if let Some(w) = lines {
                let t = f.texts.entry(id).or_default();
                if kit::line_key(&e.gfx.shared, t, k, &w, f.s.h) {
                    f.fresh = true;
                    self.b.typed(e, f, id);
                    return Ok(());
                }
            }
            if k == VK_RETURN {
                f.fresh = true;
                self.b.entered(e, f, id);
                return Ok(());
            }
            if k == VK_ESCAPE {
                f.no_focus();
                self.b.key(e, f, k, ctrl, shift)?;
                return Ok(());
            }
            let t = f.texts.entry(id).or_default();
            let was = t.text.clone();
            if kit::edit_key(t, k.0, f.s.h).is_some() {
                let other = t.text != was;
                f.fresh = true;
                if other {
                    self.b.typed(e, f, id);
                }
                return Ok(());
            }
        } else if let (Some((part, i)), VK_RETURN | VK_SPACE) = (f.ringed, k) {
            if let Some(Does::Act(a)) = f.of(part).places.get(i).map(|p| p.does.clone()) {
                return self.act(e, a);
            }
        } else if let (Some((part, i)), VK_LEFT | VK_RIGHT) = (f.ringed, k) {
            if let Some((id, v)) = f.of(part).places.get(i).and_then(|p| if let (Does::Slide(id), Kind::Slider(v)) = (&p.does, p.kind) { Some((*id, v)) } else { None }) {
                f.fresh = true;
                self.b.slid(e, f, id, (v + if k == VK_LEFT { -0.05 } else { 0.05 }).clamp(0.0, 1.0), true);
                return Ok(());
            }
        }
        if self.b.key(e, f, k, ctrl, shift)? {
            f.fresh = true;
            return Ok(());
        }
        if f.focus.is_some() || f.bare || f.panel.is_some() {
            return Ok(());
        }
        let page = f.s.hgt - f.top - f.foot - 60.0;
        let on = e.motion.follow();
        let by = match k {
            VK_UP => -60.0,
            VK_DOWN => 60.0,
            VK_PRIOR => -page,
            VK_NEXT => page,
            VK_HOME => -1e9,
            VK_END => 1e9,
            _ => return Ok(()),
        };
        f.scroll.by(by, on)?;
        self.scrolled(e)
    }
    /// Steps of a trial, one after the other: nobody has to look at it or take their hands off the mouse.
    fn drive(&mut self, e: &mut Env, steps: &str) -> Result<()> {
        for s in steps.split(";;") {
            let (what, with) = s.split_once(' ').unwrap_or((s, ""));
            let mut n = with.split(' ').map(|n| n.parse::<f32>().unwrap_or(0.0));
            let mut n = || n.next().unwrap_or(0.0);
            match what {
                "click" | "right" => {
                    let parts: &[Part] = if self.f.panel.is_some() { &[Part::Panel] } else { &[Part::Page, Part::Top, Part::Side, Part::Foot] };
                    if let Some(p) = self.f.page.places.iter().find(|p| p.name.contains(with)).filter(|_| self.f.panel.is_none() && !self.f.bare) {
                        let r = p.r;
                        self.f.scroll.show(r.y, r.bottom(), None)?;
                    }
                    let find = |all: bool| parts.iter().find_map(|q| self.f.of(*q).places.iter().find(|p| if all { p.name == with } else { p.name.contains(with) }).map(|p| self.f.at(*q, p.r)));
                    match find(true).or_else(|| find(false)) {
                        Some(r) => {
                            let b = if what == "click" { Button::Left } else { Button::Right };
                            self.pressed(e, b, (r.cx(), r.cy()), false)?;
                            self.released(e, b, (r.cx(), r.cy()))?;
                        }
                        None => println!("no such thing: {with}"),
                    }
                }
                "menu" => match self.f.menu.as_ref().and_then(|m| m.named(with)) {
                    Some(a) => {
                        self.f.close_menu(e)?;
                        self.act(e, a)?;
                    }
                    None => println!("not in the menu: {with}"),
                },
                "at" => {
                    let p = (n(), n());
                    let (h, k) = (self.f.h(), self.f.s.scale);
                    let (x, y) = ((p.0 * k) as i32, (p.1 * k) as i32);
                    for ev in [Ev::Move(x, y), Ev::Press(Button::Left, x, y, false), Ev::Release(Button::Left, x, y)] {
                        e.link.event(h, ev);
                    }
                }
                "drag" => {
                    let (a, b) = ((n(), n()), (n(), n()));
                    let (h, k) = (self.f.h(), self.f.s.scale);
                    let px = |v: f32| (v * k) as i32;
                    for ev in [Ev::Move(px(a.0), px(a.1)), Ev::Press(Button::Left, px(a.0), px(a.1), false), Ev::Move(px(b.0), px(b.1)), Ev::Release(Button::Left, px(b.0), px(b.1))] {
                        e.link.event(h, ev);
                    }
                }
                "active" => e.link.event(self.f.h(), Ev::Active(true)),
                "type" => with.chars().for_each(|c| e.link.event(self.f.h(), Ev::Char(c))),
                "key" => {
                    let k = u16::from_str_radix(with, 16).unwrap_or(0);
                    e.link.event(self.f.h(), Ev::Key(k));
                    e.link.event(self.f.h(), Ev::Up(k));
                }
                "close" => e.link.event(self.f.h(), Ev::Close),
                "wheel" => e.link.event(self.f.h(), Ev::Wheel(n() as i32, 500, 400)),
                "size" => self.f.s.resize((n(), n()), None),
                "drop" => self.b.dropped(e, &mut self.f, vec![with.into()]),
                "shot" => {
                    self.f.fresh = true;
                    self.f.pointer = None;
                    Window::paint(self, e)?;
                    self.portrait(e, with)?;
                }
                "list" => {
                    for (n, l) in [("page", &self.f.page), ("side", &self.f.lists[0]), ("top", &self.f.lists[1]), ("foot", &self.f.lists[2])] {
                        l.places.iter().for_each(|p| println!("{n} {:?} {}", p.kind, p.name));
                    }
                }
                _ => self.b.open(e, &mut self.f, s),
            }
            self.f.fresh = true;
            Window::paint(self, e)?;
        }
        Ok(())
    }
    /// The window as a file with a picture, without a screen.
    fn portrait(&mut self, e: &mut Env, path: &str) -> Result<()> {
        let f = &self.f;
        let k = f.s.scale;
        let (w, h) = ((f.s.w * k) as u32, (f.s.hgt * k) as u32);
        let a = f.area();
        let faces = if f.bare { f.page.faces(e, 0.0, f.s.hgt) } else { f.page.faces(e, f.scroll.goal() - f.top, f.scroll.goal() + f.s.hgt) };
        let none = HashMap::new();
        let inside = f.panel.as_ref().map(|p| p.list.faces(e, 0.0, f.s.hgt)).unwrap_or_default();
        let below = f.lists[2].faces(e, 0.0, f.s.hgt);
        let gfx = e.gfx.clone();
        let (c, d) = (e.pal, f.pal(e));
        let shown = self.f.s.hgt;
        let bgra = gfx.offscreen(w, h, k, |p| {
            let all = rect(0.0, 0.0, f.s.w, shown);
            p.fill(all, 0.0, c.sheet(rgb(0x1f1f23), rgb(0xf6f6f8)));
            if f.bare {
                self.b.portrait(e, f, p);
                f.page.paint(p, &c, &faces);
            } else {
                p.inner(rect(a.x, f.top - f.scroll.goal(), a.w, f.page.high.max(1.0)), |p| {
                    self.b.behind(p, &c);
                    f.page.paint(p, &c, &faces)
                });
            }
            if !f.bare {
                self.b.portrait(e, f, p);
            }
            if !f.bare && f.scroll.goal() > 1.0 {
                p.fill(rect(a.x, 0.0, a.w, f.top), 0.0, c.sheet(rgb(0x222226).alpha(0.95), rgb(0xfafafc).alpha(0.95)));
            }
            f.lists[1].paint(p, &d, &none);
            if f.foot > 0.0 {
                p.fill(rect(a.x, a.bottom() - f.foot, a.w, f.foot), 0.0, d.sheet(rgb(0x222226).alpha(0.93), rgb(0xfafafc).alpha(0.94)));
                f.lists[2].paint(p, &d, &below);
            }
            if f.has_side() {
                if let Some(i) = f.lists[0].places.iter().find(|p| p.kind == Kind::Pick(true)) {
                    p.fill(i.r, 8.0, c.mark(0.12, 0.10));
                }
                f.lists[0].paint(p, &c, &none);
            }
            for (i, r) in f.lights.r.iter().enumerate().filter(|_| !f.plain) {
                p.fill(*r, r.h / 2.0, [rgb(0xff5f57), rgb(0xfebc2e), rgb(0x28c840)][i]);
            }
            if let Some(q) = &f.panel {
                p.fill(all, 0.0, Color::BLACK.alpha(0.22));
                p.fill(q.r, 20.0, c.sheet(rgb(0x2b2b30), rgb(0xfafafc)));
                q.list.paint(p, &c, &inside);
            }
            if let Some(m) = &f.menu {
                m.portrait(p, &c);
            }
            if let Some(s) = &f.word {
                p.text(s, rect(a.x, a.bottom() - 58.0 - f.foot, a.w, 36.0), style(13.0, 500, c.text, Align::Center));
            }
        })?;
        rancor_platform::image::save_png(std::path::Path::new(path), &rancor_platform::image::Pixels { w, h, bgra })
    }
    fn scrolled(&mut self, e: &Env) -> Result<()> {
        let f = &mut self.f;
        f.scroll.show_bar()?;
        f.s.timer(1, Some(900));
        f.hover.hide(Duration::ZERO)?;
        f.paint_ring()?;
        f.paint_caret(e)?;
        self.paint_top(e)
    }
}
/// How far along a slider a point is.
fn along(r: Rect, x: f32) -> f32 {
    ((x - r.x - 8.0) / (r.w - 16.0).max(1.0)).clamp(0.0, 1.0)
}

impl Window for Room {
    fn h(&self) -> isize {
        self.f.h()
    }
    fn which(&self) -> Which {
        self.f.which
    }
    fn front(&self) {
        self.f.s.show();
    }
    fn open(&mut self, e: &mut Env, what: &str) {
        self.f.fresh = true;
        if let Some(s) = what.strip_prefix("do:").filter(|_| std::env::var_os("RANCOR_TEST").is_some()) {
            if let Err(e) = self.drive(e, s) {
                eprintln!("{e}");
            }
            return;
        }
        self.b.open(e, &mut self.f, what);
    }
    fn any(&mut self) -> &mut dyn Any {
        self
    }
    fn step(&mut self, s: Step) -> Option<Item> {
        self.b.step(&mut self.f, s)
    }
    fn pictured(&mut self, path: &str) {
        let v: Vec<Rect> = self.f.page.shows(path).collect();
        self.f.spoilt |= !v.is_empty();
        self.f.fresh |= self.f.panel.as_ref().is_some_and(|p| p.list.shows(path).next().is_some());
        self.f.foot_fresh |= self.f.lists[2].shows(path).next().is_some();
        for r in v {
            self.f.scroll.spoil_part(r.y, r.bottom());
        }
    }
    fn restyle(&mut self, e: &Env) {
        let _ = self.f.dress(e).and_then(|_| self.b.dress(e, &mut self.f));
    }
    fn read(&self) -> super::Read {
        let f = &self.f;
        let k = f.s.scale;
        let mut v = vec![];
        if let Some(m) = &f.menu {
            // Its parts have numbers of their own, so that nobody takes them for others.
            v.extend((0..MENU).map(|_| uia::Group::default()));
            let now = m.read(k, &mut v);
            return (v, now);
        }
        let there = if f.panel.is_some() { &[Part::Panel][..] } else { &[Part::Side, Part::Top, Part::Foot, Part::Page] };
        let title = self.b.title();
        let names = [tr("Side bar"), "", "", "", ""];
        for (i, p) in [Part::Side, Part::Top, Part::Foot, Part::Page, Part::Panel].into_iter().enumerate() {
            v.push(if there.contains(&p) { f.read(p, if p == Part::Page { &title } else { names[i] }) } else { uia::Group::default() });
        }
        let mut at = None;
        if let Some((g, n)) = self.b.aloud(f).filter(|_| f.panel.is_none()) {
            v.push(g);
            at = n;
        }
        let mut now = f.ringed.map(|(p, i)| (p as usize, i));
        if let Some(id) = f.focus {
            now = there.iter().find_map(|p| Some((*p as usize, f.of(*p).places.iter().position(|x| x.does == Does::Field(id))?)));
        }
        (v, now.or(at.map(|n| (ALOUD, n))).filter(|_| f.active))
    }
    fn asked(&mut self, e: &mut Env, part: usize, n: usize, a: &uia::Ask) -> bool {
        let f = &mut self.f;
        let Some(p) = [Part::Side, Part::Top, Part::Foot, Part::Page, Part::Panel].get(part).copied() else {
            return part == ALOUD && f.menu.is_none() && self.b.asked(e, f, n, a);
        };
        let Some(place) = f.of(p).places.get(n).cloned() else { return true };
        f.fresh = true;
        let done = match (a, place.does) {
            (uia::Ask::Press, Does::Act(a)) => self.act(e, a),
            (uia::Ask::Value(v), Does::Slide(id)) => {
                self.b.slid(e, f, id, *v, true);
                Ok(())
            }
            (uia::Ask::Text(s), Does::Field(id)) => {
                f.go_to(id);
                f.set(id, s);
                self.b.typed(e, f, id);
                Ok(())
            }
            (_, Does::Field(id)) => {
                f.go_to(id);
                Ok(())
            }
            _ => {
                if p == Part::Page && !f.bare {
                    let _ = f.scroll.show(place.r.y - 12.0, place.r.bottom() + 12.0, None);
                }
                f.no_focus();
                f.ringed = Some((p, n));
                f.paint_ring()
            }
        };
        if let Err(e) = done {
            eprintln!("{e}");
        }
        true
    }
    fn event(&mut self, e: &mut Env, ev: Ev) -> Result<()> {
        if let Ev::Key(k) = ev {
            let (f, k) = (&mut self.f, VIRTUAL_KEY(k));
            self.eat = false;
            // Programs in the terminal know F6 too, so there it is Ctrl+F6.
            if f.menu.is_none() && k == VK_F6 && (held(VK_CONTROL) || !matches!(f.which, super::which::Which::Terminal | super::which::Which::Drop)) {
                self.eat = true;
                return f.step(e, held(VK_SHIFT));
            }
            if f.ringed.is_some() && f.menu.is_none() && f.focus.is_none() {
                match k {
                    VK_ESCAPE => {
                        (f.ringed, self.eat) = (None, true);
                        return f.paint_ring();
                    }
                    VK_RETURN | VK_SPACE | VK_LEFT | VK_RIGHT | VK_TAB if !held(VK_CONTROL) => {
                        self.eat = true;
                        return self.key(e, k);
                    }
                    VK_SHIFT | VK_CONTROL | VK_MENU => {}
                    // Whoever types is back in the text.
                    _ if win::has_alt(f.h()) => {
                        f.ringed = None;
                        f.paint_ring()?;
                    }
                    _ => {}
                }
            }
        }
        if matches!(ev, Ev::Char(_)) && std::mem::take(&mut self.eat) {
            return Ok(());
        }
        if self.b.event(e, &mut self.f, &ev)? {
            return Ok(());
        }
        let f = &mut self.f;
        match ev {
            Ev::Size => {
                if f.s.measure() {
                    f.close_menu(e)?;
                    f.fresh = true;
                }
            }
            Ev::Active(on) => {
                (f.active, f.fresh) = (on, true);
                if !on {
                    f.close_menu(e)?;
                }
            }
            Ev::Close => {
                if self.b.shut(e, f) {
                    if !f.s.big() && !f.full {
                        let mut keep: HashMap<String, (f32, f32)> = store::load(&sizes());
                        keep.insert(f.which.id().into(), (f.s.w, f.s.hgt));
                        let _ = store::save(&sizes(), &keep);
                    }
                    super::drag::refuse(f.h());
                    e.wishes.push(super::Wish::Unroom(f.h()));
                }
            }
            Ev::Move(x, y) => {
                let p = f.s.point(x, y);
                f.pointer = Some(p);
                self.moved(e, p)?;
            }
            Ev::Leave => {
                f.pointer = None;
                f.hover.hide(Duration::from_millis(80))?;
                f.light(e, false)?;
                if let Some(m) = &mut f.menu {
                    m.hover(e, &f.s, None)?;
                }
            }
            Ev::Press(b, x, y, twice) => {
                let p = f.s.point(x, y);
                f.pointer = Some(p);
                self.pressed(e, b, p, twice)?;
            }
            Ev::Release(b, x, y) => {
                let p = f.s.point(x, y);
                self.released(e, b, p)?;
            }
            Ev::Lost => f.press = None,
            Ev::Wheel(d, x, _) => {
                f.close_menu(e)?;
                if f.panel.is_some() {
                    return Ok(());
                }
                if f.has_side() && !f.bare && f.s.point(x, 0).0 < SIDE {
                    f.side_y -= d as f32 * 0.6;
                    return self.paint_side(e);
                }
                if !f.bare {
                    f.scroll.wheel(d, &e.motion)?;
                    self.scrolled(e)?;
                }
            }
            Ev::Key(k) => self.key(e, VIRTUAL_KEY(k))?,
            Ev::Char(c) => {
                if held(VK_CONTROL) && !held(VK_MENU) || c < ' ' || c == '\u{7f}' {
                    return Ok(());
                }
                if let Some(id) = f.focus.filter(|_| f.menu.is_none()) {
                    let lines = f.written(id).is_some_and(|w| w.lines);
                    let t = f.texts.entry(id).or_default();
                    if lines {
                        t.write(c.encode_utf8(&mut [0; 4]));
                    } else {
                        t.insert(c.encode_utf8(&mut [0; 4]));
                    }
                    f.fresh = true;
                    self.b.typed(e, f, id);
                }
            }
            Ev::Timer(1) => {
                f.s.timer(1, None);
                if !matches!(f.press, Some(Press::Bar(..))) {
                    f.scroll.hide_bar()?;
                }
            }
            Ev::Timer(3) => {
                f.s.timer(3, None);
                (f.word, f.fresh) = (None, true);
            }
            Ev::Timer(4) => {
                f.s.timer(4, None);
                for m in f.gone.drain(..) {
                    f.s.root.Children()?.Remove(&m.glass.root)?;
                }
            }
            Ev::Timer(5) => {
                f.s.timer(5, None);
                if let Some((g, _)) = f.left.take() {
                    f.s.root.Children()?.Remove(&g.root)?;
                }
            }
            Ev::Timer(id) if id >= FREE => {
                self.b.tick(e, f, id - FREE)?;
            }
            Ev::Drag(at) => super::drag::answer(at.is_some(), false),
            Ev::Drop(v, ..) => {
                f.fresh = true;
                self.b.dropped(e, f, v);
            }
            _ => {}
        }
        Ok(())
    }
    fn paint(&mut self, e: &mut Env) -> Result<()> {
        if self.f.night != self.f.nightly {
            self.restyle(e);
        }
        if !self.f.fresh && self.f.foot_fresh {
            self.paint_foot(e)?;
        }
        if std::mem::take(&mut self.f.fresh) {
            let all = Vector2 { X: self.f.s.w * self.f.s.scale, Y: self.f.s.hgt * self.f.s.scale };
            for v in [&self.f.here, &self.f.hover, &self.f.ring] {
                v.visual.SetSize(all)?;
            }
            self.f.top = TOP + self.b.head(e, self.f.area().w);
            self.f.foot = self.b.foot(e, self.f.area().w);
            self.paint_page(e)?;
            self.b.placed(&mut self.f);
            self.paint_side(e)?;
            self.paint_top(e)?;
            self.paint_foot(e)?;
            self.paint_panel(e)?;
            self.paint_word(e)?;
            let f = &mut self.f;
            let a = f.area();
            f.frost[0].place(f.px(rect(a.x, 0.0, a.w, f.top)))?;
            f.paint_lights(e)?;
            f.hold();
            f.s.title(&match self.b.title() {
                t if t.is_empty() || t == f.which.name() => f.which.name().into(),
                t => format!("{t} – {}", f.which.name()),
            });
            f.paint_caret(e)?;
            f.paint_ring()?;
            if f.pointer.is_some() && f.press.is_none() && f.menu.is_none() {
                f.look_under(e)?;
            }
        }
        self.paint_bands(e)?;
        self.b.paint(e, &mut self.f)
    }
}

/// The same as `tell` for what changes nothing that we paint.
pub fn hint<B: Body>(link: &Link, h: isize, say: impl FnOnce(&mut B, &mut Env, &mut Face) + Send + 'static) {
    link.send(move |a| {
        let e = &mut a.env;
        if let Some(r) = a.rooms.iter_mut().find(|r| r.h() == h).and_then(|r| r.any().downcast_mut::<Room>()) {
            if let Some(b) = r.b.any().downcast_mut::<B>() {
                say(b, e, &mut r.f);
            }
        }
    });
}
/// Tell an app what a thread has found out. It may be closed by then.
pub fn tell<B: Body>(link: &Link, h: isize, say: impl FnOnce(&mut B, &mut Env, &mut Face) + Send + 'static) {
    link.send(move |a| {
        let e = &mut a.env;
        if let Some(r) = a.rooms.iter_mut().find(|r| r.h() == h).and_then(|r| r.any().downcast_mut::<Room>()) {
            r.f.fresh = true;
            if let Some(b) = r.b.any().downcast_mut::<B>() {
                say(b, e, &mut r.f);
            }
        }
    });
}
/// The words for "nothing found".
pub fn nothing() -> &'static str {
    tr("Nothing found")
}

//! What both windows are made of: painted panes with places to click, menus, buttons.
use super::win::Stage;
use super::Env;
use crate::craft::{Craft, Node};
use crate::ui::{g, Role};
use crate::uia::{self, Group, Thing};
use rancor_compose::painter::Heard;
use rancor_compose::parts::Frame;
use rancor_compose::{Align, Backdrop, Bitmap, Glass, GlassStyle, Layer, Painter, Shape, TextStyle};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::i18n::{plural, tr};
use rancor_core::tags::TAGS;
use rancor_core::{rect, Rect};
use rancor_platform::offers::Offer;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::*;
use windows_numerics::Vector3;

pub fn style(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

pub struct Spot<A> {
    pub r: Rect,
    pub act: A,
    /// Corner radius of the light under the pointer; negative: none.
    pub glow: f32,
}

/// Without a light under the pointer: this one is chosen; it is no choice at all; it could be chosen.
pub const CHOSEN: f32 = -1.0;
pub const DARK: f32 = -2.0;
pub const CHOICE: f32 = -3.0;

/// A part of the window that is painted as one. Everything in it is given in places of the window.
pub struct Pane<A> {
    pub layer: Layer,
    pub spots: Vec<Spot<A>>,
    /// What is written in it, once somebody has it read to them.
    pub heard: Vec<Heard>,
}
impl<A> Pane<A> {
    pub fn new(e: &Env) -> Result<Pane<A>> {
        Ok(Pane { layer: e.gfx.layer()?, spots: vec![], heard: vec![] })
    }
    pub fn paint(&mut self, s: &Stage, at: Rect, draw: impl FnOnce(&mut Painter, &mut Vec<Spot<A>>)) -> Result<()> {
        let mut spots = vec![];
        self.layer.visual.SetOffset(Vector3 { X: (at.x * s.scale).round(), Y: (at.y * s.scale).round(), Z: 0.0 })?;
        let mut heard = vec![];
        self.layer.paint(at.w, at.h, s.scale, |p| p.inner(rect(-at.x, -at.y, s.w, s.hgt), |p| heard = p.hear(uia::heard(), |p| draw(p, &mut spots))))?;
        (self.spots, self.heard) = (spots, heard);
        Ok(())
    }
    /// For those who cannot see it. `name`: what something does that has no words on it.
    pub fn read<N: AsRef<str>>(&self, k: f32, name: impl Fn(&A) -> Option<N>) -> Group {
        let role = |glow: f32| match glow {
            CHOSEN => Role::Radio(true),
            CHOICE => Role::Radio(false),
            _ => Role::Button,
        };
        let things = self.spots.iter().map(|s| Thing::new(s.r.scale(k), called(s.r, name(&s.act).as_ref().map(|n| n.as_ref()), &self.heard), role(s.glow))).collect();
        Group { things, heard: self.heard.iter().map(|h| (Heard { r: h.r.scale(k), ..h.clone() }, true)).collect(), ..Default::default() }
    }
}
/// What something is called: its own name, or the words on it, or what its sign means.
pub fn called(r: Rect, name: Option<&str>, heard: &[Heard]) -> String {
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        return n.into();
    }
    let on = || heard.iter().filter(|h| r.contains(h.r.cx(), h.r.cy()));
    let words: Vec<&str> = on().filter(|h| h.text.chars().any(char::is_alphanumeric)).map(|h| h.text.as_str()).collect();
    if !words.is_empty() {
        return words.join(", ");
    }
    on().find_map(|h| meaning(h.text.chars().next()?)).unwrap_or_default().into()
}
/// What a sign stands for when it is a button.
fn meaning(c: char) -> Option<&'static str> {
    Some(match c {
        g::LEFT | g::BACK => tr("Back"),
        g::RIGHT => tr("Forward"),
        g::CLOSE => tr("Close"),
        g::SEARCH => tr("Search"),
        g::ADD => tr("New"),
        g::MORE => tr("More"),
        '\u{E8CB}' => tr("Sort by"),
        g::BOARD => tr("As icons"),
        '\u{E8FD}' => tr("As a list"),
        '\u{E90D}' => tr("As columns"),
        g::EJECT => tr("Eject"),
        g::EDIT => tr("Edit"),
        g::CUT => tr("Cut"),
        g::TEXT => tr("Text"),
        g::SIGN => tr("Pages and signature"),
        g::PLAY => tr("Play"),
        g::PAUSE => tr("Pause"),
        g::MUTE => tr("Unmute"),
        c if c == g::VOLUME[2] => tr("Mute"),
        g::UNDO => tr("Undo"),
        g::REDO => tr("Redo"),
        g::TURN => tr("Turn right"),
        g::CROP => tr("Crop"),
        g::ZOOM => tr("Zoom in"),
        g::DELETE => tr("Delete"),
        g::COPY => tr("Copy"),
        g::SAVE => tr("Save"),
        g::OPEN => tr("Open"),
        _ => return None,
    })
}
/// The three buttons of a window.
pub fn read_lights(l: &Lights, k: f32) -> Group {
    let names = [tr("Close"), tr("Minimise"), tr("Full screen")];
    let things = l.r.iter().zip(names).filter(|l| l.0.w > 0.0).map(|(r, n)| Thing::new(r.scale(k), n, Role::Button)).collect();
    Group { name: tr("Window").into(), things, ..Default::default() }
}
pub fn spot<A>(v: &mut Vec<Spot<A>>, r: Rect, glow: f32, act: A) {
    v.push(Spot { r, act, glow });
}

/// A thin piece of glass for a group of buttons.
pub fn capsule(p: &Painter, c: &Palette, r: Rect) {
    let q = r.h / 2.0;
    p.fill(r, q, c.sheet(Color::WHITE.alpha(0.075), Color::WHITE.alpha(0.72)));
    if c.stark {
        return p.stroke(r.inset(0.5, 0.5), q - 0.5, 1.0, c.line);
    }
    let w = |a: f32| Color::WHITE.alpha(if c.dark { a } else { a * 3.0 });
    if !c.dark {
        p.stroke(r.inset(-0.5, -0.5), q + 0.5, 1.0, Color::BLACK.alpha(0.07));
    }
    p.stroke_gradient(r.inset(0.5, 0.5), q, 1.0, &[(0.0, w(0.26)), (0.4, w(0.08)), (0.7, w(0.04)), (1.0, w(0.14))], true);
}
/// A glyph as a button of a capsule; faint when there is nothing to do.
pub fn glyph<A>(p: &Painter, c: &Palette, v: &mut Vec<Spot<A>>, r: Rect, icon: char, on: bool, act: A) {
    p.icon(icon, r, 14.0, if on { c.text } else { c.faint.alpha(c.faint.a * 0.6) });
    if on {
        spot(v, r.inset(2.0, 2.0), (r.h - 4.0) / 2.0, act);
    }
}

/// A dot by which something is pulled.
pub fn dot(p: &Painter, c: &Palette, (x, y): (f32, f32)) {
    p.circle(x, y, 5.5, Color::BLACK.alpha(0.28));
    p.circle(x, y, 4.75, Color::WHITE);
    p.circle(x, y, 3.25, c.accent);
}
/// Thick corners around the part of a picture that stays.
pub fn corners(p: &Painter, r: Rect) {
    p.stroke(r.inset(-1.0, -1.0), 0.0, 1.0, Color::WHITE.alpha(0.9));
    let (long, thick) = (20f32.min(r.w / 2.0).min(r.h / 2.0), 3.5);
    for (x, y, dx, dy) in [(r.x, r.y, 1.0, 1.0), (r.right(), r.y, -1.0, 1.0), (r.x, r.bottom(), 1.0, -1.0), (r.right(), r.bottom(), -1.0, -1.0)] {
        let (x, y) = (x - dx * thick / 2.0, y - dy * thick / 2.0);
        p.line((x, y), (x + dx * long, y), thick, Color::WHITE);
        p.line((x, y), (x, y + dy * long), thick, Color::WHITE);
    }
}

/// The three lights: close, put away, make big.
pub struct Lights {
    pub layer: Layer,
    pub r: [Rect; 3],
}
impl Lights {
    pub fn new(e: &Env) -> Result<Lights> {
        Ok(Lights { layer: e.gfx.layer()?, r: [Rect::default(); 3] })
    }
    pub fn all(&self) -> Rect {
        rect(self.r[0].x, self.r[0].y, self.r[2].right() - self.r[0].x, self.r[0].h)
    }
    /// `over`: the pointer is near them, so they show what they do.
    pub fn paint(&mut self, s: &Stage, c: &Palette, x: f32, y: f32, over: bool, active: bool) -> Result<()> {
        let d = 13.0;
        self.r = [0.0, 1.0, 2.0].map(|i| rect(x + i * 20.0, y, d, d));
        self.layer.visual.SetOffset(Vector3 { X: ((x - 2.0) * s.scale).round(), Y: ((y - 2.0) * s.scale).round(), Z: 0.0 })?;
        self.layer.paint(d * 3.0 + 18.0, d + 4.0, s.scale, |p| {
            for (i, (col, icon)) in [(0xff5f57, g::CLOSE), (0xfebc2e, '\u{E738}'), (0x28c840, if s.big() { g::MIDDLE } else { g::FULL })].into_iter().enumerate() {
                let r = rect(2.0 + i as f32 * 20.0, 2.0, d, d);
                let col = if active || over { rgb(col) } else { c.text.alpha(0.18) };
                p.fill(r, d / 2.0, col);
                p.stroke(r.inset(0.25, 0.25), d / 2.0, 0.5, Color::BLACK.alpha(0.16));
                if over {
                    p.icon(icon, r, 7.5, Color::BLACK.alpha(0.58));
                }
            }
        })
    }
}

#[derive(Clone)]
pub enum Entry<A> {
    Do {
        glyph: Option<char>,
        label: String,
        keys: &'static str,
        act: A,
        ticked: bool,
    },
    /// Something another program offers, with its own picture. Faint when it cannot be done now.
    App {
        icon: Option<Rc<Bitmap>>,
        label: String,
        act: A,
        on: bool,
        ticked: bool,
    },
    /// Opens another menu beside it. An empty one is still being asked for.
    Sub {
        glyph: Option<char>,
        icon: Option<Rc<Bitmap>>,
        label: String,
        kids: Vec<Entry<A>>,
    },
    Line,
    Head(String),
    /// One of a row of coloured dots.
    Dot {
        color: Color,
        on: bool,
        act: A,
    },
}
impl<A: super::sheet::Acts> Entry<A> {
    /// The same for the frame, which does not know the app.
    pub fn plain(self) -> Entry<super::sheet::Deed> {
        match self {
            Entry::Do { glyph, label, keys, act, ticked } => Entry::Do { glyph, label, keys, act: act.into(), ticked },
            Entry::App { icon, label, act, on, ticked } => Entry::App { icon, label, act: act.into(), on, ticked },
            Entry::Sub { glyph, icon, label, kids } => Entry::Sub { glyph, icon, label, kids: kids.into_iter().map(Entry::plain).collect() },
            Entry::Line => Entry::Line,
            Entry::Head(s) => Entry::Head(s),
            Entry::Dot { color, on, act } => Entry::Dot { color, on, act: act.into() },
        }
    }
}
pub fn entry<A>(glyph: char, label: &str, keys: &'static str, act: A) -> Entry<A> {
    Entry::Do { glyph: Some(glyph), label: label.into(), keys, act, ticked: false }
}
pub fn tick<A>(on: bool, label: &str, act: A) -> Entry<A> {
    Entry::Do { glyph: None, label: label.into(), keys: "", act, ticked: on }
}
pub fn sub<A>(glyph: char, label: &str, kids: Vec<Entry<A>>) -> Entry<A> {
    Entry::Sub { glyph: Some(glyph), icon: None, label: label.into(), kids }
}
/// Everything that can be made of these files without opening them.
pub fn crafts<A>(files: &[String], act: &dyn Fn(Craft) -> A) -> Option<Entry<A>> {
    fn entries<A>(v: Vec<Node>, act: &dyn Fn(Craft) -> A) -> Vec<Entry<A>> {
        v.into_iter()
            .map(|n| match n {
                Node::One(i, l, c) => entry(i, &l, "", act(c)),
                Node::Many(i, l, k) => sub(i, &l, entries(k, act)),
            })
            .collect()
    }
    let there = crate::win::there();
    let mut v = entries(crate::craft::offers(files, there), act);
    for (icon, name, id) in if there { crate::friends::known() } else { vec![] } {
        v.push(entry(icon, &tr("Send to {}").replace("{}", &name), "", act(Craft::Send(id))));
    }
    (!v.is_empty()).then(|| sub(g::BRUSH, tr("Quick actions"), v))
}
/// Do it: some of it is left to the bar, some is looked at in the preview. What is left is a job for the window.
pub fn craft(e: &mut Env, c: Craft, files: Vec<String>) -> Option<rancor_platform::folder::Job> {
    use crate::craft;
    if let (Craft::Safe | Craft::Edit, Some(f)) = (&c, files.first()) {
        let to = format!("{}{f}", if c == Craft::Safe { craft::SAFE } else { craft::EDIT });
        e.link.send(move |a| a.asked(super::What::Preview, &to));
        return None;
    }
    if (craft::long(&c) || matches!(c, Craft::Codes | Craft::Send(_) | Craft::Ask(_))) && craft::hand(&c, &files) {
        return None;
    }
    craft::job(&c, &files, "").map(|j| j.2)
}
/// What other programs offer, as entries.
pub fn offered<A>(v: Vec<Offer>, act: &dyn Fn(u32) -> A) -> Vec<Entry<A>> {
    v.into_iter()
        .map(|o| {
            let icon = o.icon.map(|p| Bitmap::new(p.w, p.h, p.bgra));
            if o.sub.is_empty() {
                Entry::App { icon, label: o.label, act: act(o.id), on: o.on, ticked: o.ticked }
            } else {
                Entry::Sub { glyph: None, icon, label: o.label, kids: offered(o.sub, act) }
            }
        })
        .collect()
}

/// What came from other programs goes into the menu: new kinds of files into one submenu, the rest into another,
/// with `all` at its end.
pub fn fill_offers<A: Clone>(m: &mut Menu<A>, e: &Env, s: &Stage, v: Vec<Offer>, act: impl Fn(u32) -> A, all: Option<A>) -> Result<()> {
    let (news, rest): (Vec<Offer>, Vec<Offer>) = v.into_iter().partition(|o| o.news);
    let mut kids = offered(rest, &act);
    if kids.is_empty() {
        kids.push(Entry::Head(tr("Nothing for this").into()));
    }
    if let Some(a) = all {
        kids.push(Entry::Line);
        kids.push(entry(g::MORE, tr("The menu of Windows…"), "", a));
    }
    let mut new: Vec<Entry<A>> = news.into_iter().flat_map(|o| offered(o.sub, &act)).collect();
    if new.is_empty() {
        new.push(Entry::Head(tr("Nothing for this").into()));
    }
    m.fill(e, s, tr("New"), new)?;
    m.fill(e, s, tr("From your apps"), kids)
}

/// A menu of glass over the window, and the one that has opened from it.
pub struct Menu<A> {
    pub glass: Glass,
    _layer: Layer,
    lead: Frame,
    pub r: Rect,
    rows: Vec<Rect>,
    pub entries: Vec<Entry<A>>,
    pub at: Option<usize>,
    /// Opened by a press that has not been let go yet.
    pub fresh: bool,
    kid: Option<(usize, Box<Menu<A>>)>,
    /// Where the pointer was.
    last: (f32, f32),
}
/// What a key did to a menu.
pub enum Did<A> {
    Nothing,
    Close,
    Act(A),
}
const PAD: f32 = 6.0;
const DOT: f32 = 25.0;
/// Where the dot with this number begins.
fn left_of(n: usize) -> f32 {
    PAD + 4.0 + n as f32 * 26.0
}
impl<A: Clone> Menu<A> {
    /// `at`: the upper left corner, or the upper right one. It stays inside the window.
    pub fn open(e: &Env, s: &Stage, at: (f32, f32), right: bool, entries: Vec<Entry<A>>) -> Result<Menu<A>> {
        Self::beside(e, s, at, right, None, entries)
    }
    /// `other`: where the right side of the menu goes if there is no room for the left one at `at`.
    fn beside(e: &Env, s: &Stage, at: (f32, f32), right: bool, other: Option<f32>, entries: Vec<Entry<A>>) -> Result<Menu<A>> {
        let c = &e.pal;
        let sh = &e.gfx.shared;
        let wide = |t: &str, z| sh.measure(t, z, 400, None).0;
        let (mut w, mut h) = (170.0f32, PAD);
        let left = if entries.iter().any(|e| !matches!(e, Entry::Line | Entry::Head(_) | Entry::Dot { .. })) { 32.0 } else { 12.0 };
        let mut rows = vec![];
        let mut dots = 0;
        for e in &entries {
            if matches!(e, Entry::Dot { .. }) {
                rows.push((h - if dots > 0 { DOT + 2.0 } else { 0.0 }, DOT));
                h += if dots > 0 { 0.0 } else { DOT + 2.0 };
                dots += 1;
                w = w.max(left_of(dots) + PAD);
                continue;
            }
            let (y, high) = (
                h,
                match e {
                    Entry::Do { label, keys, .. } => {
                        w = w.max(left + wide(label, 13.0) + if keys.is_empty() { 0.0 } else { 28.0 + wide(keys, 12.0) } + 26.0);
                        28.0
                    }
                    Entry::App { label, .. } | Entry::Sub { label, .. } => {
                        w = w.max((left + wide(label, 13.0) + 40.0).min(380.0));
                        28.0
                    }
                    Entry::Dot { .. } => 0.0,
                    Entry::Line => 11.0,
                    Entry::Head(_) => 24.0,
                },
            );
            rows.push((y, high));
            h += high;
        }
        h += PAD;
        let mut x = if right { at.0 - w } else { at.0 };
        if let Some(o) = other.filter(|_| x + w > s.w - 8.0) {
            x = o - w;
        }
        // Where there is no room below the pointer it opens upwards; beside another one it moves up as far as it has to.
        let y = match other {
            _ if at.1 + h <= s.hgt - 8.0 => at.1,
            None => (at.1 - h).max(8.0).min((s.hgt - h - 8.0).max(8.0)),
            Some(_) => (s.hgt - h - 8.0).max(8.0),
        };
        let r = rect(x.clamp(8.0, (s.w - w - 8.0).max(8.0)), y, w, h);
        let k = s.scale;
        let px = |r: Rect| rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round(), (r.h * k).round());
        let glass = Glass::new(&e.gfx, (s.w * k, s.hgt * k))?;
        glass.over()?;
        glass.style(&GlassStyle::new(&e.gfx, if e.clear { Backdrop::Live } else { Backdrop::Solid }, k, if c.dark { 0.6 } else { 0.36 })?, c)?;
        glass.move_to(Shape { rect: px(r), radius: 13.0 * k }, None)?;
        let lead = Frame::new(&e.gfx, (s.w * k, s.hgt * k), 0.0, c.mark(0.15, 0.08))?;
        glass.content.Children()?.InsertAtTop(&lead.visual)?;
        let layer = e.gfx.layer()?;
        layer.visual.SetOffset(Vector3 { X: px(r).x, Y: px(r).y, Z: 0.0 })?;
        layer.paint(r.w, r.h, k, |p| {
            let mut n = 0;
            for (e, (y, high)) in entries.iter().zip(&rows) {
                let row = rect(PAD, *y, w - 2.0 * PAD, *high);
                let sign = rect(row.x + 4.0, row.y, 22.0, row.h);
                let name = rect(left, row.y, row.right() - left - 8.0, row.h);
                match e {
                    Entry::Dot { color, on, .. } => {
                        let r = rect(left_of(n), *y, DOT, DOT).center(15.0, 15.0);
                        n += 1;
                        p.fill(r, 7.5, *color);
                        p.stroke(r.inset(0.5, 0.5), 7.0, 1.0, Color::BLACK.alpha(0.16));
                        if *on {
                            p.icon(g::CHECK, r, 8.5, Color::WHITE);
                        }
                    }
                    Entry::Line => p.fill(rect(row.x + 8.0, row.cy() - 0.5, row.w - 16.0, 1.0), 0.0, c.line),
                    Entry::Head(t) => p.text(t, rect(row.x + 9.0, row.y, row.w - 18.0, row.h), style(12.0, 600, c.dim, Align::Left)),
                    Entry::Do { glyph, label, keys, ticked, .. } => {
                        match glyph {
                            Some(gl) => p.icon(*gl, sign, 14.0, c.text),
                            None if *ticked => p.icon(g::CHECK, sign, 12.0, c.text),
                            _ => {}
                        }
                        p.text(label, name, style(13.0, 400, c.text, Align::Left));
                        p.text(keys, rect(left, row.y, row.right() - left - 10.0, row.h), style(12.0, 400, c.dim, Align::Right));
                    }
                    Entry::App { icon, label, on, ticked, .. } => {
                        match icon {
                            _ if *ticked => p.icon(g::CHECK, sign, 12.0, c.text),
                            Some(b) => p.image_fit(b, sign.center(16.0, 16.0), if *on { 1.0 } else { 0.4 }),
                            None => {}
                        }
                        p.text(label, name, style(13.0, 400, if *on { c.text } else { c.faint }, Align::Left));
                    }
                    Entry::Sub { glyph, icon, label, .. } => {
                        match (glyph, icon) {
                            (Some(gl), _) => p.icon(*gl, sign, 14.0, c.text),
                            (_, Some(b)) => p.image_fit(b, sign.center(16.0, 16.0), 1.0),
                            _ => {}
                        }
                        p.text(label, rect(name.x, name.y, name.w - 18.0, name.h), style(13.0, 400, c.text, Align::Left));
                        p.icon('\u{E76C}', rect(row.right() - 22.0, row.y, 16.0, row.h), 9.5, c.dim);
                    }
                }
            }
        })?;
        glass.content.Children()?.InsertAtTop(&layer.visual)?;
        glass.pop_in(((if x < at.0 { r.right() } else { r.x }) * k, (if y < at.1 { r.bottom() } else { r.y }) * k), 1.0, e.motion.popover().mul_f32(0.6))?;
        let mut n = 0;
        let place = |(e, (y, high)): (&Entry<A>, (f32, f32))| match e {
            Entry::Dot { .. } => {
                n += 1;
                rect(r.x + left_of(n - 1), r.y + y, DOT, DOT)
            }
            _ => rect(r.x + PAD, r.y + y, w - 2.0 * PAD, high),
        };
        let rows = entries.iter().zip(rows).map(place).collect();
        Ok(Menu { glass, _layer: layer, lead, r, rows, entries, at: None, fresh: true, kid: None, last: at })
    }
    /// What the line with this name does, also in the menus below this one.
    pub fn named(&self, name: &str) -> Option<A> {
        fn look<A: Clone>(v: &[Entry<A>], name: &str) -> Option<A> {
            v.iter().find_map(|e| match e {
                Entry::Do { label, act, .. } if label.contains(name) => Some(act.clone()),
                Entry::Sub { kids, .. } => look(kids, name),
                _ => None,
            })
        }
        look(&self.entries, name)
    }
    /// Its lines in a picture of the window.
    pub fn portrait(&self, p: &Painter, c: &Palette) {
        p.fill(self.r, 13.0, c.sheet(rancor_core::color::rgb(0x35353a), Color::WHITE));
        p.stroke(self.r, 13.0, 1.0, c.line);
        for (e, r) in self.entries.iter().zip(&self.rows) {
            let (s, on) = match e {
                Entry::Do { label, ticked, .. } => (label.as_str(), *ticked),
                Entry::App { label, .. } | Entry::Sub { label, .. } => (label.as_str(), false),
                Entry::Head(t) => (t.as_str(), false),
                _ => ("", false),
            };
            p.text(s, rect(r.x + 26.0, r.y, r.w - 30.0, r.h), style(13.0, 400, c.text, Align::Left));
            if on {
                p.icon(g::CHECK, rect(r.x + 4.0, r.y, 18.0, r.h), 12.0, c.text);
            }
        }
    }
    /// Its lines, and those of the one that has opened from it. Answers which one the keyboard is at.
    pub fn read(&self, k: f32, to: &mut Vec<Group>) -> Option<(usize, usize)> {
        let mut now = self.at.map(|i| (to.len(), i));
        let things = self.entries.iter().zip(&self.rows).map(|(e, r)| {
            let (name, role) = match e {
                Entry::Do { label, keys, ticked, .. } => (if keys.is_empty() { label.clone() } else { format!("{label}, {keys}") }, if *ticked { Role::Radio(true) } else { Role::Button }),
                Entry::App { label, ticked, .. } => (label.clone(), if *ticked { Role::Radio(true) } else { Role::Button }),
                Entry::Sub { label, .. } => (label.clone(), Role::Button),
                Entry::Dot { color, on, .. } => (TAGS.iter().find(|t| rancor_core::color::rgb(t.1) == *color).map_or("", |t| tr(t.0)).into(), Role::Radio(*on)),
                Entry::Head(t) => (t.clone(), Role::Item(false)),
                Entry::Line => (String::new(), Role::Item(false)),
            };
            let mut t = Thing::new(r.scale(k), name, role);
            t.hidden = matches!(e, Entry::Line);
            t
        });
        to.push(Group { name: tr("Menu").into(), r: self.r.scale(k), things: things.collect(), ..Default::default() });
        if let Some((_, kid)) = &self.kid {
            now = kid.read(k, to).or(now);
        }
        now
    }
    fn can(&self, i: usize) -> bool {
        matches!(self.entries.get(i), Some(Entry::Do { .. } | Entry::Dot { .. } | Entry::Sub { .. } | Entry::App { on: true, .. }))
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(x, y)).filter(|i| self.can(*i))
    }
    /// Is this point in the menu, or in one that has opened from it?
    pub fn covers(&self, x: f32, y: f32) -> bool {
        self.r.contains(x, y) || self.kid.as_ref().is_some_and(|k| k.1.covers(x, y))
    }
    /// What a click there does.
    pub fn pick(&self, x: f32, y: f32) -> Option<A> {
        match &self.kid {
            Some((_, k)) if k.covers(x, y) => k.pick(x, y),
            _ => self.hit(x, y).and_then(|i| self.act(i)),
        }
    }
    fn point(&mut self, i: Option<usize>, k: f32) -> Result<()> {
        if self.at == i {
            return Ok(());
        }
        self.at = i;
        match i {
            // At once: a menu that lags behind the pointer feels heavy.
            Some(i) => {
                self.lead.hide(Duration::ZERO)?;
                self.lead.go(self.rows[i].scale(k), 7.0 * k, None, Duration::ZERO)
            }
            None => self.lead.hide(Duration::from_millis(80)),
        }
    }
    /// The pointer is there now, or nowhere.
    pub fn hover(&mut self, e: &Env, s: &Stage, to: Option<(f32, f32)>) -> Result<()> {
        let Some((x, y)) = to else {
            return match &mut self.kid {
                Some((_, k)) => k.hover(e, s, None),
                None => self.point(None, s.scale),
            };
        };
        let was = std::mem::replace(&mut self.last, (x, y));
        if let Some((of, k)) = &mut self.kid {
            let of = *of;
            if k.covers(x, y) {
                k.hover(e, s, to)?;
                return self.point(Some(of), s.scale);
            }
            k.hover(e, s, None)?;
            // On the way to it other entries are crossed, which are not meant.
            let on = (x - was.0) * if k.r.x > self.r.x { 1.0 } else { -1.0 };
            if on > 0.0 && on > (y - was.1).abs() * 0.4 && self.r.contains(x, y) {
                return Ok(());
            }
        }
        let i = self.hit(x, y);
        if i.is_none() && self.kid.is_some() {
            return Ok(());
        }
        self.point(i, s.scale)?;
        self.follow(e, s)
    }
    /// The menu of the entry that is pointed at opens, any other closes.
    fn follow(&mut self, e: &Env, s: &Stage) -> Result<()> {
        if self.kid.as_ref().map(|k| k.0) == self.at.filter(|i| matches!(self.entries[*i], Entry::Sub { .. })) {
            return Ok(());
        }
        self.shut_kid(e)?;
        let Some(i) = self.at else { return Ok(()) };
        let Entry::Sub { kids, .. } = &self.entries[i] else { return Ok(()) };
        let kids = if kids.is_empty() { vec![Entry::Head("…".into())] } else { kids.clone() };
        let row = self.rows[i];
        let m = Menu::beside(e, s, (self.r.right() - 3.0, row.y - PAD), false, Some(self.r.x + 3.0), kids)?;
        above(&self.glass.root, &m.glass.root)?;
        self.kid = Some((i, Box::new(m)));
        Ok(())
    }
    fn shut_kid(&mut self, e: &Env) -> Result<()> {
        if let Some((_, k)) = self.kid.take() {
            let _ = e;
            self.glass.root.Children()?.Remove(&k.glass.root)?;
        }
        Ok(())
    }
    /// What the first empty submenu was waiting for has come.
    pub fn fill(&mut self, e: &Env, s: &Stage, label: &str, with: Vec<Entry<A>>) -> Result<()> {
        let Some(i) = self.entries.iter().position(|x| matches!(x, Entry::Sub { label: l, .. } if l == label)) else { return Ok(()) };
        if let Entry::Sub { kids, .. } = &mut self.entries[i] {
            *kids = with;
        }
        if self.kid.as_ref().is_some_and(|k| k.0 == i) {
            self.shut_kid(e)?;
            self.follow(e, s)?;
        }
        Ok(())
    }
    pub fn leave(&self, time: Duration) -> Result<()> {
        if let Some((_, k)) = &self.kid {
            k.leave(time)?;
        }
        self.glass.pop_out(time)
    }
    fn step(&mut self, up: bool, k: f32) -> Result<()> {
        let n = self.entries.len();
        let from = self.at.unwrap_or(if up { 0 } else { n - 1 });
        let next = (1..=n).map(|d| if up { (from + n * 2 - d) % n } else { (from + d) % n }).find(|i| self.can(*i));
        self.point(next, k)
    }
    pub fn key(&mut self, e: &Env, s: &Stage, key: VIRTUAL_KEY) -> Result<Did<A>> {
        if let Some((_, k)) = self.kid.as_mut().filter(|k| k.1.at.is_some()) {
            if key == VK_LEFT && k.kid.as_ref().is_none_or(|k| k.1.at.is_none()) {
                k.shut_kid(e)?;
                k.point(None, s.scale)?;
                return Ok(Did::Nothing);
            }
            return k.key(e, s, key);
        }
        let deep = self.at.is_some_and(|i| matches!(self.entries[i], Entry::Sub { .. }));
        match key {
            VK_UP | VK_DOWN => {
                self.step(key == VK_UP, s.scale)?;
                self.follow(e, s)?;
            }
            VK_RIGHT | VK_RETURN | VK_SPACE if deep => {
                if let Some((_, k)) = &mut self.kid {
                    k.step(false, s.scale)?;
                    k.follow(e, s)?;
                }
            }
            VK_RETURN | VK_SPACE => {
                if let Some(a) = self.at.and_then(|i| self.act(i)) {
                    return Ok(Did::Act(a));
                }
            }
            VK_ESCAPE => return Ok(Did::Close),
            _ => {}
        }
        Ok(Did::Nothing)
    }
    fn act(&self, i: usize) -> Option<A> {
        match self.entries.get(i) {
            Some(Entry::Do { act, .. } | Entry::Dot { act, .. } | Entry::App { act, on: true, .. }) => Some(act.clone()),
            _ => None,
        }
    }
}

/// The text of a field with its selection. Answers where the caret is.
pub fn edit(p: &mut Painter, c: &Palette, t: &rancor_core::edit::TextBox, a: Rect, size: f32) -> Rect {
    let x = |at: usize| p.measure(&t.before(at), size, 400);
    let caret = x(t.caret);
    let (from, to) = t.selection();
    let shift = shift(p.shared(), t, a.w, size);
    let marked = (from != to).then(|| (x(from), x(to)));
    p.clip(a.inset(-1.0, 0.0));
    if let Some((l, r)) = marked {
        p.fill(rect(a.x + l - shift, a.cy() - size * 0.72, r - l, size * 1.44), 3.0, c.accent.alpha(0.38));
    }
    p.text(&t.shown(), rect(a.x - shift, a.y, a.w + shift + 2000.0, a.h), style(size, 400, c.text, Align::Left));
    p.unclip();
    rect(a.x + caret - shift, a.cy() - size * 0.7, 1.5, size * 1.4)
}
/// How far the text of a field is pushed to the left, so that the caret stays in sight.
pub fn shift(sh: &rancor_compose::painter::Shared, t: &rancor_core::edit::TextBox, w: f32, size: f32) -> f32 {
    (sh.measure(&t.before(t.caret), size, 400, None).0 - w + 4.0).max(0.0)
}
/// How far the lines of a field with several are apart, compared with the size of the letters.
pub const LEAD: f32 = 1.45;
/// The text of a field with several lines, laid out.
pub fn flow(sh: &rancor_compose::painter::Shared, t: &rancor_core::edit::TextBox, w: f32, size: f32) -> Option<rancor_compose::painter::Laid<'static>> {
    sh.page(&t.text, &sh.family(), size, size * LEAD, Some(w), Align::Left)
}
/// How far it is pushed up, so that the caret stays in sight.
pub fn lift(l: &rancor_compose::painter::Laid, t: &rancor_core::edit::TextBox, h: f32) -> f32 {
    (l.caret(t.caret).bottom() - h).max(0.0)
}
pub fn write(p: &mut Painter, c: &Palette, t: &rancor_core::edit::TextBox, a: Rect, size: f32, on: bool) {
    let Some(l) = flow(p.shared(), t, a.w, size) else { return };
    let up = if on { lift(&l, t, a.h) } else { 0.0 };
    p.clip(a.inset(-2.0, 0.0));
    let (from, to) = t.selection();
    if on && from != to {
        for m in l.marks(from, to) {
            p.fill(m.offset(a.x, a.y - up), 3.0, c.accent.alpha(0.38));
        }
    }
    p.laid(&l, a.x, a.y - up, c.text);
    p.unclip();
}
/// Which letter of a field is at a point of the window. `fresh`: it was not typed in until now, so it shows its beginning.
pub fn letter(sh: &rancor_compose::painter::Shared, t: &rancor_core::edit::TextBox, w: &super::sheet::Written, (x, y): (f32, f32), fresh: bool) -> usize {
    if w.lines {
        return flow(sh, t, w.at.w, w.size).map_or(0, |l| l.near(x - w.at.x, y - w.at.y + if fresh { 0.0 } else { lift(&l, t, w.at.h) }));
    }
    let shift = if fresh { 0.0 } else { shift(sh, t, w.at.w, w.size) };
    sh.char_at(&t.shown(), w.size, 400, x - w.at.x + shift)
}
/// What is different with several lines. True: it was one of these.
pub fn line_key(sh: &rancor_compose::painter::Shared, t: &mut rancor_core::edit::TextBox, k: VIRTUAL_KEY, w: &super::sheet::Written, win: isize) -> bool {
    use rancor_platform::clipboard::{read, Clip};
    /// Whoever pastes more has a file.
    const MOST: usize = 60_000;
    let (ctrl, more) = (crate::win::held(VK_CONTROL), crate::win::held(VK_SHIFT));
    match k {
        VK_RETURN if more => t.write("\n"),
        VK_V if ctrl => {
            let Some(Clip::Text(s)) = read(win) else { return false };
            let s: String = s.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).take(MOST.saturating_sub(t.text.len())).collect();
            t.write(&s);
        }
        VK_UP | VK_DOWN | VK_HOME | VK_END if !ctrl => {
            let Some(l) = flow(sh, t, w.at.w, w.size) else { return false };
            let c = l.caret(t.caret);
            let at = match k {
                VK_HOME => l.near(-10.0, c.cy()),
                VK_END => l.near(1e5, c.cy()),
                VK_UP if c.y < 1.0 => 0,
                VK_DOWN if c.bottom() > l.height() - 1.0 => t.len(),
                VK_UP => l.near(c.x, c.y - c.h / 2.0),
                _ => l.near(c.x, c.bottom() + c.h / 2.0),
            };
            t.place(at, more);
        }
        _ => return false,
    }
    true
}
/// Keys every field knows. `None`: not one of them.
pub fn edit_key(t: &mut rancor_core::edit::TextBox, k: u16, win: isize) -> Option<()> {
    use rancor_core::edit::Move;
    use rancor_platform::clipboard::{read, write, Clip};
    let (ctrl, shift) = (crate::win::held(VK_CONTROL), crate::win::held(VK_SHIFT));
    match VIRTUAL_KEY(k) {
        VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
        VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
        VK_HOME => t.go(Move::Start, shift),
        VK_END => t.go(Move::End, shift),
        VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
        VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
        VK_A if ctrl => t.select_all(),
        VK_C | VK_X if ctrl => {
            let s = t.selected();
            if !s.is_empty() {
                write(win, &Clip::Text(s));
                if k == VK_X.0 {
                    t.insert("");
                }
            }
        }
        VK_V if ctrl => {
            if let Some(Clip::Text(s)) = read(win) {
                t.insert(&s);
            }
        }
        _ => return None,
    }
    Some(())
}

/// Put a visual on top of the others.
pub fn above(root: &ContainerVisual, v: &impl Interface) -> Result<()> {
    root.Children()?.InsertAtTop(&v.cast::<Visual>()?)
}

/// How big something is; what is tiny counts as well.
pub fn size(n: u64) -> String {
    if n < 1000 {
        plural(n, "byte", "bytes", ["bajt", "bajty", "bajtów"])
    } else {
        crate::ui::bytes(n)
    }
}

//! The camera: pictures and films of whoever sits there. It is only on while its window can be seen.
use super::kit::{self, entry, tick, Entry};
use super::room::{tell, Body, Face};
use super::sheet::{Look, Sheet};
use super::win::Ev;
use super::{Env, Which, Wish};
use crate::ui::g;
use rancor_compose::glass::fade;
use rancor_compose::Painter;
use rancor_core::color::{rgb, Color};
use rancor_core::i18n::tr;
use rancor_core::listing::{Item, Kind, Step};
use rancor_core::{date, rect, store, Rect};
use rancor_platform::camera::{self, Lens, Why};
use rancor_platform::folder::{self, Known};
use rancor_platform::{play, util, wins};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Foundation::Size;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::UI::Composition::{CompositionStretch, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Film(bool),
    Shoot,
    Last,
    WaitMenu,
    Wait(u32),
    Mirror,
    More,
    Which(String),
    Lines,
    Show,
    Again,
    Allow,
}
use Act::*;
const BEAT: usize = 1;
const COUNT: usize = 2;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    film: bool,
    /// Seconds before a picture is taken.
    wait: u32,
    mirror: bool,
    lines: bool,
    camera: Option<String>,
}
impl Default for Kept {
    fn default() -> Self {
        Kept { film: false, wait: 0, mirror: true, lines: false, camera: None }
    }
}
struct Stage {
    black: SpriteVisual,
    live: SpriteVisual,
    white: SpriteVisual,
}
pub struct Camera {
    k: Kept,
    lens: Option<Lens>,
    /// It is being switched on. A lens that comes with another number is too late.
    opening: bool,
    turn: u64,
    why: Option<Why>,
    all: Vec<(String, String)>,
    /// What was taken, the newest first.
    taken: Vec<Item>,
    looked: usize,
    count: u32,
    /// Since when it films, and into which file.
    filming: Option<(Instant, String)>,
    busy: bool,
    stage: Option<Stage>,
}

fn dir() -> String {
    let d = match folder::known(Known::Pictures).filter(|_| std::env::var_os("RANCOR_TEST").is_none()) {
        Some(d) => format!("{d}\\Camera Roll"),
        None => util::data_dir().join("camera").to_string_lossy().replace('/', "\\"),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}
fn red() -> Color {
    rgb(0xff453a)
}
impl Camera {
    fn keep(&self) {
        let _ = store::save(&util::data_dir().join("camera.json"), &self.k);
    }
    fn look(&mut self) {
        let mut v: Vec<Item> = folder::list(&dir()).unwrap_or_default().into_iter().filter(|i| matches!(i.kind, Kind::Image | Kind::Video) && !i.hidden).collect();
        v.sort_by_key(|i| std::cmp::Reverse(i.modified));
        (self.taken, self.looked) = (v, 0);
    }
    fn on(&mut self, e: &Env, f: &mut Face<Act>) {
        self.off(f);
        (self.opening, self.why) = (true, None);
        let (link, h, turn) = (e.link.clone(), f.h(), self.turn);
        Lens::open(self.k.camera.clone(), !self.k.film, move |r| {
            tell::<Camera>(&link, h, move |b, e, f| {
                if b.turn != turn {
                    return;
                }
                b.opening = false;
                match r {
                    Ok(l) => {
                        b.lens = Some(l);
                        f.timer(BEAT, Some(500));
                        if b.wear(e).is_err() {
                            b.why = Some(Why::None);
                        }
                    }
                    Err(w) => b.why = Some(w),
                }
                f.fresh = true;
            });
        });
    }
    /// Show what the lens sees.
    fn wear(&self, e: &Env) -> Result<()> {
        let c = &e.gfx.compositor;
        if let (Some(l), Some(s)) = (&self.lens, &self.stage) {
            let b = c.CreateSurfaceBrushWithSurface(&l.player.GetSurface(c)?.CompositionSurface()?)?;
            b.SetStretch(CompositionStretch::UniformToFill)?;
            s.live.SetBrush(&b)?;
        }
        Ok(())
    }
    fn off(&mut self, f: &mut Face<Act>) {
        self.turn += 1;
        (self.lens, self.opening, self.count) = (None, false, 0);
        if let Some(s) = &self.stage {
            let _ = s.live.SetBrush(None);
        }
        f.timer(BEAT, None);
        f.timer(COUNT, None);
        f.fresh = true;
    }
    /// The live picture, as large as it can be between the bars.
    fn place(&self, f: &Face<Act>) -> Rect {
        let a = if f.full() { rect(0.0, 0.0, f.s.w, f.s.hgt) } else { f.room() };
        let (w, h) = self.lens.as_ref().map_or((16.0, 9.0), |l| l.size);
        let k = (a.w / w.max(1.0)).min(a.h / h.max(1.0));
        a.center(w * k, h * k)
    }
    fn shoot(&mut self, e: &Env, f: &mut Face<Act>) {
        let Some(l) = self.lens.as_ref().filter(|_| !self.busy) else { return };
        let (link, h) = (e.link.clone(), f.h());
        let stamp = date::stamp(util::local_now());
        self.busy = true;
        if !self.k.film {
            if let Some(s) = &self.stage {
                let _ = fade(&s.white, Some(0.85), 0.0, Duration::from_millis(420), Duration::ZERO);
            }
            let path = format!("{}\\{} {stamp}.jpg", dir(), tr("Photo"));
            return l.photo(&path, move |p| {
                tell::<Camera>(&link, h, move |b, _, f| {
                    b.busy = false;
                    if p.is_none() {
                        f.say(tr("That did not work"));
                    }
                    b.look();
                    f.fresh = true;
                })
            });
        }
        if self.filming.take().is_some() {
            f.fresh = true;
            return l.cut(move |ok| {
                tell::<Camera>(&link, h, move |b, _, f| {
                    b.busy = false;
                    play::awake(false);
                    if !ok {
                        f.say(tr("That did not work"));
                    }
                    b.look();
                    f.fresh = true;
                })
            });
        }
        let path = format!("{}\\{} {stamp}.mp4", dir(), tr("Film"));
        l.film(&path.clone(), move |ok| {
            tell::<Camera>(&link, h, move |b, _, f| {
                b.busy = false;
                if ok {
                    play::awake(true);
                    b.filming = Some((Instant::now(), path));
                } else {
                    let _ = std::fs::remove_file(path);
                    f.say(tr("That did not work"));
                }
                f.fresh = true;
            })
        });
    }
}
impl Body for Camera {
    type Act = Act;
    const WHICH: Which = Which::Camera;
    const SIZE: (f32, f32) = (960.0, 688.0);
    const LEAST: (f32, f32) = (560.0, 440.0);
    const HAS_SIDE: bool = false;
    const BARE: bool = true;
    fn new(e: &mut Env, f: &mut Face<Act>, what: &str) -> Result<Self> {
        f.night = true;
        let mut me = Camera {
            k: store::load(&util::data_dir().join("camera.json")),
            lens: None,
            opening: false,
            turn: 0,
            why: None,
            all: vec![],
            taken: vec![],
            looked: 0,
            count: 0,
            filming: None,
            busy: false,
            stage: None,
        };
        me.look();
        me.open(e, f, what);
        if !me.opening {
            me.on(e, f);
        }
        let (link, h) = (e.link.clone(), f.h());
        util::thread("cameras", move || {
            let v = camera::all();
            tell::<Camera>(&link, h, move |b, _, _| b.all = v);
        });
        Ok(me)
    }
    fn open(&mut self, e: &mut Env, f: &mut Face<Act>, what: &str) {
        if let Some(film) = [("photo", false), ("film", true)].iter().find(|x| x.0 == what).map(|x| x.1) {
            let _ = self.act(e, f, Film(film));
        }
    }
    fn title(&self) -> String {
        String::new()
    }
    fn bar(&self, _: &Env, t: &mut Sheet<Act>) {
        t.tools(t.area.right() - 4.0, 28.0, vec![(g::MORE, tr("More"), true, false, More)]);
    }
    fn page(&self, _: &Env, t: &mut Sheet<Act>) {
        let a = t.area;
        if let Some(w) = &self.why {
            let (title, sub) = match w {
                Why::Denied => (tr("Windows does not let us use the camera"), tr("Allow it for desktop apps in the settings of Windows, then try again.")),
                Why::Busy => (tr("The camera is busy"), tr("Another program uses it. Close that one, then try again.")),
                Why::None => (tr("There is no camera"), tr("Plug one in, then try again.")),
            };
            t.icon(g::CAMERA, rect(a.x, a.cy() - 110.0, a.w, 50.0), 40.0, Color::WHITE.alpha(0.5));
            t.center(title, rect(a.x, a.cy() - 46.0, a.w, 28.0), 19.0, 650, Color::WHITE);
            t.center(sub, rect(a.x + 20.0, a.cy() - 16.0, a.w - 40.0, 22.0), 13.5, 400, Color::WHITE.alpha(0.65));
            let (x, y) = (a.cx(), a.cy() + 26.0);
            if *w == Why::Denied {
                t.button(rect(x - 178.0, y, 172.0, 34.0), None, tr("Open the settings"), Look::Strong, Allow);
                t.button(rect(x + 6.0, y, 172.0, 34.0), None, tr("Try again"), Look::Plain, Again);
            } else {
                t.button(rect(x - 86.0, y, 172.0, 34.0), None, tr("Try again"), Look::Strong, Again);
            }
            return;
        }
        let (w, h) = self.lens.as_ref().map_or((16.0, 9.0), |l| l.size);
        let k = (a.w / w).min(a.h / h);
        let r = a.center(w * k, h * k);
        if self.lens.is_none() {
            return t.center(tr("One moment…"), rect(r.x, r.cy() - 12.0, r.w, 24.0), 14.0, 500, Color::WHITE.alpha(0.6));
        }
        if self.k.lines {
            t.draw(r, move |p| {
                for i in 1..3 {
                    let i = i as f32 / 3.0;
                    p.fill(rect(r.x + r.w * i, r.y, 1.0, r.h), 0.0, Color::WHITE.alpha(0.4));
                    p.fill(rect(r.x, r.y + r.h * i, r.w, 1.0), 0.0, Color::WHITE.alpha(0.4));
                }
            });
        }
        if self.count > 0 {
            let b = r.center(150.0, 150.0);
            t.fill(b, 75.0, Color::BLACK.alpha(0.42));
            t.center(&self.count.to_string(), rect(b.x, b.cy() - 52.0, b.w, 104.0), 84.0, 500, Color::WHITE);
        }
        if let Some((since, _)) = &self.filming {
            let s = date::countdown(since.elapsed().as_secs() as i64);
            let w = t.wide(&s, 13.5, 600) + 42.0;
            let b = rect(r.cx() - w / 2.0, r.y + 14.0, w, 28.0);
            t.fill(b, 14.0, Color::BLACK.alpha(0.55));
            t.fill(rect(b.x + 12.0, b.cy() - 4.5, 9.0, 9.0), 4.5, red());
            t.text(&s, rect(b.x + 28.0, b.y, b.w, b.h), 13.5, 600, Color::WHITE);
        } else if self.k.film && self.lens.as_ref().is_some_and(|l| !l.hears) {
            let s = tr("Films have no sound: there is no microphone, or it is not allowed.");
            let w = (t.wide(s, 12.5, 500) + 32.0).min(r.w - 20.0);
            let b = rect(r.cx() - w / 2.0, r.y + 14.0, w, 28.0);
            t.fill(b, 14.0, Color::BLACK.alpha(0.55));
            t.center(s, b.inset(12.0, 0.0), 12.5, 500, Color::WHITE);
        }
    }
    fn foot(&self, _: &Env, _: f32) -> f32 {
        96.0
    }
    fn in_foot(&self, _: &Env, t: &mut Sheet<Act>) {
        let (a, c) = (t.area, t.c);
        let (m, y) = (a.cx(), a.cy());
        let on = self.filming.is_some();
        let b = rect(m - 31.0, y - 31.0, 62.0, 62.0);
        let film = self.k.film;
        let ready = self.lens.is_some();
        t.draw(b, move |p| {
            let k = if ready { 1.0 } else { 0.35 };
            p.stroke(b.inset(1.75, 1.75), 29.25, 3.5, Color::WHITE.alpha(0.92 * k));
            if on {
                p.fill(b.center(25.0, 25.0), 6.0, red());
            } else {
                p.fill(b.inset(7.0, 7.0), 24.0, if film { red().alpha(k) } else { Color::WHITE.alpha(k) });
            }
        });
        if ready {
            t.place(
                b,
                if on {
                    tr("Stop")
                } else if self.count > 0 {
                    tr("Cancel")
                } else if film {
                    tr("Start the film")
                } else {
                    tr("Take the picture")
                },
                31.0,
                Shoot,
            );
        }
        if on {
            return;
        }
        let mut x = a.x + 20.0;
        if let Some(i) = self.taken.first() {
            let r = rect(x, y - 26.0, 52.0, 52.0);
            t.file(i, r, 11.0, 160, true);
            t.place(r, tr("The last one"), 11.0, Last);
            x = r.right() + 16.0;
        }
        let w = (m - 50.0 - x).min(170.0);
        t.choice(rect(x, y - 16.0, w, 32.0), vec![(tr("Photo").into(), !film, Film(false)), (tr("Film").into(), film, Film(true))]);
        let mut x = a.right() - 20.0;
        for (glyph, name, lit, act) in [('\u{E7A7}', tr("As in a mirror"), self.k.mirror, Mirror), (g::TIMER, tr("Wait before the picture"), self.k.wait > 0, WaitMenu)] {
            let more = if act == WaitMenu && self.k.wait > 0 { format!("{} s", self.k.wait) } else { String::new() };
            let w = 40.0 + if more.is_empty() { 0.0 } else { t.wide(&more, 13.0, 600) + 6.0 };
            let r = rect(x - w, y - 18.0, w, 36.0);
            if lit {
                t.fill(r, 18.0, c.well);
            }
            if act == Mirror {
                // Two halves that look at each other.
                let k = if lit { c.text } else { c.dim };
                let q = rect(r.x, r.y, 40.0, 36.0);
                t.draw(q, move |p| {
                    p.fill(rect(q.cx() - 0.75, q.cy() - 9.0, 1.5, 18.0), 0.75, k);
                    for s in [-1.0f32, 1.0] {
                        let v = [(q.cx() + s * 3.5, q.cy() - 6.5), (q.cx() + s * 3.5, q.cy() + 6.5), (q.cx() + s * 11.0, q.cy() + 6.5)];
                        for i in 0..3 {
                            p.line(v[i], v[(i + 1) % 3], 1.4, k);
                        }
                    }
                });
            } else {
                t.icon(glyph, rect(r.x, r.y, 40.0, 36.0), 18.0, if lit { c.text } else { c.dim });
                t.text(&more, rect(r.x + 36.0, r.y, w - 36.0, 36.0), 13.0, 600, c.text);
            }
            t.place(r, name, 18.0, act);
            x = r.x - 8.0;
        }
    }
    fn act(&mut self, e: &mut Env, f: &mut Face<Act>, a: Act) -> Result<()> {
        f.fresh = true;
        match a {
            Film(film) => {
                if self.k.film != film && self.filming.is_none() && !self.busy {
                    self.k.film = film;
                    self.keep();
                    self.on(e, f);
                }
            }
            Shoot if self.count > 0 => {
                self.count = 0;
                f.timer(COUNT, None);
            }
            Shoot if self.k.wait > 0 && self.filming.is_none() => {
                self.count = self.k.wait;
                f.timer(COUNT, Some(1000));
            }
            Shoot => self.shoot(e, f),
            Last => {
                self.looked = 0;
                e.wishes.extend(self.taken.first().map(|i| Wish::Look(f.h(), i.clone())));
            }
            WaitMenu => {
                let v = [(0, tr("At once")), (3, tr("After 3 seconds")), (10, tr("After 10 seconds"))].map(|(n, s)| tick(self.k.wait == n, s, Wait(n))).into();
                f.pop_under(e, &WaitMenu, v)?;
            }
            Wait(n) => {
                self.k.wait = n;
                self.keep();
            }
            Mirror => {
                self.k.mirror = !self.k.mirror;
                self.keep();
            }
            More => {
                let v = self.menu();
                f.pop_under(e, &More, v)?;
            }
            Act::Which(id) => {
                if self.filming.is_none() && !self.busy {
                    self.k.camera = Some(id);
                    self.keep();
                    self.on(e, f);
                }
            }
            Lines => {
                self.k.lines = !self.k.lines;
                self.keep();
            }
            Show => e.wishes.push(Wish::Window(self.taken.first().map_or_else(dir, |i| i.path.clone()))),
            Again => self.on(e, f),
            Allow => _ = util::open("ms-settings:privacy-webcam"),
        }
        Ok(())
    }
    fn context(&mut self, _: &mut Env, _: &mut Face<Act>, _: Option<Act>) -> Vec<Entry<Act>> {
        self.menu()
    }
    fn step(&mut self, _: &mut Face<Act>, s: Step) -> Option<Item> {
        self.looked = match s {
            Step::Right | Step::Down => (self.looked + 1).min(self.taken.len().saturating_sub(1)),
            _ => self.looked.saturating_sub(1),
        };
        self.taken.get(self.looked).cloned()
    }
    fn event(&mut self, e: &mut Env, f: &mut Face<Act>, ev: &Ev) -> Result<bool> {
        if matches!(ev, Ev::Active(true)) {
            self.look();
            f.fresh = true;
            // It was put away, or somebody else had it.
            if self.lens.is_none() && !self.opening && !matches!(self.why, Some(Why::None)) {
                self.on(e, f);
            }
        }
        Ok(false)
    }
    fn key(&mut self, e: &mut Env, f: &mut Face<Act>, k: VIRTUAL_KEY, _: bool, _: bool) -> Result<bool> {
        if f.busy() {
            return Ok(false);
        }
        match k {
            VK_SPACE | VK_RETURN if self.lens.is_some() => self.act(e, f, Shoot)?,
            VK_ESCAPE if self.count > 0 => self.act(e, f, Shoot)?,
            VK_F11 => f.fill(!f.full()),
            VK_ESCAPE if f.full() => f.fill(false),
            VK_M => self.act(e, f, Mirror)?,
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn tick(&mut self, e: &mut Env, f: &mut Face<Act>, id: usize) -> Result<()> {
        if id == COUNT {
            self.count = self.count.saturating_sub(1);
            f.fresh = true;
            if self.count == 0 {
                f.timer(COUNT, None);
                self.shoot(e, f);
            }
        } else if self.filming.is_some() {
            f.fresh = true;
        } else if wins::small(f.h()) {
            // Nobody sees it, so its light goes out.
            self.off(f);
        }
        Ok(())
    }
    fn dress(&mut self, e: &Env, f: &mut Face<Act>) -> Result<()> {
        let c = &e.gfx.compositor;
        let (black, live, white) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        black.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
        white.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 255, G: 255, B: 255 })?)?;
        white.SetOpacity(0.0)?;
        kit::above(&f.under, &black)?;
        kit::above(&f.under, &live)?;
        kit::above(&f.under, &white)?;
        self.stage = Some(Stage { black, live, white });
        self.wear(e)
    }
    fn paint(&mut self, _: &mut Env, f: &mut Face<Act>) -> Result<()> {
        let r = self.place(f);
        let Some(s) = &self.stage else { return Ok(()) };
        let k = f.s.scale;
        s.black.SetSize(Vector2 { X: (f.s.w * k).round(), Y: (f.s.hgt * k).round() })?;
        let (w, h) = ((r.w * k).round(), (r.h * k).round());
        for v in [&s.live, &s.white] {
            v.SetOffset(Vector3 { X: (r.x * k).round(), Y: (r.y * k).round(), Z: 0.0 })?;
        }
        s.live.SetCenterPoint(Vector3 { X: w / 2.0, Y: 0.0, Z: 0.0 })?;
        s.live.SetScale(Vector3 { X: if self.k.mirror { -1.0 } else { 1.0 }, Y: 1.0, Z: 1.0 })?;
        if s.live.Size()? != (Vector2 { X: w, Y: h }) || self.lens.is_some() {
            s.live.SetSize(Vector2 { X: w, Y: h })?;
            s.white.SetSize(Vector2 { X: w, Y: h })?;
            if let Some(l) = &self.lens {
                l.player.SetSurfaceSize(Size { Width: w, Height: h })?;
            }
        }
        Ok(())
    }
    fn portrait(&mut self, _: &Env, f: &Face<Act>, p: &mut Painter) {
        p.fill(rect(0.0, 0.0, f.s.w, f.s.hgt), 0.0, Color::BLACK);
        if self.lens.is_some() {
            p.fill_gradient(self.place(f), 0.0, &[(0.0, rgb(0x31465e)), (1.0, rgb(0x8a5a44))], false);
        }
    }
    fn shut(&mut self, _: &mut Env, f: &mut Face<Act>) -> bool {
        if self.filming.is_some() || self.busy {
            f.say(tr("Stop the recording first"));
            return false;
        }
        self.off(f);
        true
    }
}
impl Camera {
    fn menu(&self) -> Vec<Entry<Act>> {
        let mut v = vec![];
        if self.all.len() > 1 && self.filming.is_none() {
            let now = self.k.camera.clone().unwrap_or_else(|| self.all[0].0.clone());
            v.extend(self.all.iter().map(|(id, name)| tick(now == *id, name, Act::Which(id.clone()))));
            v.push(Entry::Line);
        }
        v.push(tick(self.k.mirror, tr("As in a mirror"), Mirror));
        v.push(tick(self.k.lines, tr("Lines for a good picture"), Lines));
        v.push(Entry::Line);
        v.push(entry(g::FOLDER, tr("Show in Files"), "", Show));
        v
    }
}

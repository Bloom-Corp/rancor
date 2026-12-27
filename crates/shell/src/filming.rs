//! What is beside the film while it is made: the keys that are pressed, and the camera in a corner. Both are windows on the
//! screen, so they are in the film without anything having to be put into it afterwards. And the last half minute of a
//! game, which is kept in memory while a profile asks for it.
use crate::app::{App, Tick};
use crate::files::kit::style;
use crate::jobs::Msg;
use crate::win::{self, Button, Ev};
use rancor_compose::{Actor, Align, Layer, Stage};
use rancor_core::color::{rgb, Color};
use rancor_core::film::{caps, dock, KEPT};
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use rancor_platform::film::{Kept, Of, Replay};
use rancor_platform::{self as os, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows::core::{Interface, Result};
use windows::Foundation::Size;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionStretch, ContainerVisual};
use windows_numerics::{Vector2, Vector3};

const CAP: f32 = 46.0;
const GAP: f32 = 7.0;
const FACE: f32 = 176.0;
const RIM: f32 = 3.0;
const SHADE: f32 = 14.0;

struct Keys {
    win: isize,
    stage: Stage,
    pic: Actor,
    caps: Vec<String>,
    times: u32,
    since: Instant,
}
struct Face {
    win: isize,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    _back: Layer,
    camera: Option<os::camera::Camera>,
    at: (i32, i32),
    side: i32,
    /// Where in it the pointer holds it.
    hold: Option<(i32, i32)>,
}
pub struct Beside {
    /// What is filmed, on the desktop.
    area: Rect,
    scale: f32,
    keys: Option<Keys>,
    face: Option<Face>,
}
impl Drop for Beside {
    fn drop(&mut self) {
        keys::SHOWN.store(false, Relaxed);
        for w in self.keys.iter().map(|k| k.win).chain(self.face.iter().map(|f| f.win)) {
            win::visible(w, false);
        }
        let all = (self.keys.take().map(|k| k.win), self.face.take().map(|f| f.win));
        all.0.into_iter().chain(all.1).for_each(win::destroy);
    }
}

impl Face {
    fn new(a: &App, area: Rect, k: f32) -> Result<Face> {
        let side = ((FACE + 2.0 * SHADE) * k).ceil();
        let (x, y) = dock(area, side, 14.0 * k);
        let win = win::board(x as i32, y as i32, side as i32, side as i32)?;
        let made = (|| {
            let c = &a.gfx.compositor;
            let _target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(util::hwnd(win), true)? };
            let root = c.CreateContainerVisual()?;
            _target.SetRoot(&root)?;
            root.SetSize(Vector2 { X: side, Y: side })?;
            let back = a.gfx.layer()?;
            let all = FACE + 2.0 * SHADE;
            back.paint(all, all, k, |p| {
                let m = all / 2.0;
                for i in 0..14 {
                    p.circle(m, m + 3.0, FACE / 2.0 + 13.0 - i as f32, Color::BLACK.alpha(0.022));
                }
                p.circle(m, m, FACE / 2.0, Color::WHITE);
                p.circle(m, m, FACE / 2.0 - RIM, rgb(0x1c1c1f));
                p.icon(crate::ui::g::CAMERA, rect(m - 20.0, m - 20.0, 40.0, 40.0), 26.0, Color::WHITE.alpha(0.4));
            })?;
            root.Children()?.InsertAtTop(&back.visual)?;
            Ok(Face { win, root, _target, _back: back, camera: None, at: (x as i32, y as i32), side: side as i32, hold: None })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn see(&mut self, a: &App, cam: os::camera::Camera, k: f32) -> Result<()> {
        let c = &a.gfx.compositor;
        let d = (FACE - 2.0 * RIM) * k;
        cam.player.SetSurfaceSize(Size { Width: d * 16.0 / 9.0, Height: d })?;
        let b = c.CreateSurfaceBrushWithSurface(&cam.player.GetSurface(c)?.CompositionSurface()?)?;
        b.SetStretch(CompositionStretch::UniformToFill)?;
        let v = c.CreateSpriteVisual()?;
        v.SetBrush(&b)?;
        v.SetSize(Vector2 { X: d, Y: d })?;
        let off = (SHADE + RIM) * k;
        v.SetOffset(Vector3 { X: off, Y: off, Z: 0.0 })?;
        let round = c.CreateRoundedRectangleGeometry()?;
        round.SetSize(Vector2 { X: d, Y: d })?;
        round.SetCornerRadius(Vector2 { X: d / 2.0, Y: d / 2.0 })?;
        v.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
        // Left is left, as in a mirror.
        v.SetCenterPoint(Vector3 { X: d / 2.0, Y: 0.0, Z: 0.0 })?;
        v.SetScale(Vector3 { X: -1.0, Y: 1.0, Z: 1.0 })?;
        self.root.Children()?.InsertAtTop(&v)?;
        self.camera = Some(cam);
        Ok(())
    }
}

impl Keys {
    fn new(a: &App, area: Rect, k: f32) -> Result<Keys> {
        let h = ((CAP + 40.0) * k).ceil();
        let win = win::pane(area.x as i32, (area.bottom() - h).max(area.y) as i32, area.w as i32, h as i32)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let pic = stage.actor((8.0, 8.0))?;
            Ok(Keys { win, stage, pic, caps: vec![], times: 0, since: Instant::now() })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn show(&mut self, a: &App, caps: Vec<String>, wide: f32, k: f32) -> Result<()> {
        let now = Instant::now();
        let again = caps == self.caps && now - self.since < std::time::Duration::from_millis(1800);
        self.times = if again { self.times + 1 } else { 1 };
        (self.caps, self.since) = (caps, now);
        let letter = |t: &str| a.gfx.shared.measure(t, 17.0, 600, None).0.ceil();
        let wides: Vec<f32> = self.caps.iter().map(|t| (letter(t) + 26.0).max(CAP)).collect();
        let more = if self.times > 1 { format!("×{}", self.times) } else { String::new() };
        let tail = if more.is_empty() { 0.0 } else { letter(&more) + 26.0 };
        let all = wides.iter().sum::<f32>() + GAP * (wides.len() - 1) as f32 + tail + 12.0;
        let names = &self.caps;
        let seen = self.pic.seen();
        self.stage.paint(&mut self.pic, (all, CAP + 14.0), k, |p| {
            let mut x = 6.0;
            let cap = |r: Rect, t: &str, main: bool| {
                for i in 0..5 {
                    p.fill(r.inset(-(i as f32), -(i as f32)).offset(0.0, 2.0), 11.0 + i as f32, Color::BLACK.alpha(0.05));
                }
                let (top, low) = if main { (rgb(0xffffff), rgb(0xe9e9ee)) } else { (rgb(0x3a3a40), rgb(0x26262b)) };
                p.fill(r, 11.0, low);
                p.fill(rect(r.x, r.y, r.w, r.h - 3.0), 11.0, top);
                p.text(t, rect(r.x, r.y, r.w, r.h - 3.0), style(17.0, 600, if main { rgb(0x1c1c1f) } else { Color::WHITE }, Align::Center));
            };
            for (i, (t, w)) in names.iter().zip(&wides).enumerate() {
                cap(rect(x, 5.0, *w, CAP), t, i + 1 == names.len());
                x += w + GAP;
            }
            if !more.is_empty() {
                let r = rect(x, 5.0 + (CAP - 30.0) / 2.0, tail - 6.0, 30.0);
                p.fill(r, 15.0, rgb(0x26262b).alpha(0.9));
                p.text(&more, r, style(15.0, 600, Color::WHITE, Align::Center));
            }
        })?;
        let (w, h) = ((all * k).ceil(), ((CAP + 14.0) * k).ceil());
        let to = rect(((wide - w) / 2.0).round(), 0.0, w, h);
        if !seen {
            self.pic.go(now, to.offset(0.0, 10.0 * k), None)?;
        }
        self.pic.go(now, to, if seen { None } else { a.motion.follow() })?;
        self.pic.fade(now, 1.0, if seen { None } else { a.motion.follow() })?;
        self.stage.commit();
        Ok(())
    }
    fn fade(&mut self, a: &App) {
        let _ = self.pic.fade(Instant::now(), 0.0, a.motion.follow());
        self.stage.commit();
    }
}

impl App {
    /// A film begins: what the user wants to have in it comes out.
    pub fn begin_beside(&mut self, of: Of) {
        let g = &self.st.cfg.general;
        let (letters, face) = (g.film_keys, g.film_face);
        if !letters && !face {
            return;
        }
        let area = match of {
            Of::Screen(id, r) => self.screens.iter().find(|s| s.m.id == id).map(|s| (r.offset(s.m.x as f32, s.m.y as f32), s.scale)),
            Of::Window(h) => wins::seen(h).map(|r| (r, 1.0)),
        };
        let Some((area, scale)) = area else { return };
        let mut b = Beside { area, scale, keys: None, face: None };
        if letters {
            b.keys = Keys::new(self, area, scale).ok();
            if let Some(k) = &b.keys {
                win::visible(k.win, true);
                win::raise(k.win);
                keys::SHOWN.store(true, Relaxed);
            }
        }
        if face {
            b.face = Face::new(self, area, scale).ok();
            if let Some(f) = &b.face {
                win::visible(f.win, true);
                win::raise(f.win);
                let link = self.link.clone();
                os::camera::Camera::open(move |c| link.send(Msg::Face(c)));
            }
        }
        self.beside = Some(b);
    }
    /// The camera is on, or there is none.
    pub fn face_seen(&mut self, c: std::result::Result<os::camera::Camera, os::camera::Why>) {
        let Some(mut b) = self.beside.take() else { return };
        match (c, &mut b.face) {
            (Ok(c), Some(f)) => {
                if let Err(e) = f.see(self, c, b.scale) {
                    eprintln!("{e}");
                }
            }
            (Err(why), Some(_)) => {
                let f = b.face.take();
                if let Some(w) = f.map(|f| f.win) {
                    win::destroy(w);
                }
                let sub = if why == os::camera::Why::Denied { tr("Windows does not let apps use the camera") } else { "" };
                self.say(tr("There is no camera"), sub);
            }
            _ => {}
        }
        self.beside = Some(b);
    }
    /// A key went down while a film is made that is to show them.
    pub fn key_shown(&mut self, vk: u16, with: u8) {
        let Some(mut b) = self.beside.take() else { return };
        if let (Some(k), Some(v)) = (&mut b.keys, caps(vk, with, keys::face(vk))) {
            let v = v.into_iter().map(|t| if t == "Space" { tr("Space").to_string() } else { t }).collect();
            let _ = k.show(self, v, b.area.w, b.scale);
            self.later(Tick::Caps, 1500);
        }
        self.beside = Some(b);
    }
    pub fn caps_gone(&mut self) {
        let Some(mut b) = self.beside.take() else { return };
        if let Some(k) = &mut b.keys {
            k.fade(self);
        }
        self.beside = Some(b);
    }
    /// The camera can be moved to where it is not in the way.
    pub fn beside_event(&mut self, e: &Ev) -> bool {
        let Some(f) = self.beside.as_mut().and_then(|b| b.face.as_mut()) else { return false };
        match *e {
            Ev::Press(h, Button::Left, x, y) if h == f.win => {
                win::capture(Some(h));
                f.hold = Some((x, y));
            }
            Ev::Move(h, x, y) if h == f.win => {
                if let Some((a, b)) = f.hold {
                    f.at = (f.at.0 + x - a, f.at.1 + y - b);
                    win::carry(h, f.at.0, f.at.1);
                }
            }
            Ev::Release(h, Button::Left, ..) if h == f.win => {
                win::capture(None);
                f.hold = None;
                // Never out of the picture.
                if let Some(b) = &mut self.beside {
                    if let Some(f) = &mut b.face {
                        let (x, y) = (f.at.0 as f32, f.at.1 as f32);
                        let s = f.side as f32;
                        let to = (x.clamp(b.area.x, (b.area.right() - s).max(b.area.x)), y.clamp(b.area.y, (b.area.bottom() - s).max(b.area.y)));
                        f.at = (to.0 as i32, to.1 as i32);
                        win::carry(f.win, f.at.0, f.at.1);
                    }
                }
            }
            Ev::Press(h, ..) | Ev::Release(h, ..) | Ev::Leave(h) | Ev::Wheel(h, ..) => return h == f.win,
            _ => return false,
        }
        true
    }

    // The last half minute.

    /// Is it wanted now? Only a profile can ask for it.
    fn keeps(&self) -> bool {
        let p = self.st.profile.as_ref().and_then(|p| self.st.cfg.profiles.named(&p.1));
        !self.run.hands_off && p.is_some_and(|p| p.replay) && os::film::can()
    }
    pub fn look_at_replay(&mut self) {
        let on = self.keeps();
        if !on {
            if self.replay.take().is_some() {
                self.st.replay = false;
                self.dirty |= crate::views::topic::VIEW;
            }
            return;
        }
        let here = util::monitor_of(wins::foreground());
        let here = if self.screens.iter().any(|s| s.m.id == here) { here } else { self.screens.first().map_or(0, |s| s.m.id) };
        if here == 0 || self.replay.as_ref().is_some_and(|r| r.1 == here || !self.game) {
            return;
        }
        // Another screen has the game now.
        self.replay_turn += 1;
        let (link, turn) = (self.link.clone(), self.replay_turn);
        let r = Replay::new(here, self.st.cfg.general.film_sound, move |k| link.send(Msg::Kept(turn, k)));
        self.replay = Some((r, here));
        self.st.replay = true;
        self.dirty |= crate::views::topic::VIEW;
    }
    /// Write down what has just been seen.
    pub fn save_replay(&mut self) {
        let Some(path) = self.film_place(tr("Replay")) else { return };
        match &mut self.replay {
            Some((r, _)) => {
                if !r.save(&path) {
                    self.say(tr("That did not work"), "");
                }
            }
            None => self.say(tr("Nothing was kept"), tr("A profile can keep the last 30 seconds. See Settings, Profiles")),
        }
    }
    pub fn kept(&mut self, turn: u32, k: Kept) {
        match k {
            Kept::Saved(p) => {
                crate::uia::announce(self, tr("Recording saved"));
                self.flash(crate::state::Flash::Filmed(p), 7000);
            }
            Kept::Failed(e) => self.say(tr("The recording did not work"), &e),
            // The screen went off, or another one took over.
            Kept::Over if turn == self.replay_turn && self.replay.take().is_some() => {
                self.st.replay = false;
                self.later(Tick::Replay, 5000);
            }
            Kept::Over => {}
        }
    }
}
/// How long it is, for the interface.
pub fn kept_name() -> String {
    tr("The last {} seconds").replace("{}", &KEPT.to_string())
}

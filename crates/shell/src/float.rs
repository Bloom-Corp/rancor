//! A window as a small live picture in a corner, above everything else, while the work goes on in another one.
use crate::app::App;
use crate::files::kit::style;
use crate::ui::g;
use crate::win::{self, Button, Ev};
use rancor_compose::{Actor, Align, Stage};
use rancor_core::color::Color;
use rancor_core::float::{corner, home, size, WIDE};
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use rancor_platform::{arrange, wins};
use std::time::{Duration, Instant};
use windows::core::Result;

const GAP: f32 = 14.0;
const ROUND: f32 = 12.0;
/// The two buttons on it.
const BUTTON: f32 = 28.0;

pub struct Float {
    /// The window it shows, and how large that is.
    pub source: isize,
    shape: (f32, f32),
    show: isize,
    input: isize,
    stage: Stage,
    pic: Actor,
    face: Actor,
    scale: f32,
    /// Where it may be, in pixels of its screen.
    area: Rect,
    at: Rect,
    corner: u8,
    wide: f32,
    /// Not to be seen while its window is in front.
    away: bool,
    over: bool,
    lit: Option<Hit>,
    grab: Option<Grab>,
    clicked: Option<Instant>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Shut,
    Back,
}
struct Grab {
    /// The pointer on it, and where it was at the start.
    hold: (f32, f32),
    from: (f32, f32),
    moved: bool,
    on: Option<Hit>,
    /// Where it was lately, to tell how fast it is.
    trail: Vec<(Instant, f32, f32)>,
}

impl Float {
    fn new(a: &App, source: isize) -> Result<Float> {
        let from = wins::seen(source).ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let m = rancor_platform::util::monitor_at(from.cx() as i32, from.cy() as i32);
        let s = a.screens.iter().find(|s| s.m.id == m).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let area = arrange::free(m.id).map_or(rect(0.0, 0.0, m.w as f32, m.h as f32), |r| r.offset(-m.x as f32, -m.y as f32));
        let (show, input) = win::pair(m.x, m.y, m.w, m.h, true)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, show)?;
            let mut pic = stage.actor((from.w, from.h))?;
            let shape = stage.picture(&mut pic, source, (0.0, 0.0), 1.0)?;
            pic.resize(shape, 0.0)?;
            stage.shade(&pic, 34.0 * k * shape.0 / (320.0 * k), 0.5)?;
            let face = stage.actor((8.0, 8.0))?;
            let t = &a.st.cfg.tiles;
            // It comes out of its window.
            pic.go(Instant::now(), from.offset(-m.x as f32, -m.y as f32), None)?;
            pic.corners(ROUND * k)?;
            pic.fade(Instant::now(), 1.0, None)?;
            Ok(Float {
                source,
                shape,
                show,
                input,
                stage,
                pic,
                face,
                scale: k,
                area,
                at: Rect::default(),
                corner: t.float_corner.min(3),
                wide: (t.float_width as f32).clamp(WIDE.0, WIDE.1),
                away: false,
                over: false,
                lit: None,
                grab: None,
                clicked: None,
            })
        })();
        made.inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    /// To its corner, in the size it should have.
    fn rest(&mut self, a: &App) -> Result<()> {
        let s = size(self.shape, self.wide, self.area, self.scale);
        self.go(a, home(self.corner, s, self.area, GAP * self.scale), a.motion.follow())
    }
    fn go(&mut self, a: &App, to: Rect, spring: Option<rancor_motion::Spring>) -> Result<()> {
        let now = Instant::now();
        let again = (to.w, to.h) != (self.at.w, self.at.h);
        self.at = to;
        self.pic.go(now, to, spring)?;
        self.pic.corners(ROUND * self.scale)?;
        if again {
            self.letter(a)?;
            self.face.go(now, to, None)?;
        } else {
            self.face.go(now, to, spring)?;
        }
        self.region();
        self.stage.commit();
        Ok(())
    }
    /// Clicks go to it, and beside it to whatever is there.
    fn region(&self) {
        let r = self.at;
        let q = (ROUND * self.scale) as i32;
        let one = [(r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, q)];
        win::region(self.input, if self.away { &[] } else { &one });
    }
    fn buttons(&self) -> [(Hit, Rect); 2] {
        let w = self.at.w / self.scale;
        [(Hit::Shut, rect(8.0, 8.0, BUTTON, BUTTON)), (Hit::Back, rect(w - 8.0 - BUTTON, 8.0, BUTTON, BUTTON))]
    }
    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let (x, y) = ((x - self.at.x) / self.scale, (y - self.at.y) / self.scale);
        self.buttons().into_iter().find(|b| b.1.contains(x, y)).map(|b| b.0)
    }
    fn letter(&mut self, a: &App) -> Result<()> {
        let k = self.scale;
        let (all, lit) = (self.buttons(), self.lit);
        let name = a.st.owner.get(&self.source).map_or(String::new(), |id| a.st.app_name(id));
        self.stage.paint(&mut self.face, (self.at.w / k, self.at.h / k), k, |p| {
            let r = p.area();
            p.fill_gradient(r, ROUND, &[(0.0, Color::BLACK.alpha(0.55)), ((56.0 / r.h).min(0.6), Color::BLACK.alpha(0.0)), (1.0, Color::BLACK.alpha(0.0))], false);
            p.stroke(r.inset(0.5, 0.5), ROUND, 1.0, Color::WHITE.alpha(0.26));
            for (h, b) in all {
                p.circle(b.cx(), b.cy(), BUTTON / 2.0, Color::WHITE.alpha(if lit == Some(h) { 0.34 } else { 0.2 }));
                p.icon(if h == Hit::Shut { g::CLOSE } else { g::OPEN }, b, 11.0, Color::WHITE);
            }
            let t = rect(44.0, 8.0, r.w - 88.0, BUTTON);
            if t.w > 60.0 {
                p.text(&name, t, style(12.0, 600, Color::WHITE, Align::Center));
            }
        })
    }
    fn look(&mut self, a: &App) {
        let now = Instant::now();
        let on = !self.away;
        let _ = self.pic.fade(now, on as u8 as f32, a.motion.feedback());
        let _ = self.face.fade(now, (on && self.over) as u8 as f32, a.motion.feedback());
        self.stage.commit();
    }
}
impl Drop for Float {
    fn drop(&mut self) {
        win::visible(self.show, false);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

impl App {
    /// This window, or the one in front; and if there is one already, that is put away.
    pub fn float(&mut self, h: Option<isize>) {
        let h = h.unwrap_or(self.st.active);
        if self.float.take().is_some_and(|f| f.source == h) || self.run.hands_off || !self.st.owner.contains_key(&h) {
            return;
        }
        if self.st.wins.iter().any(|w| w.hwnd == h && w.minimized) {
            // There is no picture of it as long as it is minimised.
            wins::activate(h);
        }
        let made = Float::new(self, h).and_then(|mut f| {
            f.rest(self)?;
            f.look(self);
            Ok(f)
        });
        match made {
            Ok(f) => {
                win::visible(f.show, true);
                win::visible(f.input, true);
                win::raise(f.show);
                win::raise(f.input);
                self.float = Some(f);
                crate::uia::announce(self, tr("Floating in a corner"));
                // The one behind it comes forward: what floats is not what is being worked with.
                let next = self.st.wins.iter().find(|w| !w.minimized && w.hwnd != h && w.monitor == self.monitor_of(h)).map(|w| w.hwnd);
                if self.st.active == h {
                    match next {
                        Some(n) => wins::activate(n),
                        None => self.float_look(),
                    }
                }
            }
            Err(_) => self.say(tr("This window cannot float"), &wins::title(h)),
        }
    }
    fn monitor_of(&self, h: isize) -> isize {
        self.st.wins.iter().find(|w| w.hwnd == h).map_or(0, |w| w.monitor)
    }
    /// Something has changed among the windows.
    pub fn float_look(&mut self) {
        let Some(mut f) = self.float.take() else { return };
        if !wins::exists(f.source) {
            return;
        }
        let away = self.st.active == f.source && self.st.wins.len() > 1 || self.game;
        if away != f.away {
            f.away = away;
            f.over &= !away;
            f.region();
            f.look(self);
        }
        // Its window has another size now: the picture starts over.
        let small = self.st.wins.iter().any(|w| w.hwnd == f.source && w.minimized);
        if let Some(r) = wins::seen(f.source).filter(|r| !small && r.w > 40.0 && ((r.w / r.h) / (f.shape.0 / f.shape.1) - 1.0).abs() > 0.03) {
            let made = f.stage.actor((r.w, r.h)).and_then(|mut p| {
                let shape = f.stage.picture(&mut p, f.source, (0.0, 0.0), 1.0)?;
                p.resize(shape, 0.0)?;
                f.stage.shade(&p, 34.0 * shape.0 / 320.0, 0.5)?;
                f.stage.order(&p, Some(&f.face))?;
                p.go(Instant::now(), f.at, None)?;
                (f.shape, f.pic) = (shape, p);
                f.rest(self)
            });
            if made.is_err() {
                return;
            }
            f.look(self);
        }
        self.float = Some(f);
    }
    pub fn float_event(&mut self, e: &Ev) -> bool {
        let Some(mine) = self.float.as_ref().map(|f| f.input) else { return false };
        if matches!(e, Ev::Display) {
            self.float = None;
            return false;
        }
        let ours = matches!(*e, Ev::Move(h, ..) | Ev::Leave(h) | Ev::Press(h, ..) | Ev::Release(h, ..) | Ev::Wheel(h, ..) | Ev::Active(h, _) if h == mine);
        if !ours {
            return false;
        }
        let Some(mut f) = self.float.take() else { return false };
        let mut end = None;
        match *e {
            Ev::Move(_, x, y) => self.float_moved(&mut f, x as f32, y as f32),
            Ev::Leave(_) if f.grab.is_none() => {
                (f.over, f.lit) = (false, None);
                f.look(self);
            }
            Ev::Press(_, Button::Left, x, y) => {
                let (x, y) = (x as f32, y as f32);
                win::capture(Some(f.input));
                f.grab = Some(Grab { hold: (x - f.at.x, y - f.at.y), from: (x, y), moved: false, on: f.hit(x, y), trail: vec![] });
            }
            Ev::Release(_, Button::Left, x, y) => {
                win::capture(None);
                if let Some(q) = f.grab.take() {
                    end = self.float_let_go(&mut f, q, x as f32, y as f32);
                }
            }
            Ev::Release(_, Button::Middle, ..) => end = Some(Hit::Shut),
            Ev::Wheel(_, by, ..) if f.grab.is_none() => {
                f.wide = (f.wide * 1.1f32.powf(by as f32 / 120.0)).clamp(WIDE.0, WIDE.1);
                let _ = f.rest(self);
                let wide = f.wide as u16;
                self.set(|c| c.tiles.float_width = wide);
            }
            _ => {}
        }
        match end {
            Some(Hit::Shut) => {}
            Some(Hit::Back) => wins::activate(f.source),
            None => self.float = Some(f),
        }
        true
    }
    fn float_moved(&mut self, f: &mut Float, x: f32, y: f32) {
        if let Some(q) = &mut f.grab {
            q.moved |= (x - q.from.0).hypot(y - q.from.1) > 4.0 * f.scale;
            if q.moved && q.on.is_none() {
                let now = Instant::now();
                q.trail.retain(|t| now - t.0 < Duration::from_millis(90));
                q.trail.push((now, x, y));
                let to = rect(x - q.hold.0, y - q.hold.1, f.at.w, f.at.h);
                let _ = f.go(self, to, None);
            }
            return;
        }
        let lit = f.hit(x, y);
        if !f.over || lit != f.lit {
            (f.over, f.lit) = (true, lit);
            let _ = f.letter(self);
            f.look(self);
        }
    }
    fn float_let_go(&mut self, f: &mut Float, q: Grab, x: f32, y: f32) -> Option<Hit> {
        if let Some(on) = q.on {
            return Some(on).filter(|_| f.hit(x, y) == Some(on));
        }
        if !q.moved {
            // Twice: back to the window.
            let again = f.clicked.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(450));
            return again.then_some(Hit::Back);
        }
        let speed = match (q.trail.first(), q.trail.last()) {
            (Some(a), Some(b)) if b.0 > a.0 => {
                let t = (b.0 - a.0).as_secs_f32().max(0.008);
                ((b.1 - a.1) / t, (b.2 - a.2) / t)
            }
            _ => (0.0, 0.0),
        };
        f.corner = corner(f.at, speed, f.area);
        let _ = f.rest(self);
        let at = f.corner;
        self.set(|c| c.tiles.float_corner = at);
        None
    }
}

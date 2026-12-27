//! A window of Files, a preview or a board without a mouse: a ring goes from button to button.
//! F6 always starts it, Tab whenever nobody is typing. The small programs have a ring of their own.
use super::win::{self, Button, Ev, Stage};
use super::{kit, App, Read, QUEUE};
use crate::ui::Role;
use crate::win::held;
use rancor_compose::parts::Frame;
use rancor_core::Rect;
use std::time::Duration;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Walk {
    pub h: isize,
    /// Which part and which thing in it, and what that is called.
    pub at: (usize, usize),
    name: String,
    frame: Frame,
}
/// A place the ring can stop at.
struct Stop {
    at: (usize, usize),
    name: String,
    r: Rect,
    /// How far it is, if it can be moved.
    value: Option<f32>,
}
/// What is reached with the arrows already, or typed into, is left out.
fn stops((groups, _): Read) -> Vec<Stop> {
    let all = groups.into_iter().enumerate().flat_map(|(g, group)| {
        let first = group.first;
        group.things.into_iter().enumerate().map(move |(n, t)| ((g, first + n), t))
    });
    let fit = all.filter(|(_, t)| !t.hidden && t.r.w > 1.0 && !matches!(t.role, Role::Item(_) | Role::Field));
    fit.map(|(at, t)| Stop { at, name: t.name, r: t.r, value: (t.role == Role::Slider).then_some(t.value) }).collect()
}

/// The events of a hand that clicks there.
pub fn click(r: Rect, b: Button, value: Option<f32>, twice: bool) -> Vec<Ev> {
    let (x, y) = ((r.x + r.w * value.unwrap_or(0.5)) as i32, r.cy() as i32);
    let mut v = vec![Ev::Move(x, y), Ev::Press(b, x, y, false), Ev::Release(b, x, y)];
    if twice {
        v.extend([Ev::Press(b, x, y, true), Ev::Release(b, x, y)]);
    }
    v
}

impl App {
    fn stage(&self, h: isize) -> Option<&Stage> {
        let b = self.browsers.iter().find(|b| b.h() == h).map(|b| b.stage());
        b.or_else(|| self.look.as_ref().filter(|l| l.h() == h).map(|l| l.stage())).or_else(|| self.paper.as_ref().filter(|p| p.h() == h).map(|p| p.stage()))
    }
    fn things(&self, h: isize) -> Option<Read> {
        let b = self.browsers.iter().find(|b| b.h() == h).map(|b| b.read());
        let b = b.or_else(|| self.look.as_ref().filter(|l| l.h() == h).map(|l| l.read()));
        let b = b.or_else(|| self.paper.as_ref().filter(|p| p.h() == h).map(|p| p.read()));
        let b = b.or_else(|| self.desk.as_ref().filter(|d| d.h() == h).map(|d| d.read()));
        b.or_else(|| self.rooms.iter().find(|r| r.h() == h).map(|r| r.read()))
    }
    /// Whether a menu is open there, and whether somebody types.
    fn taken(&self, h: isize) -> (bool, bool) {
        let b = self.browsers.iter().find(|b| b.h() == h).map(|b| b.taken());
        let b = b.or_else(|| self.look.as_ref().filter(|l| l.h() == h).map(|l| l.taken()));
        b.or_else(|| self.paper.as_ref().filter(|p| p.h() == h).map(|p| p.taken())).unwrap_or_default()
    }
    /// Let them happen before anything else does.
    pub(super) fn hand(&mut self, h: isize, mut v: Vec<Ev>) {
        v.push(Ev::Leave);
        self.own = v.len();
        QUEUE.with_borrow_mut(|q| v.into_iter().rev().for_each(|e| q.push_front((h, e))));
    }
    /// The first to hear of what happens to a window. True: it is dealt with.
    pub(super) fn walked(&mut self, h: isize, e: &Ev) -> bool {
        if self.own > 0 {
            self.own -= 1;
            return false;
        }
        match e {
            Ev::Key(k) => {
                self.eat = self.key(h, VIRTUAL_KEY(*k));
                self.eat
            }
            // The letter that comes with a key already dealt with.
            Ev::Char(_) => std::mem::take(&mut self.eat),
            Ev::Press(..) | Ev::Active(false) => {
                self.walk = None;
                false
            }
            _ => false,
        }
    }
    fn key(&mut self, h: isize, k: VIRTUAL_KEY) -> bool {
        let (menu, typing) = self.taken(h);
        let shift = held(VK_SHIFT);
        if menu || held(VK_MENU) {
            return false;
        }
        if k == VK_APPS || k == VK_F10 && shift && !win::has_alt(h) {
            return self.menu_key(h);
        }
        if self.stage(h).is_none() || held(VK_CONTROL) {
            return false;
        }
        let here = self.walk.as_ref().filter(|w| w.h == h).map(|w| w.at);
        if k == VK_F6 || k == VK_TAB && (!typing || here.is_some()) {
            self.stroll(h, |i, n| match i {
                None => Some(if shift { n - 1 } else { 0 }),
                Some(0) if shift => None,
                Some(i) if shift => Some(i - 1),
                Some(i) => Some(i + 1).filter(|i| *i < n),
            });
            return true;
        }
        let Some(at) = here else { return false };
        let stops = self.things(h).map(stops).unwrap_or_default();
        let Some(i) = stops.iter().position(|s| s.at == at) else { return false };
        let by = match k {
            VK_LEFT | VK_UP => -1i32,
            VK_RIGHT | VK_DOWN => 1,
            VK_RETURN | VK_SPACE => {
                if stops[i].value.is_none() {
                    self.hand(h, click(stops[i].r, Button::Left, None, false));
                }
                return true;
            }
            VK_ESCAPE => {
                self.walk = None;
                return true;
            }
            VK_SHIFT | VK_CONTROL | VK_MENU => return false,
            // Anything else is meant for the window again.
            _ => {
                self.walk = None;
                return false;
            }
        };
        match stops[i].value {
            Some(v) => self.hand(h, click(stops[i].r, Button::Left, Some((v + by as f32 * 0.05).clamp(0.0, 0.999)), false)),
            // Within what belongs together.
            None => {
                let to = (i as i32 + by).clamp(0, stops.len() as i32 - 1) as usize;
                if stops[to].at.0 == at.0 {
                    self.stroll(h, |_, _| Some(to));
                }
            }
        }
        true
    }
    /// The menu of what the keys are at, or of the empty place around.
    fn menu_key(&mut self, h: isize) -> bool {
        let Some((groups, focus)) = self.things(h) else { return false };
        let at = self.walk.as_ref().filter(|w| w.h == h).map(|w| w.at).or(focus);
        let thing = at.and_then(|(g, n)| groups.get(g)?.things.get(n.checked_sub(groups[g].first)?)).filter(|t| !t.hidden).map(|t| t.r);
        let free = || {
            let g = groups.iter().find(|g| g.things.iter().any(|t| matches!(t.role, Role::Item(_)))).or(groups.first())?;
            // From the middle down first: the bar lies over the top.
            let spots = (20..39).chain(4..20).flat_map(|y| (1..40).map(move |x| (g.r.x + g.r.w * x as f32 / 40.0, g.r.y + g.r.h * y as f32 / 40.0)));
            let bare = |p: &(f32, f32)| !groups.iter().flat_map(|g| &g.things).any(|t| t.r.inset(-6.0, -6.0).contains(p.0, p.1));
            spots.into_iter().find(bare).map(|(x, y)| rancor_core::rect(x, y, 0.0, 0.0))
        };
        let Some(r) = thing.or_else(free) else { return false };
        let mut v = click(r, Button::Right, None, false);
        // Without the last word of the hand the menu would think the pointer is there.
        v.remove(0);
        self.hand(h, v);
        true
    }
    /// To another stop: the number of the one it is at and how many there are, and which one is next.
    fn stroll(&mut self, h: isize, next: impl Fn(Option<usize>, usize) -> Option<usize>) {
        let mut stops = self.things(h).map(stops).unwrap_or_default();
        let old = self.walk.take().filter(|w| w.h == h);
        if stops.is_empty() {
            return;
        }
        let now = old.as_ref().and_then(|w| stops.iter().position(|s| s.at == w.at));
        let Some(to) = next(now, stops.len()) else { return };
        let s = stops.swap_remove(to);
        if let Err(e) = self.ring(h, old, s) {
            eprintln!("{e}");
        }
    }
    fn ring(&mut self, h: isize, old: Option<Walk>, s: Stop) -> Result<()> {
        let Some(stage) = self.stage(h) else { return Ok(()) };
        let k = stage.scale;
        let mut w = match old {
            Some(w) => w,
            None => {
                let frame = Frame::new(&self.env.gfx, (stage.w * k, stage.hgt * k), 2.5 * k, self.env.pal.accent)?;
                Walk { h, at: s.at, name: String::new(), frame }
            }
        };
        // A window that was dressed anew has forgotten it.
        let _ = stage.root.Children()?.Remove(&w.frame.visual);
        kit::above(&stage.root, &w.frame.visual)?;
        w.frame.go(s.r.inset(-3.0 * k, -3.0 * k), (s.r.h / 2.0 + 3.0 * k).min(14.0 * k), self.env.motion.follow(), Duration::from_millis(60))?;
        (w.at, w.name) = (s.at, s.name);
        self.walk = Some(w);
        Ok(())
    }
    /// After everything has been painted: is what it was at still there, and where?
    pub(super) fn follow(&mut self) {
        let Some(w) = self.walk.take() else { return };
        if self.taken(w.h).0 {
            self.walk = Some(w);
            return;
        }
        let mut stops = self.things(w.h).map(stops).unwrap_or_default();
        let same =
            stops.iter().position(|s| s.at == w.at && s.name == w.name).or_else(|| stops.iter().position(|s| s.at.0 == w.at.0 && s.name == w.name)).or_else(|| stops.iter().position(|s| s.at == w.at));
        if let Some(i) = same {
            let s = stops.swap_remove(i);
            if let Err(e) = self.ring(w.h, Some(w), s) {
                eprintln!("{e}");
            }
        }
    }
}
impl Drop for Walk {
    fn drop(&mut self) {
        // From the window it was in, if that is still there.
        if let Some(p) = self.frame.visual.Parent().ok().and_then(|p| p.Children().ok()) {
            let _ = p.Remove(&self.frame.visual);
        }
    }
}

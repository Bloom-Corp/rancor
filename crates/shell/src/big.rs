//! The large pointer: whoever shakes the mouse sees it grow, and shrink again where it is.
use crate::app::App;
use crate::win;
use rancor_compose::{Actor, Stage};
use rancor_core::color::Color;
use rancor_core::rect;
use rancor_motion::{Animated, Spring};
use rancor_platform as os;
use std::time::{Duration, Instant};
use windows::core::Result;

/// How large it gets, compared with the small one.
const LARGE: f32 = 4.4;
/// It shrinks when the mouse has not been shaken for this long.
const REST: Duration = Duration::from_millis(420);
const SIDE: f32 = 24.0;
/// The arrow of Windows. Its tip is where it points.
const ARROW: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 16.6), (3.9, 13.1), (6.5, 19.0), (9.1, 17.9), (6.5, 12.1), (11.7, 11.7)];
/// Room at the left and top for the line around it.
const ROOM: f32 = 1.5;

pub struct Big {
    win: isize,
    stage: Stage,
    arrow: Actor,
    from: (i32, i32),
    /// Pixels of the screen for each of its own at its small size.
    scale: f32,
    grown: Animated,
    until: Instant,
}
impl Big {
    fn new(a: &App) -> Result<Big> {
        let all = a.screens.iter().map(|s| (s.m.x, s.m.y, s.m.x + s.m.w, s.m.y + s.m.h));
        let (x, y, r, b) = all.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))).unwrap_or_default();
        let (at, now) = (os::util::cursor(), Instant::now());
        let on = |s: &&crate::overlay::Overlay| (s.m.x..s.m.x + s.m.w).contains(&at.0) && (s.m.y..s.m.y + s.m.h).contains(&at.1);
        let scale = a.screens.iter().find(on).or(a.screens.first()).map_or(1.0, |s| s.scale);
        let win = win::pane(x, y, r - x, b - y)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let mut arrow = stage.actor((SIDE, SIDE))?;
            // Painted as large as it gets, so that it is sharp all the way.
            stage.paint(&mut arrow, (SIDE, SIDE), scale * LARGE, |p| {
                let put = |by: f32| ARROW.map(|(x, y)| (x + ROOM + by * 0.5, y + ROOM + by));
                for (by, dark) in [(1.3, 0.07), (0.9, 0.10), (0.5, 0.13)] {
                    p.shape(&put(by), 0.5, &[(0.0, Color::BLACK.alpha(dark))], (1.6 + by, Color::BLACK.alpha(dark * 0.6)));
                }
                p.shape(&put(0.0), 0.45, &[(0.0, Color::WHITE)], (0.9, Color::BLACK));
            })?;
            arrow.fade(now, 1.0, None)?;
            Ok(Big { win, stage, arrow, from: (x, y), scale, grown: Animated::new(1.0), until: now + REST })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn place(&mut self, now: Instant) {
        let (x, y) = os::util::cursor();
        let k = self.scale * self.grown.value(now);
        let to = rect((x - self.from.0) as f32 - ROOM * k, (y - self.from.1) as f32 - ROOM * k, SIDE * k, SIDE * k);
        let _ = self.arrow.go(now, to, None);
        self.stage.commit();
    }
}

impl App {
    /// The mouse is being shaken, again and again.
    pub fn shaken(&mut self) {
        if self.run.hands_off || self.snap.is_some() || self.roll.is_some() {
            return;
        }
        let now = Instant::now();
        if let Some(b) = &mut self.big {
            b.until = now + REST;
            return;
        }
        let Ok(mut b) = Big::new(self) else { return };
        // Without animations it is large at once.
        let quick = self.motion.follow().map(|_| Spring::new(15.0, 0.72));
        b.grown.go(now, LARGE, quick);
        b.place(now);
        win::visible(b.win, true);
        win::raise(b.win);
        os::seek::hide(true);
        self.big = Some(b);
    }
    /// One picture later.
    pub fn big_step(&mut self) {
        let now = Instant::now();
        let calm = self.motion.follow().map(|_| Spring::new(19.0, 1.0));
        let Some(b) = &mut self.big else { return };
        if now > b.until && b.grown.target() > 1.0 {
            b.grown.go(now, 1.0, calm);
        } else if now < b.until && b.grown.target() == 1.0 {
            b.grown.go(now, LARGE, calm);
        }
        if b.grown.target() == 1.0 && b.grown.value(now) < 1.04 {
            return self.end_big();
        }
        b.place(now);
    }
    pub fn end_big(&mut self) {
        if let Some(b) = self.big.take() {
            // The small one is there first.
            os::seek::hide(false);
            let w = b.win;
            win::visible(w, false);
            drop(b);
            win::destroy(w);
        }
    }
}

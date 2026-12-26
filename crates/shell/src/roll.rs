//! While something long is being scrolled for a picture: a frame around it, and beside it the picture as it grows.
use crate::app::App;
use crate::files::kit::style;
use crate::jobs::{self, Msg, Take};
use crate::snap::plate;
use crate::ui::g;
use crate::win;
use rancor_compose::{Actor, Align, Bitmap, Stage};
use rancor_core::color::Color;
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use rancor_motion::{Animated, Spring};
use rancor_platform::image::Pixels;
use rancor_platform::{self as os, roll::Seen, wins};
use std::rc::Rc;
use std::time::Instant;
use windows::core::Result;

/// The small picture, and how high it may get.
const WIDE: f32 = 132.0;
const HIGH: f32 = 300.0;
const NOTE: f32 = 40.0;
const GAP: f32 = 14.0;

pub struct RollView {
    /// It ends when this goes.
    going: Option<os::roll::Rolling>,
    win: isize,
    stage: Stage,
    scale: f32,
    /// The box on this screen, in pixels.
    area: Rect,
    screen: (f32, f32),
    dims: [Actor; 4],
    lines: [Actor; 4],
    strip: Actor,
    note: Actor,
    /// Its end, twice as high as what can be seen of it.
    small: Option<Rc<Bitmap>>,
    /// So many rows there are, and so many are shown.
    high: usize,
    shown: Animated,
    drawn: f32,
    over: bool,
}
impl RollView {
    fn new(a: &App, screen: Rect, area: Rect, scale: f32) -> Result<RollView> {
        let win = win::pane(screen.x as i32, screen.y as i32, screen.w as i32, screen.h as i32)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let now = Instant::now();
            let flat = |c: Color, r: Rect| -> Result<Actor> {
                let mut x = stage.actor((0.0, 0.0))?;
                stage.tint(&mut x, c)?;
                x.lie(now, r)?;
                x.fade(now, 1.0, a.motion.follow())?;
                Ok(x)
            };
            let (w, h, r) = (screen.w, screen.h, area);
            let (dark, t, blue) = (Color::BLACK.alpha(0.42), (2.0 * scale).round(), a.st.pal.accent);
            let dims = [
                flat(dark, rect(0.0, 0.0, w, r.y))?,
                flat(dark, rect(0.0, r.bottom(), w, h - r.bottom()))?,
                flat(dark, rect(0.0, r.y, r.x, r.h))?,
                flat(dark, rect(r.right(), r.y, w - r.right(), r.h))?,
            ];
            let lines = [
                flat(blue, rect(r.x - t, r.y - t, r.w + 2.0 * t, t))?,
                flat(blue, rect(r.x - t, r.bottom(), r.w + 2.0 * t, t))?,
                flat(blue, rect(r.x - t, r.y, t, r.h))?,
                flat(blue, rect(r.right(), r.y, t, r.h))?,
            ];
            // Where there is no room beside it, they lie on what is being taken.
            let gap = GAP * scale;
            if beside(r, WIDE * scale, gap, w) >= r.x && beside(r, WIDE * scale, gap, w) < r.right() || r.bottom() + NOTE * scale + 2.0 * gap > h {
                win::unseen(win);
            }
            let (mut strip, note) = (stage.actor((8.0, 8.0))?, stage.actor((8.0, 8.0))?);
            strip.corners(12.0 * scale)?;
            Ok(RollView { going: None, win, stage, scale, area, screen: (w, h), dims, lines, strip, note, small: None, high: 0, shown: Animated::new(0.0), drawn: -1.0, over: false })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    /// The small picture as far as it goes by now, and its height in words.
    fn draw(&mut self, a: &App, now: Instant) -> Result<()> {
        let shown = self.shown.value(now);
        if (shown - self.drawn).abs() < 0.5 {
            return Ok(());
        }
        let Some(b) = self.small.clone() else { return Ok(()) };
        let first = self.drawn < 0.0;
        self.drawn = shown;
        let (k, c, t) = (self.scale, &a.st.pal, a.motion.follow());
        // Rows of the picture for each unit.
        let each = self.area.w / WIDE;
        let h = (shown / each).clamp(24.0, HIGH).ceil();
        let below = (self.high as f32 - shown).max(0.0) / each;
        self.stage.paint(&mut self.strip, (WIDE, h), k, |p| {
            let all = b.h as f32 * WIDE / b.w as f32;
            p.fill(p.area(), 0.0, plate(c));
            p.image(&b, rect(0.0, h - all + below, WIDE, all), 0.0, 1.0);
            p.stroke(p.area().inset(0.5, 0.5), 12.0, 1.0, Color::WHITE.alpha(0.3));
        })?;
        let (side, gap, r) = (WIDE * k, GAP * k, self.area);
        let x = beside(r, side, gap, self.screen.0);
        let y = (r.y + gap).min(self.screen.1 - HIGH * k - gap).max(gap);
        self.strip.go(now, rect(x.round(), y.round(), side.ceil(), (h * k).ceil()), None)?;
        if first {
            self.strip.fade(now, 1.0, t)?;
        }

        let (left, right) = (format!("{} px", shown.round() as usize), tr("Move the mouse to finish"));
        let wide = |s: &str, w: u16| a.gfx.shared.measure(s, 13.0, w, None).0.ceil();
        // It keeps its size while the number grows.
        let (l, q) = (wide("20000 px", 600), wide(right, 400));
        let w = 40.0 + l + 14.0 + q + 18.0;
        self.stage.paint(&mut self.note, (w, NOTE), k, |p| {
            p.fill(p.area(), NOTE / 2.0, plate(c));
            p.stroke_gradient(p.area().inset(0.5, 0.5), NOTE / 2.0, 1.0, &[(0.0, c.text.alpha(0.22)), (1.0, c.text.alpha(0.08))], false);
            p.icon(g::LONG, rect(14.0, 0.0, 20.0, NOTE), 15.0, c.accent);
            p.text(&left, rect(40.0, 0.0, l + 4.0, NOTE), style(13.0, 600, c.text, Align::Left));
            p.text(right, rect(40.0 + l + 14.0, 0.0, q + 6.0, NOTE), style(13.0, 400, c.dim, Align::Left));
        })?;
        let (nw, nh) = (w * k, NOTE * k);
        let y = if r.bottom() + nh + 2.0 * gap <= self.screen.1 { r.bottom() + gap } else { r.bottom() - gap - nh };
        let x = (r.cx() - nw / 2.0).clamp(gap, (self.screen.0 - nw - gap).max(gap));
        self.note.go(now, rect(x.round(), y.round(), nw.ceil(), nh.ceil()), None)?;
        if first {
            self.note.fade(now, 1.0, t)?;
        }
        Ok(())
    }
    fn leave(&mut self, now: Instant, how: Option<Spring>) {
        self.over = true;
        for a in self.dims.iter_mut().chain(&mut self.lines).chain([&mut self.strip, &mut self.note]) {
            let _ = a.fade(now, 0.0, how);
        }
    }
}

/// Where the small picture goes: right, left, or on it.
fn beside(r: Rect, side: f32, gap: f32, w: f32) -> f32 {
    if r.right() + side + 2.0 * gap <= w {
        r.right() + gap
    } else if r.x >= side + 2.0 * gap {
        r.x - gap - side
    } else {
        r.right() - gap - side
    }
}

impl App {
    /// `area` of this screen, and the window it belongs to if all of one was meant.
    pub fn start_roll(&mut self, screen: Rect, area: Rect, scale: f32, of: Option<isize>) {
        if self.roll.is_some() || area.w < 40.0 || area.h < 60.0 {
            return self.say(tr("That is too small to scroll"), "");
        }
        if let Some(h) = of {
            wins::front(h);
        }
        let Ok(mut v) = RollView::new(self, screen, area, scale) else { return };
        v.stage.commit();
        win::visible(v.win, true);
        win::raise(v.win);
        let small = ((WIDE * scale).round() as u32, (2.0 * HIGH * scale) as u32);
        v.going = Some(os::roll::start(area.offset(screen.x, screen.y), small, self.link.post(Msg::Rolled)));
        self.roll = Some(v);
        crate::uia::announce(self, tr("Scrolling screenshot"));
    }
    pub fn rolled(&mut self, s: Seen) {
        let now = Instant::now();
        let t = self.motion.follow().map(|_| Spring::new(11.0, 1.0));
        match s {
            Seen::Grew(high, Pixels { w, h, bgra }) => {
                let Some(v) = &mut self.roll else { return };
                v.small = Some(Bitmap::new(w, h, bgra));
                v.shown.go(now, high as f32, if v.high == 0 { None } else { t });
                v.high = high;
            }
            Seen::Done(p) => {
                let how = self.motion.retreat();
                if let Some(v) = &mut self.roll {
                    v.going = None;
                    v.leave(now, how);
                    v.stage.commit();
                }
                match p {
                    Some(p) => jobs::snap(&self.link, Take::Seen(p, 0.0), false, self.st.cfg.general.shots_folder),
                    None => self.say(tr("That did not work"), ""),
                }
            }
        }
    }
    /// One picture later.
    pub fn roll_step(&mut self) {
        let now = Instant::now();
        let Some(mut v) = self.roll.take() else { return };
        if v.over && !v.dims[0].moving(now) {
            let w = v.win;
            win::visible(w, false);
            drop(v);
            return win::destroy(w);
        }
        if !v.over {
            let _ = v.draw(self, now);
            v.stage.commit();
        }
        self.roll = Some(v);
    }
}

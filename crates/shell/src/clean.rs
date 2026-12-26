//! The keys rest while somebody cleans the keyboard. Both Shift keys together end it, or a click, or two minutes.
use crate::app::{App, Tick};
use crate::files::kit::style;
use crate::ui::g;
use crate::win::{self, Ev};
use rancor_compose::{Actor, Align, Stage};
use rancor_core::color::Color;
use rancor_core::i18n::tr;
use rancor_core::rect;
use rancor_motion::Spring;
use rancor_platform::keys;
use std::time::Instant;
use windows::core::Result;

/// For so long at most, in seconds.
const LONG: u64 = 120;
const CARD: (f32, f32) = (430.0, 296.0);
const PAD: f32 = 40.0;

pub struct Clean {
    win: isize,
    stage: Stage,
    wash: Actor,
    card: Actor,
    scale: f32,
    /// In the middle of the screen, in pixels.
    mid: (f32, f32),
}
impl Clean {
    fn new(a: &App) -> Result<Clean> {
        let s = a.screen(a.here()).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (m, k) = (&s.m, s.scale);
        let win = win::board(m.x, m.y, m.w, m.h)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let mut wash = stage.actor((8.0, 8.0))?;
            stage.tint(&mut wash, Color::BLACK)?;
            wash.lie(Instant::now(), rect(0.0, 0.0, m.w as f32, m.h as f32))?;
            let card = stage.actor((8.0, 8.0))?;
            Ok(Clean { win, stage, wash, card, scale: k, mid: (m.w as f32 / 2.0, m.h as f32 / 2.0) })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn paint(&mut self, a: &App, left: u64) -> Result<()> {
        let c = &a.st.pal;
        self.stage.paint(&mut self.card, (CARD.0 + 2.0 * PAD, CARD.1 + 2.0 * PAD), self.scale, |p| {
            let r = rect(PAD, PAD, CARD.0, CARD.1);
            for i in 0..16 {
                let by = 30.0 - i as f32 * 1.9;
                p.fill(r.offset(0.0, 8.0).inset(-by, -by), 34.0 + by, Color::BLACK.alpha(0.018));
            }
            p.fill(r, 34.0, crate::snap::plate(c).alpha(1.0));
            p.stroke_gradient(r.inset(0.5, 0.5), 34.0, 1.0, &[(0.0, c.text.alpha(0.22)), (1.0, c.text.alpha(0.06))], false);
            let (x, y) = (r.cx(), r.y + 84.0);
            p.ring(x, y, 46.0, 5.0, left as f32 / LONG as f32, c.accent, c.track);
            p.icon(g::KEYBOARD, rect(x - 30.0, y - 32.0, 60.0, 44.0), 30.0, c.text);
            p.text(&format!("{}:{:02}", left / 60, left % 60), rect(x - 30.0, y + 10.0, 60.0, 18.0), style(12.5, 600, c.dim, Align::Center));
            p.text(tr("The keyboard is asleep"), rect(r.x + 20.0, r.y + 150.0, r.w - 40.0, 28.0), style(20.0, 700, c.text, Align::Center));
            p.text(tr("Wipe the keys. Nothing you press does anything."), rect(r.x + 20.0, r.y + 182.0, r.w - 40.0, 20.0), style(13.5, 400, c.dim, Align::Center));
            // The two keys that wake it up.
            let t = tr("Both Shift keys, or a click, wake it up");
            let w = p.measure(t, 13.0, 600) + 40.0;
            let q = rect(r.cx() - w / 2.0, r.bottom() - 62.0, w, 36.0);
            p.fill(q, 18.0, c.text.alpha(0.09));
            p.text(t, q, style(13.0, 600, c.text, Align::Center));
        })
    }
}
impl App {
    pub fn begin_clean(&mut self) {
        if self.run.hands_off || self.cleaning.is_some() {
            return;
        }
        if self.deaf() {
            return self.say(tr("This needs the keys of Rancor"), tr("It works when Rancor runs instead of the taskbar"));
        }
        // It may be the only thing the keys are needed for.
        self.listen_to_keys();
        self.close(false);
        let Ok(mut c) = Clean::new(self) else { return };
        let _ = c.paint(self, LONG);
        let now = Instant::now();
        let at = |by: f32, c: &Clean| {
            let (w, h) = ((CARD.0 + 2.0 * PAD) * c.scale * by, (CARD.1 + 2.0 * PAD) * c.scale * by);
            rect(c.mid.0 - w / 2.0, c.mid.1 - h / 2.0, w, h)
        };
        let spring = self.motion.follow().map(|_| Spring::new(17.0, 0.8));
        let (small, full) = (at(if spring.is_some() { 0.85 } else { 1.0 }, &c), at(1.0, &c));
        let _ = c.card.go(now, small, None);
        let _ = c.card.go(now, full, spring);
        let _ = c.card.fade(now, 1.0, self.motion.follow());
        let _ = c.wash.fade(now, 0.55, self.motion.follow());
        c.stage.commit();
        win::visible(c.win, true);
        win::raise(c.win);
        self.cleaning = Some(c);
        keys::clean(LONG * 1000);
        self.after(Tick::Rest, 1000);
        crate::uia::announce(self, tr("The keyboard is asleep"));
    }
    /// Another second.
    pub fn clean_tick(&mut self) {
        let left = keys::cleaning().unwrap_or(0).div_ceil(1000);
        if left == 0 {
            return self.end_clean();
        }
        if let Some(mut c) = self.cleaning.take() {
            let _ = c.paint(self, left);
            c.stage.commit();
            self.cleaning = Some(c);
        }
        self.after(Tick::Rest, 1000);
    }
    pub fn end_clean(&mut self) {
        keys::clean(0);
        self.cancel(Tick::Rest);
        if let Some(c) = self.cleaning.take() {
            let w = c.win;
            win::visible(w, false);
            drop(c);
            win::destroy(w);
            self.take_over();
            self.flash(crate::state::Flash::Copied(tr("The keyboard is awake").into()), 1800);
        }
    }
    pub fn clean_event(&mut self, e: &Ev) -> bool {
        let Some(c) = &self.cleaning else { return false };
        let mine = c.win;
        match *e {
            Ev::Release(h, ..) if h == mine => {
                self.end_clean();
                true
            }
            Ev::Move(h, ..) | Ev::Press(h, ..) | Ev::Wheel(h, ..) | Ev::Leave(h) => h == mine,
            Ev::Display => {
                self.end_clean();
                false
            }
            _ => false,
        }
    }
}

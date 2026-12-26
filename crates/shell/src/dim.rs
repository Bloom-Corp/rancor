//! Everything but the window in front gets darker. A dark pane lies right below that window. When another one comes forward,
//! a second pane goes there and gets dark while the first one fades, so that nothing jumps.
use crate::app::App;
use crate::win;
use rancor_compose::{Actor, Stage};
use rancor_core::color::Color;
use rancor_core::rect;
use rancor_motion::Spring;
use rancor_platform::wins;
use std::time::Instant;
use windows::core::Result;

struct Veil {
    win: isize,
    stage: Stage,
    dark: Actor,
}
pub struct Dim {
    veils: [Veil; 2],
    /// Which of them is the one that counts, and below what it lies; 0: nothing is dark.
    now: usize,
    below: isize,
    by: f32,
}
impl Veil {
    fn new(a: &App) -> Result<Veil> {
        let all = a.screens.iter().map(|s| (s.m.x, s.m.y, s.m.x + s.m.w, s.m.y + s.m.h));
        let (x, y, r, b) = all.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))).unwrap_or_default();
        let win = win::pane(x, y, r - x, b - y)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let mut dark = stage.actor((8.0, 8.0))?;
            stage.tint(&mut dark, Color::BLACK)?;
            dark.lie(Instant::now(), rect(0.0, 0.0, (r - x) as f32, (b - y) as f32))?;
            stage.commit();
            Ok(Veil { win, stage, dark })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn fade(&mut self, to: f32, spring: Option<Spring>) {
        let _ = self.dark.fade(Instant::now(), to, spring);
        self.stage.commit();
    }
}
impl App {
    pub fn toggle_dim(&mut self) {
        self.set(|c| c.tiles.dim ^= true);
        let on = self.st.cfg.tiles.dim;
        self.flash(crate::state::Flash::Switch(crate::ui::g::NIGHT, rancor_core::i18n::tr("Dim the rest"), on), 1600);
    }
    /// Another window is in front, or it is not wanted any more.
    pub fn dim(&mut self) {
        let t = &self.st.cfg.tiles;
        if !t.dim || self.run.hands_off || self.game {
            return self.end_dim();
        }
        let by = t.dim_by as f32 / 100.0;
        let h = wins::root_owner(wins::foreground());
        // Our own panels do not count, and the desktop is there to be seen.
        if self.screens.iter().any(|s| s.input == h) {
            return;
        }
        let below = if self.st.owner.contains_key(&h) && self.covered.is_empty() { h } else { 0 };
        let spring = self.motion.follow().map(|_| Spring::new(15.0, 1.0));
        if self.dim.is_none() {
            if below == 0 {
                return;
            }
            let (Ok(a), Ok(b)) = (Veil::new(self), Veil::new(self)) else { return };
            self.dim = Some(Dim { veils: [a, b], now: 0, below: 0, by: 0.0 });
        }
        let Some(d) = &mut self.dim else { return };
        if (d.below, d.by) == (below, by) {
            // It may have been brought to the front again.
            if below != 0 {
                win::under(d.veils[d.now].win, below);
            }
            return;
        }
        if d.below != below {
            d.veils[d.now].fade(0.0, spring);
            d.now ^= 1;
        }
        (d.below, d.by) = (below, by);
        if below != 0 {
            let v = &mut d.veils[d.now];
            win::under(v.win, below);
            v.fade(by, spring);
        }
    }
    pub fn end_dim(&mut self) {
        if let Some(d) = self.dim.take() {
            for v in d.veils {
                let w = v.win;
                win::visible(w, false);
                drop(v);
                win::destroy(w);
            }
        }
    }
}

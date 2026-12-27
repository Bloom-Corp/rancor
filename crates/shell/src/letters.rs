//! Clicking without the mouse: a key puts letters on everything that can be clicked in the window in front, and typing
//! them clicks it. With Shift it is the other button.
use crate::app::{App, Tick};
use crate::files::kit::style;
use crate::jobs::Msg;
use crate::win;
use rancor_compose::{Actor, Align, Stage};
use rancor_core::color::{rgb, Color};
use rancor_core::i18n::tr;
use rancor_core::{letters, rect, Rect};
use rancor_platform::reader::{self, Spots};
use rancor_platform::{keys, seek, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Nobody looks for a letter longer than this.
const STAYS: u64 = 20_000;
const HIGH: f32 = 17.0;
const SIZE: f32 = 11.5;

pub struct Letters {
    win: isize,
    stage: Stage,
    pic: Actor,
    scale: f32,
    size: (f32, f32),
    /// The number of the thing, where its letters are, and what they are.
    all: Vec<(usize, Rect, String)>,
    typed: String,
    of: isize,
    until: Instant,
}
impl Letters {
    fn new(a: &App, s: Spots) -> Result<Letters> {
        let on = util::monitor_of(s.window);
        let m = a.screens.iter().find(|x| x.m.id == on).or(a.screens.first()).ok_or(windows::Win32::Foundation::E_FAIL)?;
        let (k, m) = (m.scale, &m.m);
        let size = (m.w as f32 / k, m.h as f32 / k);
        let rects: Vec<Rect> = s.all.iter().map(|x| x.at.offset(-m.x as f32, -m.y as f32).scale(1.0 / k)).collect();
        let codes = letters::codes(rects.len());
        let sizes: Vec<(f32, f32)> = codes.iter().map(|c| ((a.gfx.shared.measure(c, SIZE, 700, None).0 + 9.0).ceil(), HIGH)).collect();
        let at = letters::labels(&rects, &sizes, rect(0.0, 0.0, size.0, size.1));
        let all = s.all.iter().zip(at).zip(codes).map(|((x, r), c)| (x.n, r, c)).collect();
        let win = win::pane(m.x, m.y, m.w, m.h)?;
        let made = (|| {
            let stage = Stage::new(&a.gfx, win)?;
            let pic = stage.actor((8.0, 8.0))?;
            Ok(Letters { win, stage, pic, scale: k, size, all, typed: String::new(), of: s.window, until: Instant::now() + std::time::Duration::from_millis(STAYS) })
        })();
        made.inspect_err(|_| win::destroy(win))
    }
    fn paint(&mut self) -> Result<()> {
        let (all, typed) = (&self.all, self.typed.as_str());
        self.stage.paint(&mut self.pic, self.size, self.scale, |p| {
            for (_, r, c) in all.iter().filter(|x| x.2.starts_with(typed)) {
                p.fill(r.inset(-1.0, -1.0).offset(0.0, 1.0), 5.5, Color::BLACK.alpha(0.28));
                p.fill(*r, 4.5, rgb(0xe0a800));
                p.fill(rect(r.x, r.y, r.w, r.h - 1.0), 4.5, rgb(0xffd426));
                let (gone, left) = c.split_at(typed.len());
                let (w, all) = (p.measure(gone, SIZE, 700), p.measure(c, SIZE, 700));
                let x = r.cx() - all / 2.0;
                let at = |x: f32, w: f32| rect(x, r.y - 0.5, w + 2.0, r.h);
                if !gone.is_empty() {
                    p.text(gone, at(x, w), style(SIZE, 700, rgb(0x1c1c1f).alpha(0.35), Align::Left));
                }
                p.text(left, at(x + w, all - w), style(SIZE, 700, rgb(0x1c1c1f), Align::Left));
            }
        })
    }
}

impl App {
    pub fn toggle_letters(&mut self) {
        if self.letters.is_some() {
            return self.end_letters();
        }
        if self.run.hands_off || self.snap.is_some() || self.mission.is_some() || self.cleaning.is_some() || self.ring.is_some() || self.sketch_on() {
            return;
        }
        self.end_bar();
        self.close(false);
        self.hide_tip();
        let h = wins::foreground();
        if h != 0 {
            reader::spots(h, self.link.post(Msg::Spots));
        }
    }
    /// What can be clicked is known.
    pub fn spotted(&mut self, s: Spots) {
        if wins::foreground() != s.window || self.letters.is_some() {
            return;
        }
        if s.all.is_empty() {
            return self.say(tr("Nothing to click here"), tr("This program does not say what is in its window"));
        }
        let n = s.all.len();
        let Ok(mut l) = Letters::new(self, s) else { return };
        if l.paint().is_err() {
            return win::destroy(l.win);
        }
        let now = Instant::now();
        let all = rect(0.0, 0.0, l.size.0 * l.scale, l.size.1 * l.scale);
        let _ = l.pic.go(now, all, None);
        let _ = l.pic.fade(now, 1.0, self.motion.follow());
        l.stage.commit();
        win::visible(l.win, true);
        win::raise(l.win);
        self.letters = Some(l);
        if !self.deaf() {
            keys::take(STAYS);
        }
        seek::NEXT.store(true, Relaxed);
        self.after(Tick::Letters, 250);
        crate::uia::announce(self, &tr("{} things to click").replace("{}", &n.to_string()));
    }
    /// Still wanted? Another window has other things in it.
    pub fn letters_tick(&mut self) {
        let Some(l) = &self.letters else { return };
        if Instant::now() > l.until || wins::foreground() != l.of {
            self.end_letters();
        } else {
            self.after(Tick::Letters, 250);
        }
    }
    pub fn letters_key(&mut self, vk: u16, shift: bool) {
        let Some(l) = &mut self.letters else { return };
        // Keys have their letters of ours in every language.
        let c = Some(vk as u8 as char).filter(|c| vk < 128 && letters::is_key(*c));
        match (VIRTUAL_KEY(vk), c) {
            (VK_BACK, _) => _ = l.typed.pop(),
            (_, Some(c)) => {
                let now = format!("{}{c}", l.typed);
                if let Some(n) = l.all.iter().find(|x| x.2 == now).map(|x| x.0) {
                    self.end_letters();
                    self.passing_click();
                    return reader::press(n, shift);
                }
                if l.all.iter().any(|x| x.2.starts_with(&now)) {
                    l.typed = now;
                }
            }
            _ => return self.end_letters(),
        }
        let _ = l.paint();
        l.stage.commit();
    }
    /// What we click for the user did not come from the mouse.
    fn passing_click(&mut self) {
        seek::NEXT.store(false, Relaxed);
    }
    pub fn end_letters(&mut self) {
        if let Some(l) = self.letters.take() {
            self.cancel(Tick::Letters);
            keys::take(0);
            let w = l.win;
            win::visible(w, false);
            drop(l);
            win::destroy(w);
        }
    }
}

//! A picture of something longer than the screen: turn the wheel, look, turn it again, until nothing new comes.
use crate::image::Pixels;
use crate::{snap, util, wheel, Post};
use rancor_core::stitch::{Roll, Step};
use rancor_core::Rect;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// One step of an ordinary wheel.
const NOTCH: i32 = 120;
/// No picture gets higher than this, nor needs more memory.
const HIGHEST: usize = 20_000;
const LARGEST: usize = 90 << 20;
/// Whoever moves the mouse this far wants it to end.
const NUDGE: i32 = 24;

pub enum Seen {
    /// It is so high now, and this is its lower end, made smaller.
    Grew(usize, Pixels),
    /// That was all of it.
    Done(Option<Pixels>),
}
/// It ends early when this is dropped. What there is by then is kept.
pub struct Rolling(Arc<AtomicBool>);
impl Drop for Rolling {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// Take what is in this box of the desktop, and what comes from below. `small`: how wide its small picture is to be, and
/// how much of its end it shows.
pub fn start(r: Rect, small: (u32, u32), post: Post<Seen>) -> Rolling {
    let end = Arc::new(AtomicBool::new(false));
    let stop = end.clone();
    util::thread("roll", move || {
        let was = util::cursor();
        let at = ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
        util::point(at);
        let over = || {
            let (x, y) = util::cursor();
            stop.load(Relaxed) || (x - at.0).abs().max((y - at.1).abs()) > NUDGE || unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0
        };
        let p = take(r, small, &over, &post);
        // Back to where it was, unless somebody has it in hand.
        if util::cursor() == at {
            util::point(was);
        }
        post(Seen::Done(p));
    });
    Rolling(end)
}
fn take(r: Rect, small: (u32, u32), over: &dyn Fn() -> bool, post: &Post<Seen>) -> Option<Pixels> {
    // What was over it goes away first, and what the pointer lies on lights up.
    std::thread::sleep(Duration::from_millis(220));
    let first = snap::screen(r)?;
    let (w, h) = (first.w as usize, first.h as usize);
    let most = HIGHEST.min(LARGEST / (w * 4)).max(h);
    let mut before = first.bgra.clone();
    let mut roll = Roll::new(first.bgra, w, h);
    let grew = |roll: &Roll| post(Seen::Grew(roll.height(), end_of(roll, small)));
    grew(&roll);
    // How many steps at a time, how large each of them is, and how often nothing came.
    let (mut n, mut most_n, mut notch, mut still) = (1, 12, NOTCH, 0);
    while roll.height() < most && !over() {
        wheel::turn(-n * notch);
        let now = settled(r, &before, over)?;
        match roll.add(&now) {
            Step::More(rows) => {
                still = 0;
                // More than half of it at a time, so that the rest shows where it belongs.
                let each = (rows as i32 / n).max(1);
                n = (h as i32 * 11 / 20 / each).clamp(1, most_n);
                before = now;
                grew(&roll);
            }
            Step::Still => {
                still += 1;
                before = now;
                if still == 2 {
                    break;
                }
            }
            Step::Lost if n > 1 || notch > 40 => {
                // Too far. Back, and then less of it.
                wheel::turn(n * notch);
                before = settled(r, &now, over)?;
                most_n = (n / 2).max(1);
                (n, notch) = if n > 1 { (most_n, notch) } else { (1, notch / 3) };
            }
            Step::Lost => break,
        }
    }
    let (px, high) = roll.done();
    Some(Pixels { w: w as u32, h: high as u32, bgra: px })
}
/// Wait until it has moved and stands still again.
fn settled(r: Rect, before: &[u8], over: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    let since = Instant::now();
    let (mut last, mut moved) = (vec![], false);
    loop {
        std::thread::sleep(Duration::from_millis(36));
        let now = snap::screen(r)?.bgra;
        moved |= now != before;
        let t = since.elapsed();
        // Programs that scroll smoothly need a moment to begin.
        let rests = now == last && (moved || t > Duration::from_millis(420));
        // Something in it moves by itself.
        if rests || t > Duration::from_millis(1100) || over() {
            return Some(now);
        }
        last = now;
    }
}
fn end_of(roll: &Roll, (w, h): (u32, u32)) -> Pixels {
    let rows = (h as usize * roll.w / w.max(1) as usize).max(1);
    let (px, high) = roll.end(rows);
    let p = Pixels { w: roll.w as u32, h: high as u32, bgra: px };
    let k = w as f32 / roll.w as f32;
    p.shrink(w, (high as f32 * k).round() as u32)
}

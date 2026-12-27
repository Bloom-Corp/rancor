//! Our small programs: what they are called and what their pictures are.
use rancor_compose::{Align, Painter, TextStyle};
use rancor_core::color::{rgb, Color};
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    Store,
    Photos,
    Calendar,
    Clock,
    Sums,
    Text,
    Terminal,
    Player,
    Voice,
    Camera,
    Chat,
    /// The terminal that comes down from the top of the screen.
    Drop,
}
use Which::*;

impl Which {
    /// In the order of their icons in the program, which begin with the number 3.
    pub const ALL: [Which; 11] = [Store, Photos, Calendar, Clock, Sums, Text, Terminal, Player, Voice, Camera, Chat];
    pub fn id(self) -> &'static str {
        match self {
            Store => "store",
            Photos => "photos",
            Calendar => "calendar",
            Clock => "clock",
            Sums => "calculator",
            Text => "text",
            Terminal => "terminal",
            Player => "player",
            Voice => "voice",
            Camera => "camera",
            Chat => "assistant",
            Drop => "drop",
        }
    }
    pub fn from(id: &str) -> Option<Which> {
        Self::ALL.into_iter().chain([Drop]).find(|w| w.id() == id)
    }
    /// What Windows knows it by.
    pub fn app_id(self) -> &'static str {
        match self {
            Store => "Rancor.Store",
            Photos => "Rancor.Photos",
            Calendar => "Rancor.Calendar",
            Clock => "Rancor.Clock",
            Sums => "Rancor.Calculator",
            Text => "Rancor.Text",
            Terminal | Drop => "Rancor.Terminal",
            Player => "Rancor.Player",
            Voice => "Rancor.Voice",
            Camera => "Rancor.Camera",
            Chat => "Rancor.Assistant",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Store => tr("App centre"),
            Photos => tr("Photos"),
            Calendar => tr("Calendar"),
            Clock => tr("Clock"),
            Sums => tr("Calculator"),
            Text => tr("Text"),
            Terminal | Drop => tr("Terminal"),
            Player => tr("Player"),
            Voice => tr("Voice memos"),
            Camera => tr("Camera"),
            Chat => tr("Assistant"),
        }
    }
    /// What it is for, in a few words.
    pub fn about(self) -> &'static str {
        match self {
            Store => tr("Find, install, update and remove apps"),
            Photos => tr("Your pictures by day and place"),
            Calendar => tr("Your days, weeks and months"),
            Clock => tr("Alarms, timers, a stopwatch and the time elsewhere"),
            Sums => tr("Sums, units and what you worked out before"),
            Text => tr("Text, Markdown and code"),
            Terminal | Drop => tr("A command line with tabs"),
            Player => tr("Music and films from your folders"),
            Voice => tr("Record what you hear and say"),
            Camera => tr("Take pictures and films"),
            Chat => tr("Ask something, or let it do something for you"),
        }
    }
    /// The number of its icon in the program, counted from 0.
    pub fn index(self) -> i32 {
        2 + Self::ALL.iter().position(|w| *w == self || self == Drop && *w == Terminal).unwrap() as i32
    }

    /// Its picture, filling the whole square.
    pub fn draw(self, p: &Painter, a: Rect) {
        let k = a.w;
        let at = |x: f32, y: f32| (a.x + k * x, a.y + k * y);
        let part = |x: f32, y: f32, w: f32, h: f32| rect(a.x + k * x, a.y + k * y, k * w, k * h);
        let round = k * rancor_platform::tile::ROUND;
        let white = |v: f32| Color::WHITE.alpha(v);
        let tile = |stops: &[(f32, u32)]| {
            let v: Vec<(f32, Color)> = stops.iter().map(|(at, c)| (*at, rgb(*c))).collect();
            p.fill_gradient(a, round, &v, false);
        };
        let line = |v: &[(f32, f32)], w: f32, c: Color| {
            let v: Vec<(f32, f32)> = v.iter().map(|q| at(q.0, q.1)).collect();
            p.pen(&v, (k * w).max(1.0), c);
        };
        let fine = k > 40.0;
        match self {
            Store => {
                tile(&[(0.0, 0x7c8cff), (0.55, 0x5b5bf0), (1.0, 0x3f34d6)]);
                // An arrow that lands in an open box.
                line(&[(0.5, 0.20), (0.5, 0.545)], 0.085, white(1.0));
                line(&[(0.355, 0.415), (0.5, 0.56), (0.645, 0.415)], 0.085, white(1.0));
                line(&[(0.245, 0.585), (0.245, 0.70), (0.30, 0.755), (0.70, 0.755), (0.755, 0.70), (0.755, 0.585)], 0.085, white(0.86));
            }
            Photos => {
                tile(&[(0.0, 0x5cc8ff), (0.6, 0xa9e2ff), (1.0, 0xffe3b8)]);
                p.circle(a.x + k * 0.70, a.y + k * 0.30, k * 0.105, rgb(0xfff6d8));
                let hill = |v: &[(f32, f32)], c: u32, d: u32| {
                    let v: Vec<(f32, f32)> = v.iter().map(|q| at(q.0, q.1)).collect();
                    p.shape(&v, k * 0.05, &[(0.0, rgb(c)), (1.0, rgb(d))], (0.0, rgb(c)));
                };
                hill(&[(0.40, 0.88), (0.69, 0.47), (0.93, 0.88)], 0x6aa9d8, 0x4b86c2);
                hill(&[(0.07, 0.88), (0.37, 0.36), (0.72, 0.88)], 0x2f7fb8, 0x1d5f9a);
                if fine {
                    hill(&[(0.295, 0.49), (0.37, 0.36), (0.455, 0.49), (0.40, 0.46), (0.365, 0.52), (0.335, 0.465)], 0xffffff, 0xe6f3fb);
                }
            }
            Calendar => {
                tile(&[(0.0, 0xffffff), (1.0, 0xeceef2)]);
                let n = rancor_core::date::Date::from_days(rancor_platform::util::local_now().div_euclid(86400));
                let day = n.d.to_string();
                let t = |size: f32, weight, color| TextStyle { size: k * size, weight, align: Align::Center, color, wrap: false };
                if k > 28.0 {
                    p.text(&rancor_core::i18n::month_short(n.m).to_uppercase(), part(0.0, 0.10, 1.0, 0.24), t(0.155, 700, rgb(0xf0483e)));
                    p.text(&day, part(0.0, 0.29, 1.0, 0.60), t(0.50, 400, rgb(0x1d1d22)));
                } else {
                    p.fill(part(0.16, 0.16, 0.68, 0.11), k * 0.04, rgb(0xf0483e));
                    p.text(&day, part(0.0, 0.26, 1.0, 0.68), t(0.60, 600, rgb(0x1d1d22)));
                }
            }
            Clock => {
                tile(&[(0.0, 0x3a3a40), (1.0, 0x141417)]);
                let (x, y) = at(0.5, 0.5);
                p.circle(x, y, k * 0.36, rgb(0xfafafc));
                if fine {
                    for i in 0..12 {
                        let (s, c) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                        let (f, t) = (if i % 3 == 0 { 0.27 } else { 0.295 }, 0.325);
                        p.line((x + s * k * f, y - c * k * f), (x + s * k * t, y - c * k * t), k * 0.016, rgb(0x8a8a92));
                    }
                }
                line(&[(0.5, 0.5), (0.375, 0.395)], 0.052, rgb(0x1b1b1f));
                line(&[(0.5, 0.5), (0.665, 0.355)], 0.044, rgb(0x1b1b1f));
                line(&[(0.5, 0.5), (0.545, 0.745)], 0.02, rgb(0xff8a1f));
                p.circle(x, y, k * 0.032, rgb(0xff8a1f));
            }
            Sums => {
                tile(&[(0.0, 0x55555c), (1.0, 0x2c2c31)]);
                p.fill(part(0.17, 0.15, 0.66, 0.19), k * 0.05, rgb(0xd9efe0));
                for r in 0..3 {
                    for c in 0..4 {
                        let (x, y) = at(0.235 + c as f32 * 0.177, 0.475 + r as f32 * 0.16);
                        p.circle(x, y, k * 0.063, if c == 3 { rgb(0xff9f1c) } else { rgb(0xededf0) });
                    }
                }
            }
            Text => {
                tile(&[(0.0, 0xffffff), (1.0, 0xe9edf4)]);
                let l = |y: f32, w: f32, c: u32| p.fill(part(0.20, y, w, 0.052), k * 0.026, rgb(c));
                l(0.235, 0.34, 0x2f6fed);
                l(0.365, 0.60, 0xb9c1cf);
                l(0.475, 0.52, 0xb9c1cf);
                l(0.585, 0.30, 0xb9c1cf);
                // The pencil that has just written it.
                line(&[(0.555, 0.785), (0.80, 0.54)], 0.115, rgb(0xffb020));
                line(&[(0.745, 0.595), (0.80, 0.54)], 0.115, rgb(0xf2766b));
                let tip = [at(0.475, 0.865), at(0.515, 0.745), at(0.595, 0.825)];
                p.shape(&tip, k * 0.012, &[(0.0, rgb(0x5b4636)), (1.0, rgb(0x3b2c21))], (0.0, rgb(0x3b2c21)));
            }
            Terminal | Drop => {
                tile(&[(0.0, 0x2b2f3a), (1.0, 0x0d0f14)]);
                line(&[(0.235, 0.335), (0.40, 0.485), (0.235, 0.635)], 0.075, rgb(0x5ef2a0));
                line(&[(0.485, 0.665), (0.74, 0.665)], 0.075, white(0.92));
            }
            Player => {
                tile(&[(0.0, 0xff7ab2), (0.5, 0xf0407e), (1.0, 0xb81d6a)]);
                p.shape(&[at(0.355, 0.255), at(0.355, 0.745), at(0.775, 0.5)], k * 0.075, &[(0.0, white(1.0)), (1.0, rgb(0xffe1ee))], (0.0, white(1.0)));
            }
            Voice => {
                tile(&[(0.0, 0x33343c), (1.0, 0x121317)]);
                for (i, h) in [0.10f32, 0.24, 0.42, 0.62, 0.34, 0.52, 0.22, 0.10].into_iter().enumerate() {
                    let x = 0.185 + i as f32 * 0.09;
                    line(&[(x, 0.5 - h / 2.0), (x, 0.5 + h / 2.0)], 0.044, if i == 3 { rgb(0xff4b45) } else { white(0.93) });
                }
            }
            Camera => {
                tile(&[(0.0, 0xf4f5f7), (1.0, 0xc9ccd3)]);
                p.fill(part(0.34, 0.225, 0.32, 0.16), k * 0.05, rgb(0x33353c));
                p.fill(part(0.155, 0.31, 0.69, 0.45), k * 0.10, rgb(0x33353c));
                let (x, y) = at(0.5, 0.535);
                p.circle(x, y, k * 0.165, rgb(0xdfe2e8));
                p.circle(x, y, k * 0.128, rgb(0x16202e));
                p.circle(x, y, k * 0.082, rgb(0x2a6fb5));
                p.circle(x - k * 0.035, y - k * 0.037, k * 0.027, white(0.85));
                p.circle(a.x + k * 0.745, a.y + k * 0.405, k * 0.024, rgb(0xffb020));
            }
            Chat => {
                tile(&[(0.0, 0xffb36b), (0.5, 0xf2688c), (1.0, 0x7d4ff0)]);
                // Something said, and done.
                p.shape(&[at(0.27, 0.62), at(0.50, 0.70), at(0.255, 0.855)], k * 0.02, &[(0.0, white(1.0)), (1.0, white(1.0))], (0.0, white(1.0)));
                p.fill(part(0.165, 0.20, 0.67, 0.52), k * 0.17, white(1.0));
                line(&[(0.355, 0.465), (0.465, 0.575), (0.655, 0.355)], 0.082, rgb(0x9a52d8));
            }
        }
        if fine {
            let light = matches!(self, Calendar | Text | Camera);
            p.stroke_gradient(a.inset(0.5, 0.5), round, (k * 0.006).max(1.0), &[(0.0, white(0.7)), (0.4, white(0.1)), (1.0, white(0.22))], true);
            if light {
                p.stroke(a.inset(0.5, 0.5), round, (k * 0.004).max(0.75), Color::BLACK.alpha(0.10));
            }
        }
    }
}

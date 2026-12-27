//! Profiles: the whole computer ready for something. `rancor_core::profile` knows what changes and what goes back; here it
//! is done, all at once, and only where something is different.
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::ring::{tr_name, Undo};
use crate::state::*;
use crate::ui::g;
use crate::views::topic;
use rancor_core::date::{minutes, Date};
use rancor_core::i18n::tr;
use rancor_core::profile::{change, Facts, For, Power, Things, Worn};
use rancor_core::store;
use rancor_platform::power::{self, Mode};
use rancor_platform::system::Do;
use rancor_platform::wallpaper::{self, Picture};
use rancor_platform::{apps, dress, system, util};

pub fn glyph(k: For) -> char {
    match k {
        For::Work => '\u{E821}',
        For::Gaming => '\u{E7FC}',
        For::Dev => g::CODE,
        For::Hybrid => '\u{E9E9}',
    }
}
fn power_now() -> Power {
    match power::mode() {
        Some(Mode::Efficiency) => Power::Efficiency,
        Some(Mode::Balanced) => Power::Balanced,
        Some(Mode::Performance) => Power::Performance,
        None => Power::Same,
    }
}
fn set_power(p: Power) {
    let m = match p {
        Power::Same => return,
        Power::Efficiency => Mode::Efficiency,
        Power::Balanced => Mode::Balanced,
        Power::Performance => Mode::Performance,
    };
    if power::mode().is_some_and(|now| now != m) {
        power::set_mode(m);
    }
}
/// The part of it that Windows knows. Takes a moment.
fn outside(x: i32, y: i32) -> Things {
    let wallpaper = match wallpaper::current(x, y) {
        Picture::File(p) => p,
        _ => String::new(),
    };
    Things { dark: system::dark_now(), wallpaper, pointer: dress::pointers().1, sounds: dress::sounds().1, power: power_now(), ..Default::default() }
}

/// Which profile is wanted, and who wants it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub name: Option<String>,
    /// Nobody asked: a game began, or the clock says so.
    pub alone: bool,
    /// It is being taken back, which needs no way back itself.
    pub back: bool,
    /// It is on already, and somebody changed what it is: nobody has to be told, and nothing opens.
    pub still: bool,
}
impl Wish {
    pub fn new(name: Option<String>) -> Wish {
        Wish { name, alone: false, back: false, still: false }
    }
}

impl App {
    pub fn load_profile(&mut self) {
        self.worn = store::load::<Option<Worn>>(&file("profile.json"));
        if self.worn.is_some() {
            self.after(Tick::Replay, 1500);
        }
        let Some(w) = &self.worn else { return };
        self.st.profile = self.st.cfg.profiles.named(&w.name).map(|p| (p.kind, p.name.clone()));
        if self.run.trial || self.run.hands_off {
            return;
        }
        // These two were given back when we left.
        let p = w.put.power;
        if p != w.was.power {
            util::thread("power", move || set_power(p));
        }
        if w.put.awake && !w.was.awake {
            self.st.awake = Some(i64::MAX);
            power::stay(true);
        }
    }
    /// We are leaving: nothing goes on that nobody sees any more.
    pub fn rest_profile(&self) {
        if let Some(w) = self.worn.as_ref().filter(|w| !self.run.trial && !self.run.hands_off && w.put.power != w.was.power) {
            if power_now() == w.put.power {
                set_power(w.was.power);
            }
        }
    }
    /// Put this one on; if it is on, take it off.
    pub fn toggle_profile(&mut self, name: String) {
        let on = self.worn.as_ref().is_some_and(|w| w.name == name);
        self.want_profile(Wish::new((!on).then_some(name)));
    }
    pub fn want_profile(&mut self, w: Wish) {
        if self.run.hands_off || w.name.as_ref().is_some_and(|n| self.st.cfg.profiles.named(n).is_none()) {
            return;
        }
        let link = self.link.clone();
        let (x, y) = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        util::thread("profile", move || link.send(Msg::Outside(Box::new(outside(x, y)), w)));
    }
    /// Now it is known how everything is.
    pub fn wear_profile(&mut self, mut now: Things, wish: Wish) {
        let cfg = &self.st.cfg;
        now.read(cfg);
        now.awake = self.st.awake.is_some();
        let to = wish.name.as_ref().and_then(|n| cfg.profiles.named(n)).cloned();
        if to.is_none() && self.worn.is_none() {
            return;
        }
        let was = self.worn.as_ref().map(|w| w.name.clone());
        let (t, worn) = change(&now, self.worn.as_ref(), to.as_ref(), &cfg.themes.kept, wish.alone);
        // What nobody can set on this computer has not been set.
        let _ = store::save(&file("profile.json"), &worn);
        self.worn = worn;
        self.st.profile = to.as_ref().map(|p| (p.kind, p.name.clone()));
        let next = t.clone();
        self.set(move |c| next.write(c));
        self.later(Tick::Replay, 300);
        if t.awake != now.awake {
            self.st.awake = t.awake.then_some(i64::MAX);
            self.cancel(Tick::Awake);
            power::stay(t.awake);
        }
        self.dirty = topic::ALL;
        if !self.run.trial {
            self.st.sys.dark_apps = t.dark;
            let link = self.link.clone();
            util::thread("profile", move || {
                if t.wallpaper != now.wallpaper && std::path::Path::new(&t.wallpaper).is_file() {
                    wallpaper::set(&t.wallpaper);
                }
                if t.pointer != now.pointer {
                    dress::set_pointers(&t.pointer);
                }
                if t.sounds != now.sounds {
                    dress::set_sounds(&t.sounds);
                }
                if t.power != now.power {
                    set_power(t.power);
                }
                if t.dark != now.dark {
                    crate::jobs::system(&link, Some(Do::Dark(t.dark)));
                }
            });
        }
        if wish.still {
            return;
        }
        if let Some(p) = to.as_ref().filter(|_| !(wish.back || wish.alone && self.game)) {
            self.open_for(p.open.clone(), &p.layout);
        }
        let p = to.or_else(|| was.as_ref().and_then(|n| self.st.cfg.profiles.named(n)).cloned());
        let Some(p) = p else { return };
        let on = wish.name.is_some();
        self.undo = (!wish.back).then_some(Undo::Profile(was));
        let name = tr_name(&p.name).to_string();
        crate::uia::announce(self, &format!("{name}: {}", if on { tr("On") } else { tr("Off") }));
        self.flash(Flash::Worn(glyph(p.kind), name, on), if wish.back { 1800 } else { 10_000 });
    }
    /// Open once more all that belongs to the one that is on.
    pub fn open_together(&mut self) {
        let Some(p) = self.worn.as_ref().and_then(|w| self.st.cfg.profiles.named(&w.name)).cloned() else { return };
        self.close(false);
        self.open_for(p.open, &p.layout);
    }
    /// Its folders with code, for the panel; git is asked less often than Windows.
    pub fn look_at_code(&mut self) {
        if self.run.hands_off || !self.codes() {
            self.peeks = 0;
            return;
        }
        let folders = self.code_folders();
        let old = (!self.peeks.is_multiple_of(4)).then(|| self.st.dev.repos.clone());
        self.peeks = self.peeks.wrapping_add(1);
        crate::jobs::dev(&self.link, folders, old);
        self.after(Tick::Dev, 3000);
    }
    /// Is the panel open that shows them?
    pub fn codes(&self) -> bool {
        self.panel() == Some(&What::Profile) && self.st.profile.as_ref().is_some_and(|p| p.0 == For::Dev)
    }
    pub fn code_folders(&self) -> Vec<String> {
        let p = self.st.profile.as_ref().and_then(|p| self.st.cfg.profiles.named(&p.1));
        p.map_or(vec![], |p| p.open.iter().filter(|f| std::path::Path::new(f).is_dir()).cloned().collect())
    }
    /// How the profile in the settings is called from now on, everywhere.
    pub fn name_profile(&mut self, to: String) {
        let n = self.st.editing;
        let Some(was) = self.st.cfg.profiles.all.get(n).map(|p| p.name.clone()) else { return };
        let to = to.trim().chars().take(24).collect::<String>();
        if to.is_empty() || to == was || self.st.cfg.profiles.named(&to).is_some() {
            return;
        }
        if let Some(w) = self.worn.as_mut().filter(|w| w.name == was) {
            w.name.clone_from(&to);
            let _ = store::save(&file("profile.json"), &self.worn);
        }
        for p in [&mut self.fitting, &mut self.by_hand].into_iter().flatten().chain(self.st.profile.as_mut().map(|p| &mut p.1)) {
            if *p == was {
                p.clone_from(&to);
            }
        }
        self.set(move |c| {
            let a = &mut c.profiles.auto;
            for x in [&mut a.game, &mut a.screen, &mut a.wifi, &mut a.hours, &mut c.profiles.all[n].name] {
                if *x == was {
                    x.clone_from(&to);
                }
            }
        });
    }
    /// What people usually need for it, out of what is here. The user sees it in the settings and can change it.
    pub fn suit_profile(&mut self, n: usize) {
        let Some(k) = self.st.cfg.profiles.all.get(n).map(|p| p.kind) else { return };
        let all: Vec<(String, String)> = self.st.apps.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
        let (dock, may) = rancor_core::profile::suggest(k, &all);
        self.set(move |c| {
            let p = &mut c.profiles.all[n];
            if !dock.is_empty() {
                p.pins = Some(dock);
            }
            if !may.is_empty() {
                p.may = may;
            }
        });
    }
    /// Apps, files, folders and pages that belong to it, except those that are open already.
    fn open_for(&mut self, all: Vec<String>, layout: &str) {
        for t in all {
            if self.st.apps.iter().any(|a| a.id == t) {
                if self.st.tasks.iter().any(|k| k.id == t && !k.windows.is_empty()) {
                    continue;
                }
                self.starts(&t);
                util::thread("launch", move || _ = apps::launch(&t, false));
            } else if std::path::Path::new(&t).is_dir() {
                self.act(Act::Url(t), self.keyboard());
            } else {
                util::thread("open", move || _ = util::open(&t));
            }
        }
        if let Some(n) = self.st.layouts.iter().position(|l| !layout.is_empty() && l.name == layout) {
            self.lay_out(n);
        }
    }

    /// A game, a place, a second screen or the time may ask for one. Only when that changes: whoever takes it off keeps it off.
    pub fn auto_profile(&mut self) {
        let p = &self.st.cfg.profiles;
        if self.run.trial || self.run.hands_off || !p.on || !p.auto.any() && self.fitting.is_none() {
            return;
        }
        // Not in the middle of a film, whichever way round.
        if self.st.film.is_some() || !self.covered.is_empty() && !self.game {
            return;
        }
        let day = Date::of(self.st.now).weekday();
        let net = &self.st.net;
        let f = Facts {
            game: self.game,
            screens: self.st.beams.max(self.screens.len()),
            wifi: if net.wireless { net.name.clone() } else { String::new() },
            weekday: day as u8,
            minute: minutes(self.st.now) as u16,
        };
        let want = p.auto.wants(&f).map(String::from);
        if want == self.fitting {
            return;
        }
        let was = std::mem::replace(&mut self.fitting, want.clone());
        let now = self.worn.as_ref().map(|w| (w.name.clone(), w.alone));
        match want {
            Some(n) if now.as_ref().is_some_and(|w| w.0 == n) => {}
            Some(n) => {
                self.by_hand = now.filter(|w| !w.1).map(|w| w.0).or(self.by_hand.take());
                self.want_profile(Wish { alone: true, ..Wish::new(Some(n)) });
            }
            // Only what came by itself goes by itself.
            None if now.is_some_and(|w| w.1 && Some(w.0) == was) => {
                let name = self.by_hand.take();
                self.want_profile(Wish { alone: name.is_none(), ..Wish::new(name) });
            }
            None => self.by_hand = None,
        }
    }
}

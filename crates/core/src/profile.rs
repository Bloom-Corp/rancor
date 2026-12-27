//! Profiles: the whole computer ready for something, with one key. What a profile changes is noted before, and goes
//! back to how it was when the profile is left, unless somebody changed it by hand in between.
use crate::config::{Config, Dress, Glass, Island, Size, Theme};
use serde::{Deserialize, Serialize};

/// What it is for. This decides about its sign, and about what its panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum For {
    Work,
    Gaming,
    Dev,
    #[default]
    Hybrid,
}
impl For {
    pub const ALL: [For; 4] = [For::Work, For::Gaming, For::Dev, For::Hybrid];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Power {
    /// Whatever it is.
    #[default]
    Same,
    Efficiency,
    Balanced,
    Performance,
}
impl Power {
    pub const ALL: [Power; 4] = [Power::Same, Power::Efficiency, Power::Balanced, Power::Performance];
}
/// Who may interrupt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Voices {
    #[default]
    Same,
    /// Only those in the list.
    Some,
    Nobody,
}
impl Voices {
    pub const ALL: [Voices; 3] = [Voices::Same, Voices::Some, Voices::Nobody];
}

/// What is empty or `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub kind: For,
    /// The name of a kept theme.
    pub dress: String,
    /// The name of a kept arrangement of windows.
    pub layout: String,
    /// What is in the dock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pins: Option<Vec<String>>,
    /// What is in the bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<Island>>,
    pub voices: Voices,
    pub may: Vec<String>,
    pub power: Power,
    pub awake: bool,
    /// The Windows key does nothing.
    pub no_win: bool,
    pub dim: bool,
    /// The last half minute of the screen stays in memory, to be kept if it was good.
    pub replay: bool,
    /// The board is the one everybody has, instead of one for this profile.
    pub shared_board: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass: Option<Glass>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// Apps, files, folders and pages that open with it.
    pub open: Vec<String>,
}

/// When one is put on without being asked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Auto {
    /// While a game runs.
    pub game: String,
    /// While a second screen is connected.
    pub screen: String,
    /// In this Wi-Fi.
    pub wifi: String,
    pub wifi_name: String,
    /// On working days, between these minutes.
    pub hours: String,
    pub from: u16,
    pub to: u16,
}
/// What is known about the outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub game: bool,
    pub screens: usize,
    pub wifi: String,
    /// Monday is 0.
    pub weekday: u8,
    pub minute: u16,
}
impl Auto {
    /// The one that is wanted now. A game comes first, then the place, then the time.
    pub fn wants(&self, f: &Facts) -> Option<&str> {
        let hours = f.weekday < 5 && if self.from <= self.to { (self.from..self.to).contains(&f.minute) } else { f.minute >= self.from || f.minute < self.to };
        let all = [(&self.game, f.game), (&self.wifi, !self.wifi_name.is_empty() && self.wifi_name == f.wifi), (&self.screen, f.screens > 1), (&self.hours, hours)];
        all.into_iter().find(|(name, on)| *on && !name.is_empty()).map(|a| a.0.as_str())
    }
    pub fn any(&self) -> bool {
        [&self.game, &self.wifi, &self.screen, &self.hours].iter().any(|n| !n.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    /// Win+F1 to F4, and the name in the bar.
    pub on: bool,
    pub all: Vec<Profile>,
    pub auto: Auto,
}
impl Default for Profiles {
    fn default() -> Self {
        let p = |name: &str, kind| Profile { name: name.into(), kind, ..Default::default() };
        let all = vec![
            Profile { voices: Voices::Some, dim: true, ..p("Work", For::Work) },
            Profile { voices: Voices::Nobody, power: Power::Performance, awake: true, no_win: true, ..p("Gaming", For::Gaming) },
            Profile { ..p("Dev", For::Dev) },
            p("Hybrid", For::Hybrid),
        ];
        Self { on: true, all, auto: Auto { from: 9 * 60, to: 17 * 60, ..Default::default() } }
    }
}
/// More than this nobody finds again.
pub const MOST: usize = 8;
impl Profiles {
    pub fn repair(&mut self) {
        let mut names = std::collections::HashSet::new();
        self.all.retain(|p| !p.name.trim().is_empty() && names.insert(p.name.clone()));
        self.all.truncate(MOST);
        for n in [&mut self.auto.game, &mut self.auto.wifi, &mut self.auto.screen, &mut self.auto.hours] {
            if !names.contains(n) {
                n.clear();
            }
        }
        self.auto.from = self.auto.from.min(24 * 60 - 1);
        self.auto.to = self.auto.to.min(24 * 60 - 1);
    }
    pub fn named(&self, name: &str) -> Option<&Profile> {
        self.all.iter().find(|p| p.name == name)
    }
}

macro_rules! things {
    ($($(#[$m:meta])* $f:ident: $t:ty),+ $(,)?) => {
        /// Everything a profile can change, as it is now.
        #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct Things { $($(#[$m])* pub $f: $t),+ }
        impl Things {
            /// What the profile changed goes back to how it was, except what somebody has changed since.
            pub fn without(&self, worn: &Worn) -> Things {
                Things { $($f: if self.$f == worn.put.$f { worn.was.$f.clone() } else { self.$f.clone() }),+ }
            }
            /// What the profile holds stays as it is; the rest becomes what `base` says.
            fn over(&self, worn: &Worn, base: &Things) -> Things {
                Things { $($f: if self.$f == worn.put.$f && worn.put.$f != worn.was.$f { self.$f.clone() } else { base.$f.clone() }),+ }
            }
        }
    };
}
things! {
    theme: Theme,
    accent: String,
    /// A film on the desktop.
    live: String,
    dark: bool,
    wallpaper: String,
    pointer: String,
    sounds: String,
    pins: Option<Vec<String>>,
    order: Vec<Island>,
    quiet: bool,
    may: Vec<String>,
    power: Power,
    awake: bool,
    no_win: bool,
    dim: bool,
    glass: Glass,
    size: Size,
}
/// How it was before a profile, and what that made of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Worn {
    pub name: String,
    pub was: Things,
    pub put: Things,
    /// Nobody asked for it.
    pub alone: bool,
}

impl Worn {
    /// The settings as they are without the profile.
    pub fn under(&self, c: &Config) -> Config {
        let (mut t, mut c) = (Things::default(), c.clone());
        t.read(&c);
        t.without(self).write(&mut c);
        c
    }
    /// Those settings have changed: how they are now with the profile, and how they will be after it.
    pub fn again(&mut self, now: &Config, mut base: Config) -> Config {
        let (mut t, mut b) = (Things::default(), Things::default());
        t.read(now);
        b.read(&base);
        let was = base.clone();
        t.over(self, &b).write(&mut base);
        self.was.read(&was);
        base
    }
}

impl Things {
    /// Those that are in our own settings.
    pub fn read(&mut self, c: &Config) {
        self.theme = c.look.theme;
        self.accent.clone_from(&c.look.accent);
        self.live.clone_from(&c.desktop.live);
        self.pins.clone_from(&c.bar.pins);
        self.order.clone_from(&c.bar.order);
        self.quiet = c.alerts.do_not_disturb;
        self.may.clone_from(&c.alerts.only);
        self.no_win = c.keys.no_win;
        self.dim = c.tiles.dim;
        self.glass = c.look.glass;
        self.size = c.general.size;
    }
    pub fn write(&self, c: &mut Config) {
        c.look.theme = self.theme;
        c.look.accent.clone_from(&self.accent);
        c.desktop.live.clone_from(&self.live);
        c.bar.pins.clone_from(&self.pins);
        c.bar.order.clone_from(&self.order);
        c.alerts.do_not_disturb = self.quiet;
        c.alerts.only.clone_from(&self.may);
        c.keys.no_win = self.no_win;
        c.tiles.dim = self.dim;
        c.look.glass = self.glass;
        c.general.size = self.size;
    }
    /// How it is with that profile on.
    pub fn with(&self, p: &Profile, kept: &[Dress]) -> Things {
        let mut t = self.clone();
        if let Some(d) = kept.iter().find(|d| !p.dress.is_empty() && d.name == p.dress) {
            if t.theme != Theme::Auto {
                t.theme = if d.dark { Theme::Dark } else { Theme::Light };
            }
            t.dark = d.dark;
            if !d.wallpaper.is_empty() {
                t.live.clear();
            }
            for (to, from) in [(&mut t.accent, &d.accent), (&mut t.wallpaper, &d.wallpaper), (&mut t.pointer, &d.pointer), (&mut t.sounds, &d.sounds)] {
                if !from.is_empty() {
                    to.clone_from(from);
                }
            }
        }
        if p.pins.is_some() {
            t.pins.clone_from(&p.pins);
        }
        if let Some(o) = &p.order {
            t.order.clone_from(o);
        }
        match p.voices {
            Voices::Same => {}
            // A list with nobody in it would be silence, which is something else.
            Voices::Some if p.may.is_empty() => {}
            Voices::Some => (t.quiet, t.may) = (false, p.may.clone()),
            Voices::Nobody => t.quiet = true,
        }
        if p.power != Power::Same {
            t.power = p.power;
        }
        t.awake |= p.awake;
        t.no_win |= p.no_win;
        t.dim |= p.dim;
        t.glass = p.glass.unwrap_or(t.glass);
        t.size = p.size.unwrap_or(t.size);
        t
    }
}
/// From how it is now to that profile, or to none: how it has to be, and what to remember.
pub fn change(now: &Things, worn: Option<&Worn>, to: Option<&Profile>, kept: &[Dress], alone: bool) -> (Things, Option<Worn>) {
    let was = worn.map_or_else(|| now.clone(), |w| now.without(w));
    match to {
        None => (was, None),
        Some(p) => {
            let put = was.with(p, kept);
            (put.clone(), Some(Worn { name: p.name.clone(), was, put, alone }))
        }
    }
}

/// What people usually need for it, by the names of the programs.
fn known(k: For) -> (&'static [&'static str], &'static [&'static str]) {
    const PEOPLE: &[&str] = &["Microsoft Teams", "Teams", "Slack", "Outlook", "Zoom", "WhatsApp", "Telegram", "Signal", "Thunderbird", "Mail"];
    const WORK: &[&str] = &[
        "Outlook",
        "Microsoft Teams",
        "Teams",
        "Slack",
        "Zoom",
        "Word",
        "Excel",
        "PowerPoint",
        "Notion",
        "OneNote",
        "Obsidian",
        "Google Chrome",
        "Microsoft Edge",
        "Firefox",
        "Brave",
        "Arc",
        "Figma",
        "Linear",
        "Asana",
        "Thunderbird",
    ];
    const GAMING: &[&str] = &[
        "Steam",
        "Epic Games Launcher",
        "Xbox",
        "Battle.net",
        "GOG GALAXY",
        "EA",
        "EA app",
        "Ubisoft Connect",
        "Riot Client",
        "Discord",
        "Spotify",
        "OBS Studio",
        "NVIDIA App",
        "GeForce Experience",
        "Heroic Games Launcher",
        "Playnite",
    ];
    const DEV: &[&str] = &[
        "Visual Studio Code",
        "Cursor",
        "Zed",
        "Windsurf",
        "Visual Studio",
        "IntelliJ IDEA",
        "WebStorm",
        "PyCharm",
        "RustRover",
        "Android Studio",
        "Sublime Text",
        "Terminal",
        "Windows Terminal",
        "WezTerm",
        "Alacritty",
        "Docker Desktop",
        "GitHub Desktop",
        "Fork",
        "Postman",
        "Insomnia",
        "Bruno",
        "DBeaver",
        "TablePlus",
        "T3 Code",
        "Google Chrome",
        "Firefox",
        "Arc",
        "Brave",
    ];
    match k {
        For::Work => (WORK, PEOPLE),
        For::Gaming => (GAMING, &["Discord"]),
        For::Dev => (DEV, &[]),
        For::Hybrid => (&[], &[]),
    }
}
/// Which of the apps that are there belong to it, by id and name: those for the dock, and those that may interrupt.
/// The user looks at them before anything is kept.
pub fn suggest(k: For, apps: &[(String, String)]) -> (Vec<String>, Vec<String>) {
    let find = |names: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for n in names {
            let same = |a: &&(String, String)| {
                a.1.eq_ignore_ascii_case(n) || a.1.strip_suffix(" (new)").is_some_and(|x| x.eq_ignore_ascii_case(n)) || a.1.strip_suffix(" Desktop").is_some_and(|x| x.eq_ignore_ascii_case(n))
            };
            if let Some(a) = apps.iter().find(same) {
                if !v.contains(&a.0) {
                    v.push(a.0.clone());
                }
            }
        }
        v
    };
    let (dock, may) = known(k);
    (find(dock), find(may))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Things {
        let mut c = Config::default();
        c.bar.pins = Some(vec!["a".into(), "b".into()]);
        c.look.theme = Theme::Dark;
        c.look.accent = "#112233".into();
        let mut t = Things { dark: true, wallpaper: "home.jpg".into(), pointer: "Plain".into(), sounds: ".Default".into(), power: Power::Balanced, ..Default::default() };
        t.read(&c);
        t
    }
    fn kept() -> Vec<Dress> {
        vec![Dress { name: "Day".into(), dark: false, wallpaper: "day.jpg".into(), accent: String::new(), pointer: String::new(), sounds: ".None".into() }]
    }
    fn some() -> Vec<Profile> {
        let mut v = Profiles::default().all;
        v[0].dress = "Day".into();
        v[0].may = vec!["teams".into()];
        v[0].pins = Some(vec!["mail".into()]);
        v[1].glass = Some(Glass::Solid);
        v[1].size = Some(Size::Large);
        v[2].order = Some(vec![Island::Cpu, Island::Pill]);
        v
    }

    #[test]
    fn twenty_times_round_and_all_is_as_it_was() {
        let (first, all, kept) = (now(), some(), kept());
        let (mut t, mut w) = (first.clone(), None);
        for i in 0..20 {
            // From one to the next, back to the same, and out in between.
            let to = if i % 7 == 6 { None } else { Some(&all[(i * 3 + i / 4) % 4]) };
            (t, w) = change(&t, w.as_ref(), to, &kept, false);
            assert_eq!(w.as_ref().map(|w| w.name.as_str()), to.map(|p| p.name.as_str()));
            if to.is_none() {
                assert_eq!(t, first, "after {i}");
            }
        }
        assert_eq!(change(&t, w.as_ref(), None, &kept, false), (first, None));
    }
    #[test]
    fn what_was_changed_by_hand_stays() {
        let (first, all) = (now(), some());
        let (mut t, w) = change(&first, None, Some(&all[0]), &kept(), false);
        assert_eq!((t.wallpaper.as_str(), t.dark, t.theme, t.dim, t.accent.as_str()), ("day.jpg", false, Theme::Light, true, "#112233"));
        t.wallpaper = "mine.jpg".into();
        t.pins = Some(vec!["mail".into(), "c".into()]);
        let (t, _) = change(&t, w.as_ref(), None, &kept(), false);
        assert_eq!(t, Things { wallpaper: "mine.jpg".into(), pins: Some(vec!["mail".into(), "c".into()]), ..first });
    }
    #[test]
    fn only_what_is_different_changes() {
        let (first, all) = (now(), some());
        let (t, _) = change(&first, None, Some(&all[3]), &kept(), false);
        assert_eq!(t, first, "a hybrid with nothing set changes nothing");
        // A theme that is no longer kept is no theme.
        let gone = Profile { dress: "Old".into(), name: "x".into(), ..Default::default() };
        assert_eq!(first.with(&gone, &kept()), first);
        // Nobody chosen does not mean nobody.
        let empty = Profile { voices: Voices::Some, ..Default::default() };
        assert!(!first.with(&empty, &[]).quiet);
    }
    #[test]
    fn it_survives_a_restart() {
        let (_, w) = change(&now(), None, Some(&some()[1]), &kept(), true);
        let text = serde_json::to_string(&w).unwrap();
        assert_eq!(serde_json::from_str::<Option<Worn>>(&text).unwrap(), w);
        // And the settings in their file.
        let mut c = Config::default();
        c.profiles.all = some();
        assert_eq!(Config::parse(&c.text()), c);
    }
    #[test]
    fn our_settings_go_there_and_back() {
        let mut c = Config::default();
        now().write(&mut c);
        let mut t = Things { dark: true, wallpaper: "home.jpg".into(), pointer: "Plain".into(), sounds: ".Default".into(), power: Power::Balanced, ..Default::default() };
        t.read(&c);
        assert_eq!(t, now());
    }
    #[test]
    fn put_on_by_itself() {
        let a = Auto { game: "Gaming".into(), hours: "Work".into(), wifi: "Office".into(), wifi_name: "corp".into(), from: 540, to: 1020, ..Default::default() };
        let f = |game, wifi: &str, weekday, minute| a.wants(&Facts { game, screens: 1, wifi: wifi.into(), weekday, minute }).map(String::from);
        assert_eq!(f(true, "corp", 1, 600).as_deref(), Some("Gaming"));
        assert_eq!(f(false, "corp", 1, 600).as_deref(), Some("Office"));
        assert_eq!(f(false, "", 1, 600).as_deref(), Some("Work"));
        assert_eq!([f(false, "", 5, 600), f(false, "", 1, 1020)], [None, None]);
        assert!(!Auto::default().any() && Auto::default().wants(&Facts { game: true, screens: 2, ..Default::default() }).is_none());
    }
    #[test]
    fn names_that_are_gone_are_forgotten() {
        let mut p = Profiles::default();
        p.auto.game = "Nothing".into();
        p.auto.hours = "Work".into();
        p.all.push(p.all[0].clone());
        p.repair();
        assert_eq!((p.all.len(), p.auto.game.as_str(), p.auto.hours.as_str()), (4, "", "Work"));
    }
    #[test]
    fn suggestions_are_only_what_is_there() {
        let apps: Vec<(String, String)> = [("s", "Steam"), ("d", "Discord"), ("o", "Outlook (new)"), ("n", "Notepad"), ("c", "Visual Studio Code")].map(|(a, b)| (a.into(), b.into())).to_vec();
        assert_eq!(suggest(For::Gaming, &apps), (vec!["s".into(), "d".into()], vec!["d".into()]));
        assert_eq!(suggest(For::Work, &apps), (vec!["o".into()], vec!["o".into()]));
        assert_eq!(suggest(For::Dev, &apps).0, ["c"]);
        assert_eq!(suggest(For::Hybrid, &apps), (vec![], vec![]));
    }
}

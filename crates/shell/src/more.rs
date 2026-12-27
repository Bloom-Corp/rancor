//! Small things that Windows did and we do now: the languages of the keyboard, sticks and disks, a second screen,
//! and all settings in one file.
use crate::app::{file, App, Tick};
use crate::jobs;
use crate::state::*;
use crate::views::topic;
use rancor_core::backup;
use rancor_core::config::{Config, Live};
use rancor_core::edit::TextBox;
use rancor_core::i18n::tr;
use rancor_core::store;
use rancor_platform::keys::{Key, EXTRA};
use rancor_platform::{beam, langs, util};
use std::collections::BTreeMap;
use std::rc::Rc;

/// What to call a disk.
pub fn called(letter: char, label: &str) -> String {
    if label.is_empty() {
        format!("{} ({letter}:)", tr("USB disk"))
    } else {
        label.into()
    }
}
pub fn way(w: beam::Way) -> &'static str {
    match w {
        beam::Way::Own => tr("Only this screen"),
        beam::Way::Same => tr("The same on both"),
        beam::Way::More => tr("More room on the second"),
        beam::Way::Other => tr("Only the second screen"),
    }
}

impl App {
    /// Once, after the bar is there.
    pub fn settle_in(&mut self) {
        self.st.langs = langs::all();
        self.st.lang = langs::now().unwrap_or(0);
        self.hands();
        jobs::sticks(&self.link, None);
        jobs::beams(&self.link);
    }
    /// Which keys with Win are ours, a bit for each.
    pub fn more_keys(&self) -> u32 {
        let k = &self.st.cfg.keys;
        let on = |x: Key| match x {
            Key::Run => k.run,
            // Explorer keeps it as long as folders open there.
            Key::Files => k.files && self.st.cfg.general.files,
            Key::Settings => k.settings,
            Key::Tools => k.tools,
            Key::Widgets => k.widgets,
            Key::Note => k.note,
            Key::Beam => k.beam && self.st.beams > 1,
            Key::Lang(_) => k.lang && langs::ours(&self.st.langs),
            Key::Ring => self.st.cfg.ring.on,
            Key::Draw => k.draw,
            Key::Board => k.board,
            Key::Replay => k.replay && self.st.replay,
            Key::Letters => k.letters,
            Key::Drop => k.drop,
            Key::Ask => k.ask && crate::files::chat::ready().is_some(),
            Key::Halt => self.st.cfg.hands.on && !self.st.crew.guests.is_empty(),
            Key::Profile(n) => self.st.cfg.profiles.on && self.st.cfg.profiles.all.len() > n,
            _ => false,
        };
        EXTRA.iter().enumerate().filter(|(_, e)| on(e.2)).fold(0, |v, (i, _)| v | 1 << i)
    }
    fn shows(&self, l: Live) -> bool {
        self.st.island() && !self.st.cfg.island.off.contains(&l)
    }

    // Languages.

    /// Which one is in use now?
    pub fn look_at_language(&mut self) {
        if self.st.langs.len() < 2 {
            return;
        }
        if let Some(l) = langs::now().filter(|l| *l != self.st.lang) {
            self.st.lang = l;
            self.dirty |= topic::POWER;
        }
    }
    /// Languages may have been added or removed.
    pub fn count_languages(&mut self) {
        let v = langs::all();
        if v != self.st.langs {
            self.st.langs = v;
            self.take_over();
            self.look_at_language();
            self.dirty |= topic::POWER | topic::VIEW;
        }
    }
    pub fn next_language(&mut self, back: bool) {
        self.look_at_language();
        if let Some(l) = langs::next(&self.st.langs, Some(self.st.lang), back) {
            self.speak(l.id);
        }
    }
    pub fn speak(&mut self, id: isize) {
        let Some(l) = self.st.langs.iter().find(|l| l.id == id).cloned() else { return };
        if !self.run.hands_off {
            langs::set(&l);
        }
        self.st.lang = id;
        self.dirty |= topic::POWER;
        self.flash(Flash::Lang(l.name, l.short), 1200);
    }

    // Sticks and disks.

    pub fn plugged(&mut self, which: u32, came: bool) {
        if came {
            // It is there before it can be read.
            self.came = (0..26u8).find(|i| which & (1 << i) != 0).map(|i| (b'A' + i) as char);
        }
        self.after(Tick::Sticks, if came { 500 } else { 100 });
    }
    pub fn sticks(&mut self, v: Vec<rancor_platform::stats::Disk>, came: Option<char>) {
        if let Some(d) = v.iter().find(|d| Some(d.letter) == came) {
            if self.shows(Live::Drives) {
                self.flash(Flash::Drive(d.letter, called(d.letter, &d.label)), 6000);
            }
        }
        if v != self.st.sticks {
            self.st.sticks = v;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn eject(&mut self, letter: char) {
        if self.run.hands_off {
            return;
        }
        if let Some(d) = self.st.sticks.iter().find(|d| d.letter == letter) {
            jobs::eject(&self.link, letter, called(letter, &d.label));
        }
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    pub fn ejected(&mut self, name: String, r: Result<(), String>) {
        match r {
            Ok(()) if self.shows(Live::Drives) => self.flash(Flash::Out(name), 4500),
            Ok(()) => self.say(tr("Can be pulled out"), &name),
            Err(_) => self.say(&tr("{} is still in use").replace("{}", &name), tr("Close what is open on it and try again")),
        }
    }

    // A second screen.

    pub fn beams(&mut self, n: usize) {
        let was = std::mem::replace(&mut self.st.beams, n);
        if (was > 1) != (n > 1) {
            self.take_over();
        }
    }
    pub fn choose_beam(&mut self) {
        let now = beam::now();
        let at = self.keyboard();
        self.close(false);
        self.st.choices = Rc::new(beam::Way::ALL.map(|w| (way(w).to_string(), Some(w) == now, Act::Beam(w))).to_vec());
        self.open_menu(What::Menu(Menu::Choices), at.monitor, at.from.x, at.from.bottom());
    }

    // Everything in one file.

    pub fn packed(&self) -> String {
        let mut c = self.st.cfg.clone();
        // It opens the page for the phone, on this computer only.
        c.share.key.clear();
        let json = |v: Result<String, serde_json::Error>| v.unwrap_or_default();
        let st = &self.st;
        let parts = [
            ("config.toml", c.text()),
            ("todos.json", json(serde_json::to_string(&st.todos))),
            ("events.json", json(serde_json::to_string(&st.own))),
            ("layouts.json", json(serde_json::to_string(&st.layouts))),
            ("emoji.json", json(serde_json::to_string(&st.emoji.recent))),
            ("notes.json", json(serde_json::to_string(&st.jots))),
        ];
        backup::pack(util::now(), parts.map(|(a, b)| (a.to_string(), b)))
    }
    pub fn restored(&mut self, b: Option<BTreeMap<String, String>>) {
        let Some(b) = b else { return self.say(tr("That file is not from Rancor"), "") };
        // As it was before, in case that was the wrong one.
        let _ = store::write_atomic(&file(&format!("before.{}", backup::EXT)), self.packed().as_bytes());
        let (st, u) = (&mut self.st, &mut self.unsaved);
        if let Some(v) = backup::part(&b, "todos.json") {
            (st.todos, u.todos) = (v, true);
        }
        if let Some(v) = backup::part(&b, "events.json") {
            (st.own, u.own) = (v, true);
        }
        if let Some(v) = backup::part(&b, "layouts.json") {
            (st.layouts, u.layouts) = (v, true);
        }
        if let Some(v) = backup::part(&b, "emoji.json") {
            (st.emoji.recent, u.emoji) = (v, true);
        }
        if let Some(v) = backup::part(&b, "notes.json") {
            (st.jots, u.jots) = (v, true);
        }
        let mut c = Config::parse(&b["config.toml"]);
        c.share.key.clone_from(&st.cfg.share.key);
        // Who belongs to this computer is not for another one to say.
        c.link.clone_from(&st.cfg.link);
        c.general.welcomed = true;
        self.set(|now| *now = c);
        self.after(Tick::Save, 400);
        self.dirty |= topic::ALL;
        self.say(tr("Your settings are back"), tr("What was there before is kept in before.rancor"));
    }

    // Typing a path.

    /// Tab: the path goes on with what is chosen. `false` if there is nothing to go on with.
    pub fn finish_path(&mut self) -> bool {
        let q = self.st.draft(Field::Search).trim();
        if !rancor_core::run::is_place(q) {
            return false;
        }
        let files = || self.st.results.iter().enumerate().filter_map(|(i, h)| if let IconRef::File(p) = &h.icon { Some((i, p)) } else { None });
        let Some((_, p)) = files().find(|f| f.0 == self.st.selected).or_else(|| files().next()) else { return false };
        let end = if std::path::Path::new(p).is_dir() { "\\" } else { "" };
        let to = format!("{p}{end}");
        self.st.drafts.insert(Field::Search, TextBox::new(&to));
        self.dirty |= topic::EDIT;
        self.edited(Field::Search);
        // What is in there should not wait for the next letter.
        self.after(Tick::Files, 0);
        true
    }
}

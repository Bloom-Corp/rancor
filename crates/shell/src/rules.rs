//! Folder rules at work. A watcher sleeps at every folder until something changes there, and a timer until the next file is
//! old enough; in between nothing happens. What was done is noted for a week, so that it can be put back.
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::ring::Undo;
use crate::state::*;
use crate::views::topic;
use rancor_core::date::DAY;
use rancor_core::i18n::tr;
use rancor_core::listing::{extension, free_name};
use rancor_core::rules::{self, plan, Deed, Diary, Plan, Rule, Then, Way};
use rancor_core::store;
use rancor_platform::folder::{self, known, Job, Known, Watch};
use rancor_platform::util;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Default)]
pub struct Rules {
    watches: HashMap<String, Watch>,
    /// It is at work, and something came up meanwhile.
    busy: bool,
    again: bool,
}
/// What a rule would do now, for the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sight {
    pub files: Vec<String>,
    pub next: Option<i64>,
    /// The folder is not there, or has no bin.
    pub trouble: Option<Trouble>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Gone,
    NoBin,
}

/// Where a rule looks.
pub fn place(p: &str) -> String {
    match p {
        rules::SHOTS => known(Known::Screenshots),
        rules::DOWNLOADS => known(Known::Downloads),
        rules::DESKTOP => known(Known::Desktop),
        rules::FILMED => known(Known::Videos).map(|v| format!("{v}\\{}", tr("Screen recordings"))),
        _ => Some(p.to_string()),
    }
    .unwrap_or_default()
}
/// How people call it.
pub fn called(p: &str) -> String {
    match p {
        rules::SHOTS => tr("Screenshots").into(),
        rules::DOWNLOADS => tr("Downloads").into(),
        rules::DESKTOP => tr("Desktop").into(),
        rules::FILMED => tr("Screen recordings").into(),
        _ => p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p).into(),
    }
}
/// A rule in words: what it is about, and what it does.
pub fn title(r: &Rule) -> String {
    format!("{} · {}", called(&r.folder), r.of.name())
}
pub fn what(r: &Rule) -> String {
    let then = match r.then {
        Then::Folder if !r.to.is_empty() => format!("{} {}", tr("Into the folder"), called(&r.to)),
        t => t.name().to_string(),
    };
    if r.days == 0 {
        format!("{then}, {}", tr("right away"))
    } else {
        format!("{then}, {}", age(r.days))
    }
}
pub fn age(days: u16) -> String {
    match days {
        0 => tr("Right away").into(),
        1 => tr("after a day").into(),
        7 => tr("after a week").into(),
        14 => tr("after two weeks").into(),
        30 => tr("after a month").into(),
        90 => tr("after three months").into(),
        365 => tr("after a year").into(),
        n => tr("after {} days").replace("{}", &n.to_string()),
    }
}

fn seen(r: &Rule, diary: &Diary) -> (Vec<rancor_core::listing::Item>, Plan, Option<Trouble>) {
    let dir = place(&r.folder);
    if dir.is_empty() || !Path::new(&dir).is_dir() {
        return (vec![], Plan::default(), Some(Trouble::Gone));
    }
    let mut items = folder::list(&dir).unwrap_or_default();
    let mut trouble = None;
    if matches!(r.then, Then::Bin | Then::Unpack) {
        match folder::bin_room(&dir) {
            // What does not fit in there would be gone for good.
            Some(most) => items.retain(|i| i.size < most),
            None => return (vec![], Plan::default(), Some(Trouble::NoBin)),
        }
    }
    let to = if r.to.is_empty() { String::new() } else { place(&r.to) };
    if r.then == Then::Folder && !Path::new(&to).is_dir() {
        trouble = Some(Trouble::Gone);
    }
    let p = if trouble.is_some() { Plan::default() } else { plan(r, &dir, &to, &items, util::local_now(), &|p| diary.spares(p)) };
    (items, p, trouble)
}
fn sight(r: &Rule, diary: &Diary) -> Sight {
    let (items, p, trouble) = seen(r, diary);
    Sight { files: p.now.iter().map(|(n, _)| items[*n].name.clone()).collect(), next: p.next, trouble }
}

/// Do all that is due. On a thread that may talk to the shell. Answers what was done, and when to look again.
fn work(all: &[Rule], diary: &Diary) -> (Vec<Deed>, Option<i64>) {
    let (mut done, mut next) = (vec![], None::<i64>);
    for r in all.iter().filter(|r| r.on) {
        let (items, p, _) = seen(r, diary);
        if let Some(n) = p.next {
            next = Some(next.map_or(n, |x| x.min(n)));
        }
        let (mut bin, mut put, mut open) = (vec![], vec![], vec![]);
        let mut taken: HashSet<String> = HashSet::new();
        for (n, way) in p.now {
            let i = &items[n];
            match way {
                Way::Bin => bin.push(i.path.clone()),
                Way::Unpack => open.push(i.path.clone()),
                Way::Into(dir) => {
                    if std::fs::create_dir_all(&dir).is_err() {
                        continue;
                    }
                    let ext = extension(&i.name);
                    let stem = if ext.is_empty() { i.name.as_str() } else { &i.name[..i.name.len() - ext.len() - 1] };
                    // As it is written, large letters and all.
                    let ext = &i.name[i.name.len() - ext.len()..];
                    let name = free_name(stem, ext, |n| taken.contains(&format!("{dir}\\{n}").to_lowercase()) || Path::new(&dir).join(n).exists());
                    let to = format!("{dir}\\{name}");
                    taken.insert(to.to_lowercase());
                    put.push((i.path.clone(), to));
                }
            }
        }
        // An archive nobody can open is not tried again and again.
        let (mut back, mut useless) = (vec![], vec![]);
        for a in open {
            let ext = extension(&a).len() + 1;
            let (dir, name) = a.rsplit_once('\\').unwrap_or(("", &a));
            let stem = &name[..name.len().saturating_sub(ext)];
            let to = free_name(stem.strip_suffix(".tar").unwrap_or(stem), "", |n| Path::new(dir).join(n).exists());
            let Ok(d) = folder::perform_alone(&Job::Unpack(a.clone(), format!("{dir}\\{to}"))) else { continue };
            if d.failed {
                // Half of it, or a password: the archive stays, and nothing is left behind.
                if let Some(j) = d.undo {
                    let _ = folder::perform_alone(&j);
                }
                useless.push(a);
                continue;
            }
            back.extend(d.undo);
            bin.push(a);
        }
        for j in [(!bin.is_empty()).then(|| Job::Bin(bin.clone())), (!put.is_empty()).then(|| Job::Put(put.clone()))].into_iter().flatten() {
            if let Some(u) = folder::perform_alone(&j).ok().and_then(|d| d.undo) {
                back.push(u);
            }
        }
        let gone: Vec<String> = bin.into_iter().chain(put.into_iter().map(|p| p.0)).filter(|f| !Path::new(f).exists()).collect();
        if !gone.is_empty() {
            let back = back.iter().filter_map(|j| serde_json::to_string(j).ok()).collect();
            done.push(Deed { at: util::local_now(), rule: format!("{}: {}", title(r), what(r)), files: gone.len(), from: gone, back });
        }
        if !useless.is_empty() {
            done.push(Deed { files: 0, from: useless, ..Default::default() });
        }
    }
    (done, next)
}

impl App {
    /// Begin, or begin anew: somebody changed a rule.
    pub fn start_rules(&mut self) {
        if self.run.hands_off {
            return;
        }
        if self.st.diary == Diary::default() {
            self.st.diary = store::load(&file("rules.json"));
        }
        let dirs: HashSet<String> = self.st.cfg.rules.iter().filter(|r| r.on).map(|r| place(&r.folder)).filter(|d| !d.is_empty()).collect();
        self.rules.watches.retain(|d, _| dirs.contains(d));
        for d in &dirs {
            if !self.rules.watches.contains_key(d) {
                let link = self.link.clone();
                if let Some(w) = folder::watch(d, move || link.send(Msg::RulesMoved)) {
                    self.rules.watches.insert(d.clone(), w);
                }
            }
        }
        self.cancel(Tick::Rules);
        if !dirs.is_empty() {
            self.after(Tick::Rules, 2500);
        }
    }
    /// Something is new in one of the folders, or something is old enough.
    pub fn run_rules(&mut self) {
        let all: Vec<Rule> = self.st.cfg.rules.iter().filter(|r| r.on).cloned().collect();
        if all.is_empty() {
            return;
        }
        // A game wants the disk to itself.
        if self.game {
            return self.later(Tick::Rules, 60_000);
        }
        if std::mem::replace(&mut self.rules.busy, true) {
            self.rules.again = true;
            return;
        }
        let (link, diary) = (self.link.clone(), self.st.diary.clone());
        util::shell_thread("rules", move || {
            let (done, next) = work(&all, &diary);
            link.send(Msg::Ruled(done, next));
        });
    }
    pub fn ruled(&mut self, done: Vec<Deed>, next: Option<i64>) {
        self.rules.busy = false;
        let again = std::mem::take(&mut self.rules.again);
        let now = util::local_now();
        let n: usize = done.iter().map(|d| d.files).sum();
        let new = done.iter().filter(|d| d.files > 0).map(|d| (d.at, d.rule.clone())).collect();
        if !done.is_empty() {
            for d in done {
                if d.files == 0 {
                    self.st.diary.spared.extend(d.from);
                } else {
                    self.st.diary.add(d);
                }
            }
            self.keep_diary();
        }
        if n > 0 {
            self.undo = Some(Undo::Rules(new));
            self.flash(Flash::Tidied(n), 8000);
            self.show_rules();
        }
        if again {
            self.later(Tick::Rules, 1500);
        } else if let Some(t) = next {
            // The clock of the computer may be set anew, so not longer than a day at once.
            self.later(Tick::Rules, ((t - now).clamp(1, DAY) as u64 + 1) * 1000);
        }
        self.dirty |= topic::VIEW;
    }
    fn keep_diary(&mut self) {
        self.st.diary.tidy(util::local_now(), |p| Path::new(p).exists());
        let _ = store::save(&file("rules.json"), &self.st.diary);
    }
    /// Put back what a rule did.
    pub fn unrule(&mut self, at: i64, rule: &str) {
        let Some(d) = self.st.diary.take(at, rule) else { return };
        let _ = store::save(&file("rules.json"), &self.st.diary);
        self.dirty |= topic::VIEW;
        let link = self.link.clone();
        util::shell_thread("rules", move || {
            let mut ok = true;
            let mut dirs = HashSet::new();
            for j in d.back.iter().rev().filter_map(|j| serde_json::from_str::<Job>(j).ok()) {
                if let Job::Put(v) = &j {
                    dirs.extend(v.iter().filter_map(|p| Path::new(&p.0).parent().map(|d| d.to_path_buf())));
                }
                ok &= folder::perform_alone(&j).is_ok_and(|d| !d.failed);
            }
            // The folders that were made for it; those with something in them stay.
            dirs.iter().for_each(|d| _ = std::fs::remove_dir(d));
            link.send(Msg::Unruled(ok && d.from.iter().all(|f| Path::new(f).exists())));
        });
    }
    pub fn unruled(&mut self, ok: bool) {
        if ok {
            self.flash(Flash::Copied(tr("Undone").into()), 1600);
        } else {
            self.say(tr("Not all of it could be put back"), tr("The bin was emptied, or something else has that name now"));
        }
        self.keep_diary();
        self.show_rules();
    }
    /// If anybody sees them.
    pub fn show_rules(&mut self) {
        if self.panel() == Some(&What::Settings(Page::Files)) {
            self.look_at_rules();
        }
    }
    /// What every rule would do now, for the settings.
    pub fn look_at_rules(&mut self) {
        if self.run.hands_off {
            return;
        }
        let (link, all, diary) = (self.link.clone(), self.st.cfg.rules.clone(), self.st.diary.clone());
        util::thread("rules", move || {
            let kept = (rancor_platform::cutout::have(), rancor_platform::paper::Signature::have());
            link.send(Msg::Sights(all.iter().map(|r| sight(r, &diary)).collect(), kept))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rancor_core::rules::Of;
    /// Everything a rule can do, in a folder of its own, and back again.
    #[test]
    fn there_and_back() {
        let dir = std::env::temp_dir().join(format!("rancor-rules-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86400);
        for n in ["a.PNG", "b.txt", "c.zzz"] {
            std::fs::write(dir.join(n), n).unwrap();
        }
        let d = dir.to_string_lossy().into_owned();
        let r = |then, days, of| Rule { on: true, folder: d.clone(), of, days, then, to: String::new() };
        let diary = Diary::default();
        // Just written: nothing yet, and it is known when.
        let (done, next) = work(&[r(Then::Kinds, 0, Of::Any)], &diary);
        assert!(done.is_empty() && next.is_some());
        // Windows notes when a file came; make that a month ago.
        for n in ["a.PNG", "b.txt", "c.zzz"] {
            use std::os::windows::fs::FileTimesExt;
            let f = std::fs::File::options().write(true).open(dir.join(n)).unwrap();
            f.set_times(std::fs::FileTimes::new().set_modified(old).set_created(old)).unwrap();
        }
        let undo = |deeds: Vec<Deed>| {
            for j in deeds.iter().flat_map(|d| d.back.iter().rev()) {
                assert!(!folder::perform_alone(&serde_json::from_str(j).unwrap()).unwrap().failed);
            }
        };
        util::shell_thread("test", {
            let d = d.clone();
            let dir = dir.clone();
            let rule = r(Then::Kinds, 7, Of::Any);
            let bin = r(Then::Bin, 30, Of::Documents);
            move || {
                std::fs::create_dir_all(format!("{d}\\Pictures")).unwrap();
                std::fs::write(format!("{d}\\Pictures\\a.PNG"), "other").unwrap();
                let (done, _) = work(&[rule], &Diary::default());
                assert_eq!((done.len(), done[0].files), (1, 2));
                assert!(dir.join("Pictures\\a 2.PNG").exists() && dir.join("Documents\\b.txt").exists() && dir.join("c.zzz").exists());
                undo(done);
                assert!(dir.join("a.PNG").exists() && dir.join("b.txt").exists());
                assert_eq!(std::fs::read(format!("{d}\\Pictures\\a.PNG")).unwrap(), b"other");
                let (done, _) = work(&[bin], &Diary::default());
                assert!(!dir.join("b.txt").exists() && dir.join("a.PNG").exists());
                undo(done);
                assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"b.txt");
            }
        })
        .unwrap()
        .join()
        .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

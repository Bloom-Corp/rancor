//! Rules for folders: what happens by itself to files that lie somewhere. Only what is said here is ever touched: whole
//! folders, shortcuts, hidden files and what is still being written stay where they are. Nothing is lost: a file goes to
//! the bin or somewhere else, never for good.
use crate::date::{Date, DAY};
use crate::i18n::tr;
use crate::listing::{extension, finished, Item, Kind};
use serde::{Deserialize, Serialize};

/// Which files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Of {
    #[default]
    Any,
    Images,
    Films,
    Sounds,
    Documents,
    Archives,
    /// What installs a program, and programs.
    Programs,
}
impl Of {
    pub const ALL: [Of; 7] = [Of::Any, Of::Images, Of::Films, Of::Sounds, Of::Documents, Of::Archives, Of::Programs];
    pub fn name(self) -> &'static str {
        match self {
            Of::Any => tr("All files"),
            Of::Images => tr("Pictures"),
            Of::Films => tr("Films"),
            Of::Sounds => tr("Music"),
            Of::Documents => tr("Documents"),
            Of::Archives => tr("Archives"),
            Of::Programs => tr("Programs"),
        }
    }
    /// The one that a file belongs to; `None`: nobody knows what it is.
    fn sort(k: Kind) -> Option<Of> {
        Some(match k {
            Kind::Image => Of::Images,
            Kind::Video => Of::Films,
            Kind::Audio => Of::Sounds,
            Kind::Pdf | Kind::Markdown | Kind::Text | Kind::Document | Kind::Sheet | Kind::Slides => Of::Documents,
            Kind::Archive | Kind::Disk => Of::Archives,
            Kind::App => Of::Programs,
            _ => return None,
        })
    }
}
/// What becomes of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Then {
    #[default]
    Bin,
    /// Into another folder.
    Folder,
    /// Into a folder for pictures, one for documents and so on, right there.
    Kinds,
    /// Into a folder for every month, right there.
    Months,
    /// Out of the archive into a folder with its name, and the archive to the bin.
    Unpack,
}
impl Then {
    pub const ALL: [Then; 5] = [Then::Bin, Then::Folder, Then::Kinds, Then::Months, Then::Unpack];
    pub fn name(self) -> &'static str {
        match self {
            Then::Bin => tr("To the bin"),
            Then::Folder => tr("Into a folder"),
            Then::Kinds => tr("Into folders by kind"),
            Then::Months => tr("Into folders by month"),
            Then::Unpack => tr("Unpack"),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub on: bool,
    /// A path, or one of `PLACES`.
    pub folder: String,
    pub of: Of,
    /// Only what has lain there for so many days.
    pub days: u16,
    pub then: Then,
    pub to: String,
}
pub const SHOTS: &str = "shell:Screenshots";
pub const DOWNLOADS: &str = "shell:Downloads";
pub const DESKTOP: &str = "shell:Desktop";
pub const FILMED: &str = "shell:Recordings";
/// How long something may have to lie there, in days.
pub const AGES: [u16; 7] = [0, 1, 7, 14, 30, 90, 365];
/// More than these nobody keeps in mind.
pub const MOST: usize = 24;

/// Those that many people want. None is on before somebody has seen what it would do.
pub fn ready() -> Vec<Rule> {
    let r = |folder: &str, of, days, then| Rule { folder: folder.into(), of, days, then, ..Default::default() };
    vec![
        r(SHOTS, Of::Images, 7, Then::Bin),
        r(DOWNLOADS, Of::Programs, 30, Then::Bin),
        r(DOWNLOADS, Of::Archives, 0, Then::Unpack),
        r(DOWNLOADS, Of::Any, 0, Then::Kinds),
        r(DOWNLOADS, Of::Any, 90, Then::Bin),
        r(FILMED, Of::Films, 30, Then::Bin),
        r(DESKTOP, Of::Any, 30, Then::Months),
    ]
}

/// What happens to one file.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    Bin,
    /// Into this folder, which may not be there yet.
    Into(String),
    Unpack,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Which of the files, by their number, and what happens to them.
    pub now: Vec<(usize, Way)>,
    /// When the next one will be old enough, in local seconds.
    pub next: Option<i64>,
}
/// So long nobody may have written to it before anything happens, in seconds.
const REST: i64 = 60;

/// What a rule would do in its folder. `spared`: what somebody has taken back stays as it is.
pub fn plan(r: &Rule, dir: &str, to: &str, items: &[Item], now: i64, spared: &dyn Fn(&str) -> bool) -> Plan {
    let mut out = Plan::default();
    let dir = dir.trim_end_matches('\\');
    let same = |a: &str| a.trim_end_matches('\\').eq_ignore_ascii_case(dir);
    if r.then == Then::Folder && (to.is_empty() || same(to)) {
        return out;
    }
    for (n, i) in items.iter().enumerate() {
        let kind = Of::sort(i.kind);
        let ours = !i.folder() && !i.hidden && i.kind != Kind::Link && finished(&i.name).is_none() && (r.of == Of::Any || kind == Some(r.of)) && !i.name.eq_ignore_ascii_case("desktop.ini");
        if !ours || spared(&i.path) {
            continue;
        }
        let way = match r.then {
            Then::Bin => Way::Bin,
            Then::Folder => Way::Into(to.trim_end_matches('\\').into()),
            Then::Kinds => match kind {
                Some(k) => Way::Into(format!("{dir}\\{}", k.name())),
                None => continue,
            },
            Then::Months => {
                let d = Date::of(i.added.max(i.modified));
                Way::Into(format!("{dir}\\{}-{:02}", d.y, d.m))
            }
            Then::Unpack if i.kind == Kind::Archive && !matches!(extension(&i.name).as_str(), "jar" | "cab") => Way::Unpack,
            Then::Unpack => continue,
        };
        // A copy keeps the day it was written, but it came today.
        let due = i.added.max(i.modified) + (r.days as i64 * DAY).max(REST);
        // Whatever says it comes from the future is not waited for.
        if due <= now || i.added.max(i.modified) > now + DAY {
            if due <= now {
                out.now.push((n, way));
            }
        } else {
            out.next = Some(out.next.map_or(due, |x| x.min(due)));
        }
    }
    out
}

/// Something a rule has done, for a week.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deed {
    pub at: i64,
    pub rule: String,
    pub files: usize,
    /// Where they were.
    pub from: Vec<String>,
    /// What puts them back, as whoever did it wrote it down.
    pub back: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    pub deeds: Vec<Deed>,
    /// What was taken back is left alone from then on.
    pub spared: Vec<String>,
}
impl Diary {
    pub fn add(&mut self, d: Deed) {
        self.deeds.insert(0, d);
    }
    /// After a week nobody misses it. `there`: is this file still where it was?
    pub fn tidy(&mut self, now: i64, there: impl Fn(&str) -> bool) {
        self.deeds.retain(|d| now - d.at < 7 * DAY);
        self.deeds.truncate(200);
        self.spared.retain(|p| there(p));
    }
    /// Take it out to put it back; what it was about is not touched again.
    pub fn take(&mut self, at: i64, rule: &str) -> Option<Deed> {
        let n = self.deeds.iter().position(|d| d.at == at && d.rule == rule)?;
        let d = self.deeds.remove(n);
        for f in &d.from {
            if !self.spares(f) {
                self.spared.push(f.clone());
            }
        }
        Some(d)
    }
    pub fn spares(&self, path: &str) -> bool {
        self.spared.iter().any(|s| s.eq_ignore_ascii_case(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 2_000_000_000;
    fn file(name: &str, days: i64) -> Item {
        let at = NOW - days * DAY;
        Item { name: name.into(), path: format!("C:\\d\\{name}"), kind: Kind::of(name, false), size: 1, modified: at - 9 * DAY, added: at, hidden: false, from: None }
    }
    fn names(r: &Rule, v: &[Item]) -> Vec<String> {
        plan(r, "C:\\d", &r.to, v, NOW, &|_| false).now.iter().map(|(n, _)| v[*n].name.clone()).collect()
    }
    #[test]
    fn only_what_is_meant_and_old_enough() {
        let r = Rule { of: Of::Images, days: 7, then: Then::Bin, ..Default::default() };
        let mut v = vec![file("a.png", 8), file("b.png", 3), file("c.txt", 30), file("d.jpg", 7), file("e.png.crdownload", 30)];
        v.push(Item { kind: Kind::Folder, ..file("old", 99) });
        v.push(Item { hidden: true, ..file("h.png", 99) });
        assert_eq!(names(&r, &v), ["a.png", "d.jpg"]);
        let p = plan(&r, "C:\\d", "", &v, NOW, &|p| p.ends_with("a.png"));
        assert_eq!(p.now, [(3, Way::Bin)]);
        assert_eq!(p.next, Some(NOW + 4 * DAY), "b.png is next");
        // Copied here just now, though it was written long ago; and one from the future.
        let v = [Item { modified: NOW - 400 * DAY, ..file("a.png", 0) }, Item { added: NOW + 40 * DAY, ..file("z.png", 0) }];
        let p = plan(&r, "C:\\d", "", &v, NOW, &|_| false);
        assert_eq!((p.now.len(), p.next), (0, Some(NOW + 7 * DAY)));
    }
    #[test]
    fn everything_has_a_place() {
        let v = [file("a.png", 1), file("b.pdf", 1), file("c.xyz", 1), file("d.lnk", 1), file("e.zip", 1), file("f.7z", 1)];
        let way = |then, to: &str| plan(&Rule { then, ..Default::default() }, "C:\\d\\", to, &v, NOW, &|_| false).now;
        assert_eq!(way(Then::Kinds, "").iter().map(|w| w.0).collect::<Vec<_>>(), [0, 1, 4, 5]);
        assert_eq!(way(Then::Kinds, "")[1].1, Way::Into("C:\\d\\Documents".into()));
        assert_eq!(way(Then::Months, "")[0].1, Way::Into("C:\\d\\2033-05".into()));
        assert_eq!(way(Then::Unpack, ""), [(4, Way::Unpack), (5, Way::Unpack)]);
        assert_eq!(way(Then::Folder, "D:\\old\\").len(), 5);
        assert!(way(Then::Folder, "c:\\D").is_empty(), "into itself");
        assert!(way(Then::Folder, "").is_empty());
    }
    #[test]
    fn a_week_can_be_taken_back() {
        let mut d = Diary::default();
        for n in 0..10 {
            d.add(Deed { at: NOW - n * DAY, rule: "r".into(), files: 1, from: vec![format!("C:\\{n}")], back: vec![n.to_string()] });
        }
        d.tidy(NOW, |_| true);
        assert_eq!(d.deeds.len(), 7);
        assert_eq!(d.take(NOW - 2 * DAY, "r").unwrap().back, ["2"]);
        assert!(d.spares("c:\\2") && !d.spares("C:\\3") && d.take(NOW - 2 * DAY, "r").is_none());
        d.tidy(NOW, |p| p != "C:\\2");
        assert!(d.spared.is_empty());
    }
}

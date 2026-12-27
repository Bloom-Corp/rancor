//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from, as `owner/name` on GitHub. The release workflow says so while it builds, so a copy looks where
/// it came from, and a fork never takes the place of another. One built by hand has none and never looks.
pub const REPO: Option<&str> = option_env!("RANCOR_REPO");
/// The file of a release that is the program, for computers like this one, and the one with the signature for it.
#[cfg(not(target_arch = "aarch64"))]
const FILE: &str = "rancor.exe";
#[cfg(not(target_arch = "aarch64"))]
const SIGNATURE: &str = "rancor.exe.sig";
#[cfg(target_arch = "aarch64")]
const FILE: &str = "rancor-arm64.exe";
#[cfg(target_arch = "aarch64")]
const SIGNATURE: &str = "rancor-arm64.exe.sig";
/// Whoever has the other half of this key publishes Rancor. The sum that GitHub keeps says that a file arrived whole; this
/// says who made it, so that nobody who gets into the account on GitHub can send something to everybody. A fork that wants to
/// update itself has a key of its own, and says so while it builds.
pub const KEY: &str = match option_env!("RANCOR_KEY") {
    Some(k) => k,
    None => "4ca6217d636515cd12279bdc89fbb7071075e302cb5f253b47c200f3e908d122b3e3907e8f8cdae449b9647b1a0c39f82844de8b2a53bcfbdd8ea7b5a84117e2",
};
/// What is signed: which version it is, and the sum of the file.
pub fn signed(version: &str, sum: &str) -> String {
    format!("Rancor {version} {}", sum.to_lowercase())
}

/// The same program under a name like `rancor-setup.exe` or `rancor-setup (1).exe` installs itself when it is opened.
pub fn sets_up(file: &str) -> bool {
    file.to_lowercase().strip_prefix("rancor-setup").is_some_and(|rest| rest.ends_with(".exe"))
}
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    /// Where the signature is, both ways again.
    pub sig: (String, String),
    pub page: String,
}
impl Release {
    /// Something in it cannot wait.
    pub fn urgent(&self) -> bool {
        self.notes.iter().any(|n| matches!(n, Note::Head(t) if t.eq_ignore_ascii_case("security")))
    }
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str, repo: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let find = |name: &str| v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == name);
    let file = find(FILE)?;
    // It comes a few minutes after the program. Until then there is nothing to offer.
    let sig = find(SIGNATURE)?;
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version: Version::parse(&text(&v, "tag_name"))?,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        sig: (text(sig, "browser_download_url"), text(sig, "url")),
        page: text(&v, "html_url"),
    };
    let ours = [&r.url, &r.sig.0].iter().all(|u| u.starts_with(&format!("https://github.com/{repo}/releases/download/")))
        && [&r.api, &r.sig.1].iter().all(|u| u.starts_with(&format!("https://api.github.com/repos/{repo}/releases/assets/")))
        && r.page.starts_with(&format!("https://github.com/{repo}/releases/"));
    let whole = r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size);
    (ours && whole).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
    /// One the user does not want to hear about again.
    pub skipped: String,
    /// When to ask once more about the one that was told, and how often that was done. In seconds, like all times here.
    pub next: i64,
    pub times: u32,
    /// From when on it may be put in place without asking.
    pub ready: i64,
}
const DAY: i64 = 86_400;
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => {
                // Trying it again and again would not make it better.
                self.skipped.clone_from(&f);
                Some(News::Failed(f))
            }
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    pub fn skips(&self, v: Version) -> bool {
        self.skipped == v.to_string()
    }
    /// Is it time to say that this version is here? The next day once more, and after three times only every week.
    pub fn tell(&mut self, v: Version, now: i64) -> bool {
        let told = Version::parse(&self.told);
        if self.skips(v) || told > Some(v) {
            return false;
        }
        if told != Some(v) {
            (self.told, self.times) = (v.to_string(), 0);
        } else if now < self.next {
            return false;
        }
        self.times += 1;
        self.next = now + if self.times < 3 { DAY } else { 7 * DAY };
        true
    }
    pub fn later(&mut self, v: Version, now: i64) {
        (self.told, self.next, self.times) = (v.to_string(), now + DAY, 1);
    }
    pub fn skip(&mut self, v: Version) {
        self.skipped = v.to_string();
    }
    /// May it be put in place without asking? Not everybody gets a version on the same day: should something be wrong
    /// with it, that is noticed while only few have it. `chance` is any number.
    pub fn may(&mut self, v: Version, urgent: bool, now: i64, chance: u32) -> bool {
        if self.skips(v) {
            return false;
        }
        if urgent {
            return true;
        }
        if self.told != v.to_string() || self.ready == 0 {
            (self.told, self.ready) = (v.to_string(), now + chance as i64 % (2 * DAY));
        }
        now >= self.ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_setup_by_its_name() {
        for yes in ["rancor-setup.exe", "rancor-setup-arm64.exe", "Rancor-Setup.exe", "rancor-setup (1).exe"] {
            assert!(sets_up(yes), "{yes}");
        }
        for no in ["rancor.exe", "rancor (1).exe", "rancor.new.exe", "rancor.old.exe", "rancor-setup", "my-rancor-setup.exe"] {
            assert!(!sets_up(no), "{no}");
        }
    }

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/OWNER/rancor/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": FILE, "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/OWNER/rancor/releases/assets/1",
                "browser_download_url": format!("https://github.com/OWNER/rancor/releases/download/v0.3.0/{FILE}"),
            }, {
                "name": SIGNATURE, "size": 129, "digest": "",
                "url": "https://api.github.com/repos/OWNER/rancor/releases/assets/2",
                "browser_download_url": format!("https://github.com/OWNER/rancor/releases/download/v0.3.0/{SIGNATURE}"),
            }],
        });
        change(&mut v);
        read(&v.to_string(), "OWNER/rancor")
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "rancor-other.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/OWNER/rancor-shell/releases/download/v0.3.0/rancor.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/OWNER/rancor/releases/download/v0.3.0/rancor.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#, "OWNER/rancor"), None);
        // Not signed yet, or the signature is somewhere else.
        assert_eq!(answer(|v| drop(v["assets"].as_array_mut().unwrap().pop())), None);
        assert_eq!(answer(|v| v["assets"][1]["browser_download_url"] = "https://github.com/OTHER/rancor/releases/download/v0.3.0/rancor.exe.sig".into()), None);
    }
    #[test]
    fn what_cannot_wait() {
        assert!(!answer(|_| {}).unwrap().urgent());
        assert!(answer(|v| v["body"] = "### Security\n- A hole is closed".into()).unwrap().urgent());
        assert_eq!(signed("0.3.0", "BA78"), "Rancor 0.3.0 ba78");
        assert!(KEY.len() == 128 && KEY.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    #[test]
    fn told_now_and_then() {
        let (mut m, v) = (Memory::default(), Version(0, 3, 0));
        assert!(m.tell(v, 0) && !m.tell(v, 100) && !m.tell(Version(0, 2, 9), DAY * 9));
        assert!(m.tell(v, DAY) && !m.tell(v, DAY + 5) && m.tell(v, 2 * DAY));
        assert!(!m.tell(v, 3 * DAY) && m.tell(v, 9 * DAY), "only every week by now");
        // A newer one begins anew.
        assert!(m.tell(Version(0, 3, 1), 9 * DAY));
        m.later(Version(0, 3, 1), 9 * DAY);
        assert!(!m.tell(Version(0, 3, 1), 9 * DAY + 100) && m.tell(Version(0, 3, 1), 10 * DAY));
    }
    #[test]
    fn skipped_for_good() {
        let (mut m, v) = (Memory::default(), Version(0, 3, 0));
        m.skip(v);
        assert!(!m.tell(v, 100 * DAY) && !m.may(v, true, 100 * DAY, 0));
        assert!(m.tell(Version(0, 3, 1), 0) && m.may(Version(0, 3, 1), true, 0, 0));
    }
    #[test]
    fn by_itself_within_two_days() {
        let (mut m, v) = (Memory::default(), Version(0, 3, 0));
        assert!(!m.may(v, false, 1000, 3 * 86_400));
        assert!(!m.may(v, false, 1000 + DAY - 1, 7), "the day was chosen once");
        assert!(m.may(v, false, 1000 + DAY, 7));
        assert!(m.may(Version(0, 4, 0), true, 5, 999_999), "a hole does not wait");
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert!(m.skips(Version(0, 3, 1)));
    }
}

//! Calendars on servers (CalDAV: iCloud, Nextcloud, Fastmail and many more) and addresses that can only be read.
//! A copy of everything is kept here, so that it can be seen and changed without a network.
use crate::{util, web, zone};
use rancor_core::cal::{self, Account, Book, Due, Found, Plan, Thing};
use rancor_core::date::Date;
use rancor_core::ics::{self, Event};
use rancor_core::store;
use std::path::PathBuf;

/// Why it did not work.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// The name or the password is wrong.
    Password,
    /// There are no calendars at this address.
    Nothing,
    /// The server cannot be reached, or says something else.
    Net(String),
}
type Res<T> = std::result::Result<T, Why>;

pub fn dir() -> PathBuf {
    util::data_dir().join("calendar")
}
pub fn books() -> Vec<Book> {
    store::load(&dir().join("books.json"))
}
/// Change the list of calendars. Answers what it is now.
pub fn with_books(f: impl FnOnce(&mut Vec<Book>)) -> Vec<Book> {
    let _pen = Turn::pen();
    let was = books();
    let mut v = was.clone();
    f(&mut v);
    if v != was {
        let _ = store::save(&dir().join("books.json"), &v);
    }
    v
}
pub fn accounts() -> Vec<Account> {
    store::load(&dir().join("accounts.json"))
}
pub fn with_accounts(f: impl FnOnce(&mut Vec<Account>)) -> Vec<Account> {
    let _pen = Turn::pen();
    let was = accounts();
    let mut v = was.clone();
    f(&mut v);
    if v != was {
        let _ = store::save(&dir().join("accounts.json"), &v);
    }
    v
}
fn file(book: &str) -> PathBuf {
    dir().join(format!("{book}.json"))
}
pub fn things(book: &str) -> Vec<Thing> {
    store::load(&file(book))
}
/// Write an event of a calendar, or take it away. Answers what stood there before.
pub fn put(book: &str, href: &str, text: Option<&str>) -> Option<String> {
    let _pen = Turn::pen();
    let mut v = things(book);
    let was = cal::put(&mut v, href, text);
    let _ = store::save(&file(book), &v);
    was
}
/// Write what a sync has found; what the user did meanwhile stays.
fn settle(book: &str, start: &mut Vec<Thing>, v: &mut Vec<Thing>) {
    let _pen = Turn::pen();
    let disk = things(book);
    *v = cal::settle(&disk, start, v);
    if *v != disk {
        let _ = store::save(&file(book), &*v);
    }
    *start = v.clone();
}
/// The last time something here was written.
pub fn stamp() -> Option<std::time::SystemTime> {
    let all = std::fs::read_dir(dir()).ok()?.flatten().filter_map(|f| f.metadata().ok()?.modified().ok());
    all.max()
}
/// The links the bar shows are calendars too. `Book::account` says that they belong to the settings.
pub const BAR: &str = "bar";
pub fn mirror(urls: &[String]) {
    with_books(|v| {
        v.retain(|b| b.account != BAR || urls.contains(&b.url));
        for u in urls {
            if !v.iter().any(|b| b.url == *u) {
                let host = u.split("://").nth(1).and_then(|t| t.split('/').next()).unwrap_or(u);
                v.push(link(u, host, next_color(v.len()), BAR));
            }
        }
    });
}
/// A calendar that can only be read.
pub fn link(url: &str, name: &str, color: u32, account: &str) -> Book {
    Book { id: util::sha256(url.as_bytes())[..16].into(), name: name.into(), color, url: url.into(), account: account.into(), fixed: true, ..Default::default() }
}
/// Forget an account and everything of it.
pub fn sign_out(id: &str) {
    with_accounts(|v| v.retain(|a| a.id != id));
    with_books(|v| {
        v.retain(|b| {
            b.account != id || {
                let _ = std::fs::remove_file(file(&b.id));
                false
            }
        })
    });
}
pub fn remove(book: &str) {
    with_books(|v| v.retain(|b| b.id != book));
    let _ = std::fs::remove_file(file(book));
}
pub fn lock(secret: &str) -> String {
    util::sealed(secret.as_bytes()).unwrap_or_default().iter().map(|b| format!("{b:02x}")).collect()
}
fn open(secret: &str) -> Option<String> {
    let b: Option<Vec<u8>> = (0..secret.len() / 2).map(|i| u8::from_str_radix(secret.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    String::from_utf8(util::opened(&b?)?).ok()
}
/// Only one program at a time talks to the servers, and only one at a time writes these files.
struct Turn(windows::Win32::Foundation::HANDLE);
impl Turn {
    /// To write something; only for a moment.
    fn pen() -> Turn {
        Self::of(windows::core::w!("Local\\RancorCalendarFiles"))
    }
    fn wait() -> Turn {
        Self::of(windows::core::w!("Local\\RancorCalendar"))
    }
    fn of(name: windows::core::PCWSTR) -> Turn {
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        unsafe {
            let h = CreateMutexW(None, false, name).unwrap_or_default();
            WaitForSingleObject(h, 60_000);
            Turn(h)
        }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

struct Server {
    first: String,
    login: String,
}
impl Server {
    fn new(server: &str, user: &str, pass: &str) -> Server {
        Server { first: server.into(), login: format!("Basic {}", base64(format!("{user}:{pass}").as_bytes())) }
    }
    fn ask(&self, method: &str, url: &str, depth: &str, body: &str) -> Res<(web::Answer, String)> {
        self.send(method, url, &[("Depth", depth), ("Content-Type", "application/xml; charset=utf-8")], body)
    }
    /// The answer, and the address it came from in the end.
    fn send(&self, method: &str, url: &str, more: &[(&str, &str)], body: &str) -> Res<(web::Answer, String)> {
        let mut url = url.to_string();
        for _ in 0..6 {
            if !cal::same_house(&self.first, &url) {
                return Err(Why::Net(format!("The server sends us to {url}")));
            }
            let mut h = vec![("Authorization", self.login.as_str())];
            h.extend_from_slice(more);
            let a = web::ask(method, &url, &h, body).map_err(|e| Why::Net(e.message()))?;
            match a.code {
                301 | 302 | 303 | 307 | 308 if !a.to.is_empty() => url = cal::address(&url, &a.to),
                401 | 403 if method == "PROPFIND" => return Err(Why::Password),
                _ => return Ok((a, url)),
            }
        }
        Err(Why::Net("The server sends us around in circles".into()))
    }
    fn find(&self, url: &str, depth: &str, props: &str) -> Res<(Vec<Found>, String)> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" xmlns:cs=\"http://calendarserver.org/ns/\" xmlns:a=\"http://apple.com/ns/ical/\"><d:prop>{props}</d:prop></d:propfind>"
        );
        let (a, url) = self.ask("PROPFIND", url, depth, &body)?;
        if a.code != 207 {
            return Err(if a.code == 404 || a.code == 405 { Why::Nothing } else { Why::Net(format!("HTTP {}", a.code)) });
        }
        Ok((cal::answers(&a.body), url))
    }
}
fn base64(b: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..4).for_each(|i| s.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }));
    }
    s
}
/// The address where to ask, from what a person types: a name of a service, a server, or an address of mail.
pub fn server(typed: &str) -> String {
    let t = typed.trim().trim_end_matches('/');
    let low = t.to_lowercase();
    let host = low.rsplit('@').next().unwrap_or(&low);
    match host {
        "icloud" | "icloud.com" | "me.com" | "mac.com" | "apple" => "https://caldav.icloud.com/".into(),
        "fastmail" | "fastmail.com" | "fastmail.fm" => "https://caldav.fastmail.com/".into(),
        "mailbox.org" => "https://dav.mailbox.org/".into(),
        "posteo.de" | "posteo.net" | "posteo" => "https://posteo.de:8443/".into(),
        _ if low.starts_with("https://") || low.starts_with("http://") => format!("{t}/"),
        _ => format!("https://{}/", t.rsplit('@').next().unwrap_or(t)),
    }
}
/// Sign in for the first time: where the calendars are, and which.
pub fn sign_in(typed: &str, user: &str, pass: &str) -> Res<(String, Vec<Found>)> {
    let base = server(typed);
    let s = Server::new(&base, user, pass);
    let who = |url: &str| -> Res<(Found, String)> {
        let (v, url) = s.find(url, "0", "<d:current-user-principal/><c:calendar-home-set/><d:resourcetype/>")?;
        v.into_iter().find(|f| !f.principal.is_empty() || !f.home.is_empty() || f.calendar).map(|f| (f, url)).ok_or(Why::Nothing)
    };
    let mut last = Why::Nothing;
    // Where it was typed, where it should be, and where Nextcloud has it.
    let tries = [base.clone(), cal::address(&base, "/.well-known/caldav"), cal::address(&base, "/remote.php/dav/")];
    for t in tries {
        let (f, url) = match who(&t) {
            Ok(x) => x,
            Err(Why::Password) => return Err(Why::Password),
            // Nobody is there at all.
            Err(Why::Net(s)) if !s.starts_with("HTTP") => return Err(Why::Net(s)),
            Err(e) => {
                if last == Why::Nothing {
                    last = e;
                }
                continue;
            }
        };
        let home = if !f.home.is_empty() {
            cal::address(&url, &f.home)
        } else if f.calendar {
            url
        } else {
            let p = cal::address(&url, &f.principal);
            let (v, at) = s.find(&p, "0", "<c:calendar-home-set/>")?;
            match v.into_iter().find(|f| !f.home.is_empty()) {
                Some(f) => cal::address(&at, &f.home),
                None => continue,
            }
        };
        let v = shelf(&s, &home)?;
        if !v.is_empty() {
            return Ok((home, v));
        }
    }
    Err(last)
}
/// The calendars in one place.
fn shelf(s: &Server, home: &str) -> Res<Vec<Found>> {
    let props = "<d:resourcetype/><d:displayname/><a:calendar-color/><cs:getctag/><d:sync-token/><d:current-user-privilege-set/><c:supported-calendar-component-set/>";
    let (v, url) = s.find(home, "1", props)?;
    let ours = v.into_iter().filter(|f| f.calendar && f.events);
    Ok(ours
        .map(|f| Found { href: cal::address(&url, &f.href), name: if f.name.is_empty() { f.href.trim_end_matches('/').rsplit('/').next().unwrap_or("").into() } else { f.name.clone() }, ..f })
        .collect())
}
const COLORS: [u32; 8] = [0x0a84ff, 0xff453a, 0x30d158, 0xff9f0a, 0xbf5af2, 0x64d2ff, 0xff375f, 0xac8e68];
/// Put the calendars of an account into the list; those we have keep what the user chose for them.
pub fn shelve(books: &mut Vec<Book>, account: &str, v: &[Found]) {
    books.retain(|b| b.account != account || v.iter().any(|f| f.href == b.url));
    for f in v {
        match books.iter_mut().find(|b| b.account == account && b.url == f.href) {
            Some(b) => (b.name, b.fixed) = (f.name.clone(), !f.writable),
            None => {
                let color = f.color.unwrap_or(COLORS[(books.len() + 1) % COLORS.len()]);
                let id = util::sha256(format!("{account} {}", f.href).as_bytes())[..16].to_string();
                books.push(Book { id, name: f.name.clone(), color, account: account.into(), url: f.href.clone(), fixed: !f.writable, ..Default::default() });
            }
        }
    }
}
/// `Account::trouble` for a moment, when something was changed here and there at the same time.
pub const CLASH: &str = "clash";
pub fn next_color(n: usize) -> u32 {
    COLORS[n % COLORS.len()]
}
/// Tell the server what was changed here and take over what was changed there. Answers what the user should know.
fn meet(s: &Server, b: &mut Book, ctag: &str) -> Res<Option<Why>> {
    let mut start = things(&b.id);
    let mut v = start.clone();
    let mut lost = None;
    for t in v.iter_mut().filter(|t| t.due != Due::Nothing) {
        let mut h = vec![("Content-Type", "text/calendar; charset=utf-8")];
        h.push(if t.etag.is_empty() { ("If-None-Match", "*") } else { ("If-Match", t.etag.as_str()) });
        let url = cal::address(&b.url, &t.href);
        let (a, _) = if t.due == Due::Send { s.send("PUT", &url, &h, &t.text)? } else { s.send("DELETE", &url, &h[1..], "")? };
        match a.code {
            200..=299 => {
                if t.due == Due::Delete {
                    t.href.clear();
                }
                (t.etag, t.due) = (a.etag, Due::Nothing);
            }
            404 | 410 if t.due == Due::Delete => {
                t.href.clear();
                t.due = Due::Nothing;
            }
            // Somebody was faster. What the server has counts.
            409 | 412 => {
                (t.etag, t.due) = (String::new(), Due::Nothing);
                lost = Some(Why::Net(CLASH.into()));
            }
            c => {
                // This one will never be taken; it must not hold up the others.
                if (400..500).contains(&c) && c != 401 && c != 429 {
                    t.due = Due::Nothing;
                    t.etag.clear();
                }
                lost = Some(Why::Net(format!("HTTP {c}")));
            }
        }
    }
    v.retain(|t| !t.href.is_empty());
    settle(&b.id, &mut start, &mut v);
    let (there, url) = s.find(&b.url, "1", "<d:getetag/><d:resourcetype/>")?;
    let there: Vec<(String, String)> = there.into_iter().filter(|f| !f.etag.is_empty() && !f.calendar && !f.href.ends_with('/')).map(|f| (cal::address(&url, &f.href), f.etag)).collect();
    let want = cal::compare(&mut v, &there);
    for some in want.chunks(40) {
        let from = b.url.find("://").map_or(0, |i| i + 3);
        let hrefs: String = some.iter().map(|h| format!("<d:href>{}</d:href>", h[from..].find('/').map_or("", |i| &h[from + i..]).replace('&', "&amp;"))).collect();
        let body = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><c:calendar-multiget xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:prop><d:getetag/><c:calendar-data/></d:prop>{hrefs}</c:calendar-multiget>");
        let (a, url) = s.ask("REPORT", &b.url, "1", &body)?;
        if a.code != 207 {
            return Err(Why::Net(format!("HTTP {}", a.code)));
        }
        for f in cal::answers(&a.body) {
            let href = cal::address(&url, &f.href);
            v.retain(|t| t.href != href);
            if !f.data.is_empty() {
                v.push(Thing { href, etag: f.etag, text: f.data, due: Due::Nothing });
            }
        }
        settle(&b.id, &mut start, &mut v);
    }
    settle(&b.id, &mut start, &mut v);
    b.ctag = ctag.into();
    Ok(lost)
}
/// Bring everything up to date. Blocks for as long as it takes; says whether something may have changed.
pub fn sync() -> bool {
    let _turn = Turn::wait();
    let (mut books, mut accounts) = (books(), accounts());
    let before = (books.clone(), accounts.clone());
    let mut any = false;
    for a in &mut accounts {
        let Some(pass) = open(&a.secret) else {
            a.trouble = "password".into();
            continue;
        };
        let s = Server::new(&a.home, &a.user, &pass);
        let r = shelf(&s, &a.home).and_then(|v| {
            shelve(&mut books, &a.id, &v);
            let mut lost = None;
            for f in &v {
                let Some(b) = books.iter_mut().find(|b| b.account == a.id && b.url == f.href) else { continue };
                let due = things(&b.id).iter().any(|t| t.due != Due::Nothing);
                if due || f.ctag.is_empty() || f.ctag != b.ctag {
                    any = true;
                    // Our own changes give it a new number; next time it is looked at once more.
                    let l = meet(&s, b, if due { "" } else { &f.ctag })?;
                    lost = lost.or(l);
                }
            }
            Ok(lost)
        });
        a.trouble = match r {
            Ok(None) => String::new(),
            Err(Why::Password) => "password".into(),
            Ok(Some(Why::Net(s))) | Err(Why::Net(s)) => s,
            _ => "nothing".into(),
        };
    }
    for b in books.iter_mut().filter(|b| !b.url.is_empty() && (b.account.is_empty() || b.account == BAR)) {
        if let Some(t) = web::get(&b.url.replacen("webcal://", "https://", 1)).ok().filter(|t| t.contains("BEGIN:VCALENDAR")) {
            // Many tell their name.
            if let Some(n) = t.lines().find_map(|l| l.strip_prefix("X-WR-CALNAME:")).map(str::trim).filter(|n| !n.is_empty() && b.url.contains(&format!("//{}", b.name))) {
                b.name = n.into();
            }
            let new = vec![Thing { text: t, ..Default::default() }];
            if things(&b.id) != new {
                let _pen = Turn::pen();
                let _ = store::save(&file(&b.id), &new);
                any = true;
            }
        }
    }
    // Somebody may have changed the lists meanwhile: what was found out is put into what is there now.
    let now = with_books(|v| {
        v.retain(|b| books.iter().any(|n| n.id == b.id) || !before.0.iter().any(|w| w.id == b.id));
        for n in books {
            match v.iter_mut().find(|b| b.id == n.id) {
                Some(b) => (b.name, b.ctag, b.fixed) = (n.name, n.ctag, n.fixed),
                None if accounts.iter().any(|a| a.id == n.account) && !before.0.iter().any(|w| w.id == n.id) => v.push(n),
                None => {}
            }
        }
    });
    let known = with_accounts(|v| {
        for a in v {
            if let Some(n) = accounts.iter().find(|n| n.id == a.id && n.secret == a.secret) {
                a.trouble = n.trouble.clone();
            }
        }
    });
    any || (now, known) != before
}
/// Everything that happens between two days in the calendars that are shown: the number of the calendar, of the file in it, and the event.
pub fn events(books: &[Book], all: &[Vec<Thing>], from: Date, to: Date) -> Vec<(usize, usize, Event)> {
    let mut v = vec![];
    for (i, b) in books.iter().enumerate().filter(|b| !b.1.hidden) {
        let _ = b;
        for (k, t) in all[i].iter().enumerate().filter(|t| t.1.due != Due::Delete) {
            v.extend(ics::events(&t.text, from, to, &zone::here).into_iter().map(|e| (i, k, e)));
        }
    }
    v
}
/// The file for a plan: a new one, or the old one with what was changed.
pub fn written(p: &Plan, old: Option<(&str, i64)>) -> String {
    let z = zone::own();
    match old {
        Some((t, was)) => cal::change(t, p, was, &z, util::now()),
        None => cal::fresh(p, &z, util::now()),
    }
}
pub fn without(text: &str, at: i64, all_day: bool) -> String {
    cal::skip(text, at, all_day, &zone::own(), util::now(), &zone::here)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn where_to_ask() {
        for (a, b) in
            [("me@icloud.com", "https://caldav.icloud.com/"), ("cloud.home.pl/nc/", "https://cloud.home.pl/nc/"), ("a@b.org", "https://b.org/"), ("http://127.0.0.1:5232", "http://127.0.0.1:5232/")]
        {
            assert_eq!(server(a), b);
        }
        assert_eq!((base64(b"a:bc"), base64(b"ab"), base64(b"")), ("YTpiYw==".into(), "YWI=".into(), String::new()));
    }
    #[test]
    fn zones_of_others() {
        let d = Date::new(2026, 7, 1).at(720);
        assert_eq!(zone::here(d, "UTC"), util::to_local(d));
        assert_eq!(zone::here(d, "Central European Standard Time"), zone::here(d, "Europe/Warsaw"));
        assert_eq!(zone::here(d, "America/New_York") - zone::here(d, "Europe/Warsaw"), 6 * 3600);
        assert_eq!(zone::here(d, "Nowhere"), d);
        assert!(zone::own().name.len() > 2);
    }
}

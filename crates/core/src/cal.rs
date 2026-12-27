//! Calendars that are kept somewhere else: what they answer, and how an event is written so that every other
//! program understands it. What we do not know in an event stays as it is.
use crate::date::{Date, DAY};
use crate::ics::{parted, Zones};
use serde::{Deserialize, Serialize};

/// What the user has filled in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub uid: String,
    pub title: String,
    pub place: String,
    pub note: String,
    /// Local seconds; a whole day ends where the next one begins.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub rule: String,
    pub remind: Option<i64>,
}
/// When the clocks change: month, which week (5 is the last), day of the week from Sunday, minutes.
pub type Change = (u8, u8, u8, i64);
/// The time zone of this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    /// Like `Europe/Warsaw`.
    pub name: String,
    /// Seconds east, in winter and in summer.
    pub winter: i64,
    pub summer: i64,
    pub to_summer: Option<Change>,
    pub to_winter: Option<Change>,
}

/// The moment of a change in a year, in the time that is on the clocks then.
fn change_in((m, week, day, min): Change, year: i32) -> i64 {
    let first = Date::new(year, m, 1);
    let mut d = first.add((day as i64 + 6 - first.weekday() as i64).rem_euclid(7) + (week as i64 - 1) * 7);
    while d.m != m {
        d = d.add(-7);
    }
    d.at(min)
}
impl Zone {
    /// Seconds east at a local time.
    pub fn east(&self, local: i64) -> i64 {
        let (Some(a), Some(b)) = (self.to_summer, self.to_winter) else { return self.winter };
        let y = Date::of(local).y;
        let (a, b) = (change_in(a, y), change_in(b, y));
        // South of the equator the summer goes over New Year.
        let summer = if a < b { local >= a && local < b } else { local >= a || local < b };
        if summer {
            self.summer
        } else {
            self.winter
        }
    }
}
/// A rule says its last day in the time of the world. For us it is a day here.
pub fn until_here(rule: &str, to_local: Zones) -> String {
    let one = |p: &str| {
        let t = crate::ics::stamp(p.strip_prefix("UNTIL=")?.trim(), "", to_local)?.0;
        Some(format!("UNTIL={}T235959Z", &digits(t)[..8]))
    };
    rule.split(';').map(|p| one(p).unwrap_or(p.into())).collect::<Vec<_>>().join(";")
}
fn until_there(rule: &str, all_day: bool, z: &Zone) -> String {
    let one = |p: &str| {
        let day = p.strip_prefix("UNTIL=")?.get(..8)?;
        if all_day {
            return Some(format!("UNTIL={day}"));
        }
        let t = crate::ics::stamp(day, "", &|t, _| t)?.0 + DAY - 1;
        Some(format!("UNTIL={}Z", digits(t - z.east(t))))
    };
    rule.split(';').map(|p| one(p).unwrap_or(p.into())).collect::<Vec<_>>().join(";")
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\n").replace('\n', "\\n")
}
/// Lines may have 75 bytes; the rest goes on below, after a space.
fn fold(l: &str, out: &mut String) {
    let mut n = 0;
    for c in l.chars() {
        if n + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += c.len_utf8();
    }
    out.push_str("\r\n");
}
fn digits(t: i64) -> String {
    let (d, s) = (Date::of(t), t.rem_euclid(DAY));
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}", d.y, d.m, d.d, s / 3600, s / 60 % 60, s % 60)
}
fn moment(name: &str, t: i64, all_day: bool, z: &Zone) -> String {
    if all_day {
        format!("{name};VALUE=DATE:{}", &digits(t)[..8])
    } else {
        format!("{name};TZID={}:{}", z.name, digits(t))
    }
}
fn offset(s: i64) -> String {
    format!("{}{:02}{:02}", if s < 0 { '-' } else { '+' }, s.abs() / 3600, s.abs() / 60 % 60)
}
fn zone(z: &Zone) -> Vec<String> {
    let mut v = vec!["BEGIN:VTIMEZONE".into(), format!("TZID:{}", z.name)];
    let mut part = |kind: &str, from: i64, to: i64, c: Option<Change>| {
        v.push(format!("BEGIN:{kind}"));
        let (m, week, day, _) = c.unwrap_or_default();
        // The first time the rule holds, long ago.
        v.push(format!("DTSTART:{}", digits(c.map_or(0, |c| change_in(c, 1970)))));
        v.push(format!("TZOFFSETFROM:{}", offset(from)));
        v.push(format!("TZOFFSETTO:{}", offset(to)));
        if c.is_some() {
            let name = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"][day as usize % 7];
            v.push(format!("RRULE:FREQ=YEARLY;BYMONTH={m};BYDAY={}{name}", if week >= 5 { -1 } else { week as i32 }));
        }
        v.push(format!("END:{kind}"));
    };
    match (z.to_summer, z.to_winter) {
        (Some(a), Some(b)) => {
            part("DAYLIGHT", z.winter, z.summer, Some(a));
            part("STANDARD", z.summer, z.winter, Some(b));
        }
        _ => part("STANDARD", z.winter, z.winter, None),
    }
    v.push("END:VTIMEZONE".into());
    v
}
/// The lines of an event that are ours to write. `utc`: now.
fn lines(p: &Plan, z: &Zone, utc: i64) -> Vec<String> {
    let mut v = vec![format!("DTSTAMP:{}Z", digits(utc)), format!("LAST-MODIFIED:{}Z", digits(utc)), format!("SUMMARY:{}", escape(&p.title)), moment("DTSTART", p.start, p.all_day, z)];
    v.push(moment("DTEND", p.end.max(p.start + if p.all_day { DAY } else { 0 }), p.all_day, z));
    if !p.place.is_empty() {
        v.push(format!("LOCATION:{}", escape(&p.place)));
    }
    if !p.note.is_empty() {
        v.push(format!("DESCRIPTION:{}", escape(&p.note)));
    }
    if !p.rule.is_empty() {
        v.push(format!("RRULE:{}", until_there(&p.rule, p.all_day, z)));
    }
    v
}
fn bell(p: &Plan) -> Vec<String> {
    let Some(m) = p.remind else { return vec![] };
    ["BEGIN:VALARM", "ACTION:DISPLAY", "DESCRIPTION:Reminder", &format!("TRIGGER:-PT{m}M"), "END:VALARM"].map(String::from).into()
}
fn join(v: impl IntoIterator<Item = String>) -> String {
    let mut out = String::new();
    v.into_iter().for_each(|l| fold(&l, &mut out));
    out
}
/// A new event, as a file of its own.
pub fn fresh(p: &Plan, z: &Zone, utc: i64) -> String {
    let mut v: Vec<String> = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Rancor//Calendar//EN", "CALSCALE:GREGORIAN"].map(String::from).into();
    if !p.all_day {
        v.extend(zone(z));
    }
    v.extend(["BEGIN:VEVENT".into(), format!("UID:{}", p.uid), format!("CREATED:{}Z", digits(utc))]);
    v.extend(lines(p, z, utc));
    v.extend(bell(p));
    v.extend(["END:VEVENT".into(), "END:VCALENDAR".into()]);
    join(v)
}
fn unfolded(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "").lines().map(String::from).collect()
}
fn name(l: &str) -> String {
    l.split([':', ';']).next().unwrap_or("").to_ascii_uppercase()
}
/// The events of a file: where each begins and ends, and whether it is one of a series that was changed.
fn events(v: &[String]) -> Vec<(usize, usize, bool)> {
    let mut out = vec![];
    let mut from = None;
    for (i, l) in v.iter().enumerate() {
        match l.to_ascii_uppercase().as_str() {
            "BEGIN:VEVENT" => from = Some(i),
            "END:VEVENT" => {
                if let Some(a) = from.take() {
                    out.push((a, i, v[a..i].iter().any(|l| name(l) == "RECURRENCE-ID")));
                }
            }
            _ => {}
        }
    }
    out
}
fn moved(l: &str, by: i64) -> String {
    let Some((head, val)) = parted(l) else { return l.into() };
    let one = |s: &str| {
        let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
        let (Some(y), Some(m), Some(d)) = (n(0, 4), n(4, 6), n(6, 8)) else { return s.to_string() };
        let secs = n(9, 11).unwrap_or(0) * 3600 + n(11, 13).unwrap_or(0) * 60 + n(13, 15).unwrap_or(0);
        let new = digits(Date::new(y as i32, m as u8, d as u8).at(0) + secs + by);
        format!("{}{}", &new[..s.len().min(15)], if s.ends_with('Z') { "Z" } else { "" })
    };
    format!("{head}:{}", val.split(',').map(one).collect::<Vec<_>>().join(","))
}
/// The same file with this event changed. `was`: when it, or the first of its series, began before.
pub fn change(text: &str, p: &Plan, was: i64, z: &Zone, utc: i64) -> String {
    let v = unfolded(text);
    let all = events(&v);
    let Some(&(a, b, _)) = all.iter().find(|e| !e.2).or(all.first()) else { return fresh(p, z, utc) };
    let ours = ["DTSTAMP", "LAST-MODIFIED", "SUMMARY", "DTSTART", "DTEND", "DURATION", "LOCATION", "DESCRIPTION", "RRULE", "SEQUENCE", "X-ALT-DESC"];
    let by = p.start - was;
    let mut new = vec![v[a].clone()];
    let (mut deep, mut seq) = (0, 0);
    let mut inside = vec![];
    for l in &v[a + 1..b] {
        let n = name(l);
        if n == "BEGIN" {
            deep += 1;
        }
        if deep > 0 {
            inside.push(l.clone());
            if n == "END" {
                deep -= 1;
                if deep == 0 {
                    // Bells are written anew, everything else in there stays.
                    if !inside[0].eq_ignore_ascii_case("BEGIN:VALARM") {
                        new.append(&mut inside);
                    }
                    inside.clear();
                }
            }
            continue;
        }
        if n == "SEQUENCE" {
            seq = parted(l).and_then(|p| p.1.trim().parse::<i64>().ok()).unwrap_or(0);
        }
        if n == "EXDATE" && !p.all_day {
            new.push(moved(l, by));
        } else if !ours.contains(&n.as_str()) {
            new.push(l.clone());
        }
    }
    new.extend(lines(p, z, utc));
    new.push(format!("SEQUENCE:{}", seq + 1));
    new.extend(bell(p));
    new.push(v[b].clone());
    let mut out: Vec<String> = v[..a].to_vec();
    if !p.all_day && !v.iter().any(|l| l.eq_ignore_ascii_case(&format!("TZID:{}", z.name))) {
        out.extend(zone(z));
    }
    out.extend(new);
    // Those of the series that were changed on their own go along.
    out.extend(v[b + 1..].iter().map(|l| if name(l) == "RECURRENCE-ID" && by != 0 { moved(l, by) } else { l.clone() }));
    join(out)
}
/// One of a series does not take place. `at`: when it would begin. `first`: when the series begins.
pub fn skip(text: &str, at: i64, all_day: bool, z: &Zone, utc: i64, to_local: Zones) -> String {
    let v = unfolded(text);
    let all = events(&v);
    let Some(&(a, b, _)) = all.iter().find(|e| !e.2) else { return text.into() };
    let mut out: Vec<String> = v[..b].iter().enumerate().map(|(i, l)| if i > a && name(l) == "DTSTAMP" { format!("DTSTAMP:{}Z", digits(utc)) } else { l.clone() }).collect();
    // Whoever does not know our time zone is told in the time of the world.
    let known = v[a..b].iter().any(|l| name(l) == "DTSTART" && l.contains(&format!("TZID={}:", z.name)));
    out.push(if all_day || known { moment("EXDATE", at, all_day, z) } else { format!("EXDATE:{}Z", digits(at - z.east(at))) });
    out.push(v[b].clone());
    let mut from = b + 1;
    // If it was changed before, that goes too.
    for &(c, d, _) in all.iter().filter(|e| e.2) {
        let id = v[c..d].iter().find(|l| name(l) == "RECURRENCE-ID").and_then(|l| when(l, to_local));
        if id == Some(at) {
            out.extend_from_slice(&v[from..c]);
            from = d + 1;
        }
    }
    out.extend_from_slice(&v[from..]);
    join(out)
}
fn when(l: &str, to_local: Zones) -> Option<i64> {
    let (head, val) = parted(l)?;
    let zone = head.split(';').find_map(|p| p.strip_prefix("TZID=")).unwrap_or("").trim_matches('"');
    crate::ics::stamp(val, zone, to_local).map(|s| s.0)
}

// What a server says.

/// A piece of XML without its prefixes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    /// What stands in it as `name="…"`.
    pub called: String,
    pub text: String,
    pub kids: Vec<Node>,
}
impl Node {
    pub fn kid(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    /// The first one with this name, however deep.
    pub fn deep(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find_map(|k| if k.name == name { Some(k) } else { k.deep(name) })
    }
    fn words(&self) -> String {
        self.text.trim().to_string()
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e < 12);
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16)).or(n.strip_prefix('#').map(|d| d.parse())).and_then(|r| r.ok()).and_then(char::from_u32),
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}
pub fn xml(s: &str) -> Node {
    let mut open = vec![Node::default()];
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        open.last_mut().unwrap().text += &plain(&rest[..i]);
        rest = &rest[i..];
        if let Some(c) = rest.strip_prefix("<![CDATA[") {
            let end = c.find("]]>").unwrap_or(c.len());
            open.last_mut().unwrap().text += &c[..end];
            rest = c.get(end + 3..).unwrap_or("");
            continue;
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if tag.starts_with('/') {
            if open.len() > 1 {
                let n = open.pop().unwrap();
                open.last_mut().unwrap().kids.push(n);
            }
            continue;
        }
        let name = tag.trim_end_matches('/').split_whitespace().next().unwrap_or("").rsplit(':').next().unwrap_or("").to_string();
        let called = tag.split_once(" name=").and_then(|t| t.1.get(1..)).and_then(|t| t.split(['"', '\'']).next()).unwrap_or("").to_string();
        let n = Node { name, called, ..Default::default() };
        if tag.ends_with('/') {
            open.last_mut().unwrap().kids.push(n);
        } else if open.len() < 60 {
            open.push(n);
        }
    }
    while open.len() > 1 {
        let n = open.pop().unwrap();
        open.last_mut().unwrap().kids.push(n);
    }
    open.pop().unwrap()
}
/// What was found out about one address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub href: String,
    pub etag: String,
    pub data: String,
    pub name: String,
    pub color: Option<u32>,
    pub ctag: String,
    pub calendar: bool,
    /// It takes events, and not only things to do.
    pub events: bool,
    pub writable: bool,
    pub principal: String,
    pub home: String,
    /// The server has no such thing any more.
    pub gone: bool,
}
/// `#RRGGBB` or `#RRGGBBAA`.
fn color(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().strip_prefix('#')?.get(..6)?, 16).ok()
}
/// Everything an answer with many parts says.
pub fn answers(s: &str) -> Vec<Found> {
    let doc = xml(s);
    let Some(m) = doc.deep("multistatus") else { return vec![] };
    let mut v = vec![];
    for r in m.kids.iter().filter(|k| k.name == "response") {
        let mut f = Found { href: r.kid("href").map(Node::words).unwrap_or_default(), events: true, writable: true, ..Default::default() };
        f.gone = r.kid("status").is_some_and(|s| s.text.contains("404"));
        for p in r.kids.iter().filter(|k| k.name == "propstat" && k.kid("status").is_none_or(|s| s.text.contains(" 200"))) {
            for x in p.kid("prop").iter().flat_map(|p| &p.kids) {
                match x.name.as_str() {
                    "getetag" => f.etag = x.words(),
                    "calendar-data" => f.data = x.text.clone(),
                    "displayname" => f.name = x.words(),
                    "calendar-color" => f.color = color(&x.text),
                    "getctag" | "sync-token" if f.ctag.is_empty() || x.name == "getctag" => f.ctag = x.words(),
                    "resourcetype" => f.calendar = x.kid("calendar").is_some(),
                    "supported-calendar-component-set" => f.events = x.kids.is_empty() || x.kids.iter().any(|k| k.called == "VEVENT"),
                    "current-user-privilege-set" => f.writable = ["write", "write-content", "all", "bind"].iter().any(|n| x.deep(n).is_some()),
                    "current-user-principal" => f.principal = x.kid("href").map(Node::words).unwrap_or_default(),
                    "calendar-home-set" => f.home = x.kid("href").map(Node::words).unwrap_or_default(),
                    _ => {}
                }
            }
        }
        v.push(f);
    }
    v
}
/// The address of something, seen from the page that names it.
pub fn address(base: &str, href: &str) -> String {
    if href.starts_with("https://") || href.starts_with("http://") {
        return href.into();
    }
    let from = base.find("://").map_or(0, |i| i + 3);
    let root = base[from..].find('/').map_or(base, |i| &base[..from + i]);
    if href.starts_with('/') {
        format!("{root}{href}")
    } else {
        let dir = base.rfind('/').filter(|i| *i > from).map_or(format!("{root}/"), |i| base[..=i].into());
        dir + href
    }
}
/// May the password for one address also be sent to the other? Only within the same house.
pub fn same_house(a: &str, b: &str) -> bool {
    let host = |s: &str| s.split("://").nth(1).unwrap_or("").split(['/', ':', '?']).next().unwrap_or("").to_lowercase();
    let (a, b) = (host(a), host(b));
    let house = |h: &str| {
        let p: Vec<&str> = h.rsplit('.').collect();
        // `co.uk` and the like are not a house but a street.
        let n = if p.len() > 2 && p[0].len() == 2 && p[1].len() <= 3 { 3 } else { 2 };
        p.into_iter().take(n).map(String::from).collect::<Vec<_>>()
    };
    !a.is_empty() && (a == b || a.parse::<std::net::IpAddr>().is_err() && a.contains('.') && house(&a) == house(&b))
}

/// A calendar we know of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub color: u32,
    /// The account it belongs to; empty for an address that can only be read.
    pub account: String,
    pub url: String,
    pub ctag: String,
    pub hidden: bool,
    pub fixed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub user: String,
    pub server: String,
    /// Where its calendars are.
    pub home: String,
    /// The password, locked by Windows for this user.
    pub secret: String,
    /// What went wrong the last time.
    pub trouble: String,
}
/// What has to be told to the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Due {
    #[default]
    Nothing,
    Send,
    Delete,
}
/// One file of a calendar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thing {
    pub href: String,
    pub etag: String,
    pub text: String,
    pub due: Due,
}
/// What is on the disk now, what a sync began with, and what it wants to write. What the user changed in between stays,
/// but knows what the server has.
pub fn settle(disk: &[Thing], start: &[Thing], new: &[Thing]) -> Vec<Thing> {
    let find = |v: &[Thing], h: &str| v.iter().find(|t| t.href == h).cloned();
    let mut out: Vec<Thing> = vec![];
    for d in disk {
        let (s, n) = (find(start, &d.href), find(new, &d.href));
        if s.as_ref() == Some(d) {
            out.extend(n);
        } else {
            out.push(Thing { etag: n.map_or(String::new(), |n| n.etag), ..d.clone() });
        }
    }
    out.extend(new.iter().filter(|n| !disk.iter().any(|d| d.href == n.href) && !start.iter().any(|s| s.href == n.href)).cloned());
    out
}
/// Write an event, or take it away (`None`), and answer what was there before.
pub fn put(v: &mut Vec<Thing>, href: &str, text: Option<&str>) -> Option<String> {
    let Some(i) = v.iter().position(|t| t.href == href) else {
        v.extend(text.map(|t| Thing { href: href.into(), text: t.into(), due: Due::Send, ..Default::default() }));
        return None;
    };
    let was = (v[i].due != Due::Delete).then(|| v[i].text.clone());
    match text {
        Some(t) => (v[i].text, v[i].due) = (t.into(), Due::Send),
        // The server has never heard of it.
        None if v[i].etag.is_empty() => {
            v.remove(i);
        }
        None => v[i].due = Due::Delete,
    }
    was
}
/// Those of a series that do not take place.
pub fn skipped(text: &str, to_local: Zones) -> Vec<i64> {
    let v = unfolded(text);
    let one = |l: &String| {
        let (head, val) = parted(l)?;
        let zone = head.split(';').find_map(|p| p.strip_prefix("TZID=")).unwrap_or("").trim_matches('"').to_string();
        Some(val.split(',').filter_map(|s| crate::ics::stamp(s, &zone, to_local)).map(|s| s.0).collect::<Vec<_>>())
    };
    v.iter().filter(|l| name(l) == "EXDATE").filter_map(one).flatten().collect()
}
/// What has to be fetched, and what goes, when the server has these now.
pub fn compare(have: &mut Vec<Thing>, there: &[(String, String)]) -> Vec<String> {
    have.retain(|t| t.due != Due::Nothing || there.iter().any(|x| x.0 == t.href));
    there.iter().filter(|x| !have.iter().any(|t| t.href == x.0 && (t.etag == x.1 || t.due != Due::Nothing))).map(|x| x.0.clone()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn nobody_loses_a_change() {
        let t = |h: &str, e: &str, x: &str, due| Thing { href: h.into(), etag: e.into(), text: x.into(), due };
        let start = [t("a", "1", "a", Due::Nothing), t("b", "1", "b", Due::Send), t("c", "1", "c", Due::Nothing), t("x", "1", "x", Due::Nothing)];
        // While the servers were asked: b was changed once more, d is new, x went.
        let disk = [start[0].clone(), t("b", "1", "b2", Due::Send), start[2].clone(), t("d", "", "d", Due::Send)];
        let new = [t("a", "2", "A", Due::Nothing), t("b", "2", "b", Due::Nothing), t("e", "1", "e", Due::Nothing), start[3].clone()];
        assert_eq!(settle(&disk, &start, &new), [new[0].clone(), t("b", "2", "b2", Due::Send), t("d", "", "d", Due::Send), new[2].clone()]);
        let mut v = disk.to_vec();
        assert_eq!((put(&mut v, "a", None), put(&mut v, "d", None), put(&mut v, "n", Some("n"))), (Some("a".into()), Some("d".into()), None));
        assert_eq!(v.iter().map(|t| (t.href.as_str(), t.due)).collect::<Vec<_>>(), [("a", Due::Delete), ("b", Due::Send), ("c", Due::Nothing), ("n", Due::Send)]);
        let z = warsaw();
        let at = |m, d| Date::new(2026, m, d).at(720);
        assert_eq!((z.east(at(3, 28)), z.east(at(3, 29)), z.east(at(10, 24)), z.east(at(10, 25))), (3600, 7200, 7200, 3600));
        assert_eq!(until_there("FREQ=DAILY;UNTIL=20260701T235959Z", false, &z), "FREQ=DAILY;UNTIL=20260701T215959Z");
        assert_eq!(until_there("FREQ=DAILY;UNTIL=20260701T235959Z", true, &z), "FREQ=DAILY;UNTIL=20260701");
        assert_eq!(until_here("FREQ=DAILY;UNTIL=20260701T230000Z", &|t, _| t + 7200), "FREQ=DAILY;UNTIL=20260702T235959Z");
        let p = plan();
        let gone = skip(&fresh(&p, &warsaw(), 0), p.start + 7 * DAY, false, &warsaw(), 0, &|t, _| t);
        assert_eq!(skipped(&gone, &|t, _| t), [p.start + 7 * DAY]);
    }
    use super::*;
    use crate::ics;
    fn warsaw() -> Zone {
        Zone { name: "Europe/Warsaw".into(), winter: 3600, summer: 7200, to_summer: Some((3, 5, 0, 120)), to_winter: Some((10, 5, 0, 180)) }
    }
    fn plan() -> Plan {
        Plan {
            uid: "a@b".into(),
            title: "Zażółć; gęślą, jaźń ".repeat(6).trim().into(),
            place: "Room 1".into(),
            note: "one\ntwo".into(),
            start: Date::new(2026, 12, 28).at(600),
            end: Date::new(2026, 12, 28).at(660),
            rule: "FREQ=WEEKLY".into(),
            remind: Some(15),
            all_day: false,
        }
    }
    fn read(t: &str) -> Vec<ics::Event> {
        ics::events(t, Date::new(2026, 12, 1), Date::new(2027, 1, 20), &|t, z| if z == "Z" { t + 3600 } else { t })
    }
    #[test]
    fn what_is_written_can_be_read() {
        let p = plan();
        let t = fresh(&p, &warsaw(), 0);
        assert!(t.lines().all(|l| l.len() <= 75) && t.contains("RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU") && t.contains("DTSTART:19700329T020000"));
        let v = read(&t);
        assert_eq!(v.len(), 4);
        assert_eq!((v[1].title.as_str(), v[1].place.as_str(), v[1].note.as_str(), v[1].remind), (p.title.as_str(), "Room 1", "one\ntwo", Some(15)));
        assert_eq!((v[1].start, v[1].end, v[1].first), (p.start + 7 * DAY, p.end + 7 * DAY, p.start));
    }
    #[test]
    fn a_change_leaves_the_rest_alone() {
        let old = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a@b\r\nATTENDEE;CN=\"X: Y\":mailto:x@y.z\r\nSEQUENCE:3\r\nSUMMARY:Old\r\nDTSTART:20261228T090000Z\r\nDURATION:PT1H\r\nRRULE:FREQ=WEEKLY\r\nEXDATE:20270104T090000Z\r\nBEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a@b\r\nRECURRENCE-ID:20270111T090000Z\r\nSUMMARY:Late\r\nDTSTART:20270111T150000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let was = Date::new(2026, 12, 28).at(600);
        let p = Plan { start: was + 3600, end: was + 7200, ..plan() };
        let t = change(old, &p, was, &warsaw(), 0);
        assert!(
            t.contains("ATTENDEE;CN=\"X: Y\":mailto:x@y.z")
                && t.contains("SEQUENCE:4")
                && t.contains("EXDATE:20270104T100000Z")
                && t.contains("RECURRENCE-ID:20270111T100000Z")
                && !t.contains("DURATION")
        );
        assert_eq!(t.matches("BEGIN:VALARM").count(), 1);
        let v = read(&t);
        assert_eq!(
            v.iter().map(|e| (Date::of(e.start).key(), crate::date::minutes(e.start))).collect::<Vec<_>>(),
            [("2026-12-28".into(), 660), ("2027-01-11".into(), 960), ("2027-01-18".into(), 660)]
        );
    }
    #[test]
    fn one_of_a_series_goes() {
        let p = plan();
        let t = skip(&fresh(&p, &warsaw(), 0), p.start + 7 * DAY, false, &warsaw(), 0, &|t, _| t);
        assert_eq!(read(&t).iter().map(|e| (e.start - p.start) / DAY).collect::<Vec<_>>(), [0, 14, 21]);
        let whole = Plan { all_day: true, start: Date::new(2026, 12, 28).at(0), end: Date::new(2026, 12, 30).at(0), rule: "FREQ=DAILY;COUNT=3".into(), ..p };
        let t = fresh(&whole, &warsaw(), 0);
        assert!(t.contains("DTSTART;VALUE=DATE:20261228") && t.contains("DTEND;VALUE=DATE:20261230") && !t.contains("VTIMEZONE"));
        assert_eq!(read(&skip(&t, whole.start + DAY, true, &warsaw(), 0, &|t, _| t)).len(), 2);
    }
    #[test]
    fn answers_of_servers() {
        let s = r##"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/dav/calendars/me/work/</d:href><d:propstat><d:prop>
          <d:displayname>Work &amp; more</d:displayname><d:resourcetype><d:collection/><cal:calendar/></d:resourcetype><x1:calendar-color xmlns:x1="http://apple.com/ns/ical/">#FF2968FF</x1:calendar-color>
          <cs:getctag>c1</cs:getctag><cal:supported-calendar-component-set><cal:comp name="VTODO"/></cal:supported-calendar-component-set><d:current-user-privilege-set><d:privilege><d:read/></d:privilege></d:current-user-privilege-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
          <d:propstat><d:prop><d:getetag/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response>
          <response><href>/x.ics</href><propstat><prop><getetag>"1"</getetag><C:calendar-data><![CDATA[BEGIN:VCALENDAR
END:VCALENDAR]]></C:calendar-data></prop><status>HTTP/1.1 200 OK</status></propstat></response></d:multistatus>"##;
        let v = answers(s);
        assert_eq!((v[0].name.as_str(), v[0].color, v[0].ctag.as_str(), v[0].calendar, v[0].writable), ("Work & more", Some(0xff2968), "c1", true, false));
        assert!(!v[0].events && v[1].events);
        assert_eq!((v[1].href.as_str(), v[1].etag.as_str(), v[1].data.lines().count()), ("/x.ics", "\"1\"", 2));
        for bad in ["", "<", "<a><b", "<multistatus><response>", "&#xffffffff;<a>&lt"] {
            answers(bad);
        }
    }
    #[test]
    fn addresses() {
        assert_eq!(address("https://a.b/c/d/", "/x/"), "https://a.b/x/");
        assert_eq!(address("https://a.b/c/d/", "e.ics"), "https://a.b/c/d/e.ics");
        assert_eq!(address("https://a.b", "https://c.d/x"), "https://c.d/x");
        assert!(same_house("https://caldav.icloud.com/", "https://p52-caldav.icloud.com:443/1") && same_house("http://127.0.0.1:80/", "http://127.0.0.1:81/x"));
        assert!(
            !same_house("https://caldav.icloud.com/", "https://icloud.com.evil.net/") && !same_house("https://a.co.uk/", "https://b.co.uk/") && !same_house("http://127.0.0.1/", "http://9.0.0.1/")
        );
    }
    #[test]
    fn only_what_is_new_is_fetched() {
        let t = |h: &str, e: &str, due| Thing { href: h.into(), etag: e.into(), due, ..Default::default() };
        let mut have = vec![t("a", "1", Due::Nothing), t("b", "1", Due::Nothing), t("c", "1", Due::Send), t("d", "1", Due::Nothing), t("new", "", Due::Send)];
        let there = [("a", "1"), ("b", "2"), ("c", "2"), ("e", "1")].map(|x| (x.0.to_string(), x.1.to_string()));
        assert_eq!(compare(&mut have, &there), ["b", "e"]);
        assert_eq!(have.iter().map(|t| t.href.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "new"]);
    }
}

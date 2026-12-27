//! Reads calendars in iCalendar form and lists what happens between two days.
use crate::date::{Date, DAY};
use crate::order::Order as _;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub title: String,
    pub place: String,
    /// Local seconds.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub uid: String,
    pub note: String,
    /// When the first of those that repeat begins; for all others the same as `start`.
    pub first: i64,
    /// How it repeats, as the format writes it.
    pub rule: String,
    /// Minutes before it, if somebody wants to be told.
    pub remind: Option<i64>,
    /// It was changed on its own: when it would take place as one of its series.
    pub instead: Option<i64>,
}

#[derive(Default, Clone)]
struct Raw {
    title: String,
    place: String,
    note: String,
    remind: Option<i64>,
    long: Option<i64>,
    start: Option<(i64, bool)>,
    end: Option<i64>,
    rule: String,
    skip: Vec<i64>,
    recurrence_id: Option<i64>,
    uid: String,
    cancelled: bool,
}

/// A line in front of its value and after it. A name in quotes may hold a colon.
pub fn parted(l: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = l.bytes().position(|b| {
        quoted ^= b == b'"';
        b == b':' && !quoted
    })?;
    Some((&l[..at], &l[at + 1..]))
}
fn unescape_lines(s: &str) -> String {
    s.split("\\n").flat_map(|p| p.split("\\N")).map(unescape).collect::<Vec<_>>().join("\n").trim().into()
}
fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim().to_string()
}

/// Turns the time of a zone into that of this place. The zone is `Z` for the time of the world, else a name like `Europe/Warsaw`.
pub type Zones<'a> = &'a dyn Fn(i64, &str) -> i64;
/// `-PT15M`, `P1D`, `PT1H30M` in seconds.
fn span(v: &str) -> Option<i64> {
    let (minus, v) = v.strip_prefix('-').map_or((false, v.trim_start_matches('+')), |v| (true, v));
    let (mut sum, mut n, mut any) = (0i64, 0i64, false);
    for c in v.strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                n = n.checked_mul(10)?.checked_add(c as i64 - 48)?;
                continue;
            }
            'T' => continue,
            'W' => 7 * DAY,
            'D' => DAY,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        sum = sum.checked_add(n.checked_mul(unit)?)?;
        (n, any) = (0, true);
    }
    any.then_some(if minus { -sum } else { sum })
}
/// `20261224T150000Z`, `20261224T150000`, `20261224`. Returns local seconds and "is a whole day".
pub(crate) fn stamp(v: &str, zone: &str, to_local: Zones) -> Option<(i64, bool)> {
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let d = Date::new(n(0, 4)? as i32, n(4, 6)? as u8, n(6, 8)? as u8);
    if !(1..=12).contains(&d.m) || d.d == 0 || d.d > d.month_len() {
        return None;
    }
    if v.len() < 15 {
        return Some((d.days() * DAY, true));
    }
    let t = d.days() * DAY + n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15)?;
    let zone = if v.ends_with('Z') { "Z" } else { zone };
    Some((if zone.is_empty() { t } else { to_local(t, zone) }, false))
}

/// Everything touching `from..to` (days, `to` excluded).
pub fn events(text: &str, from: Date, to: Date, to_local: Zones) -> Vec<Event> {
    let unfolded = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut raws: Vec<Raw> = Vec::new();
    let mut cur: Option<Raw> = None;
    let mut nested = 0;
    let mut bell = false;
    for line in unfolded.lines() {
        let Some((head, val)) = parted(line) else { continue };
        let zone = head.split(';').find_map(|p| p.strip_prefix("TZID=")).unwrap_or("").trim_matches('"');
        let name = head.split(';').next().unwrap_or("").to_ascii_uppercase();
        match (name.as_str(), val) {
            ("BEGIN", "VEVENT") => cur = Some(Raw::default()),
            ("END", "VEVENT") => raws.extend(cur.take()),
            ("BEGIN", v) if cur.is_some() => (nested, bell) = (nested + 1, v == "VALARM"),
            ("END", _) if cur.is_some() => (nested, bell) = (nested - 1, false),
            _ => {}
        }
        if let Some(r) = cur.as_mut().filter(|r| bell && name == "TRIGGER" && r.remind.is_none()) {
            r.remind = span(val).map(|s| -s / 60).filter(|m| *m >= 0);
        }
        let Some(r) = cur.as_mut().filter(|_| nested == 0) else { continue };
        match name.as_str() {
            "SUMMARY" => r.title = unescape(val),
            "LOCATION" => r.place = unescape(val),
            "DESCRIPTION" => r.note = unescape_lines(val),
            "DURATION" => r.long = span(val),
            "DTSTART" => r.start = stamp(val, zone, to_local),
            "DTEND" => r.end = stamp(val, zone, to_local).map(|s| s.0),
            "RRULE" => r.rule = val.to_string(),
            "EXDATE" => r.skip.extend(val.split(',').filter_map(|v| stamp(v, zone, to_local)).map(|s| s.0)),
            "RECURRENCE-ID" => r.recurrence_id = stamp(val, zone, to_local).map(|s| s.0),
            "UID" => r.uid = val.to_string(),
            "STATUS" => r.cancelled = val.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    let moved: Vec<(String, i64)> = raws.iter().filter_map(|r| r.recurrence_id.map(|t| (r.uid.clone(), t))).collect();
    let (lo, hi) = (from.days() * DAY, to.days() * DAY);
    let mut out = Vec::new();
    for r in &raws {
        let Some((start, all_day)) = r.start else { continue };
        if r.cancelled {
            continue;
        }
        let len = (r.end.unwrap_or(start + r.long.unwrap_or(if all_day { DAY } else { 0 })) - start).max(0);
        let mut push = |s: i64| {
            let gone = r.skip.contains(&s) || r.recurrence_id.is_none() && moved.iter().any(|m| m.0 == r.uid && m.1 == s);
            if !gone && s < hi && (s + len > lo || s >= lo) {
                out.push(Event {
                    title: r.title.clone(),
                    place: r.place.clone(),
                    start: s,
                    end: s + len,
                    all_day,
                    uid: r.uid.clone(),
                    note: r.note.clone(),
                    first: if r.recurrence_id.is_some() { s } else { start },
                    rule: crate::cal::until_here(&r.rule, to_local),
                    remind: r.remind,
                    instead: r.recurrence_id,
                });
            }
        };
        if r.rule.is_empty() || r.recurrence_id.is_some() {
            push(start);
        } else {
            repeat(&r.rule, start, lo - len, hi, to_local, &mut push);
        }
    }
    out.order_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    out
}

/// Every time something that repeats begins, between two moments.
pub fn repeat(rule: &str, start: i64, lo: i64, hi: i64, to_local: Zones, push: &mut dyn FnMut(i64)) {
    let get = |k: &str| rule.split(';').find_map(|p| p.split_once('=').filter(|x| x.0 == k).map(|x| x.1));
    let step = get("INTERVAL").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let mut left = get("COUNT").and_then(|v| v.parse::<i64>().ok()).unwrap_or(i64::MAX);
    let until = get("UNTIL").and_then(|v| stamp(v, "", to_local)).map(|(t, day)| if day { t + DAY - 1 } else { t }).unwrap_or(i64::MAX);
    let (d0, tod) = (Date::of(start), start.rem_euclid(DAY));
    let names = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let by: Vec<(i64, usize)> = get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|x| {
                    let (n, d) = x.split_at_checked(x.len().checked_sub(2)?)?;
                    Some((n.parse().unwrap_or(0), names.iter().position(|m| *m == d)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let freq = get("FREQ").unwrap_or("");
    let mut emit = |d: Date| -> bool {
        let t = d.days() * DAY + tod;
        if t < start {
            return true;
        }
        if t > until || t >= hi || left <= 0 {
            return false;
        }
        left -= 1;
        if t >= lo {
            push(t);
        }
        true
    };
    // Bounded: 200 years of daily events.
    for i in 0..73_000i64 {
        let k = i * step;
        let go = match freq {
            "DAILY" => emit(d0.add(k)),
            "WEEKLY" if by.is_empty() => emit(d0.add(7 * k)),
            "WEEKLY" => {
                let mon = d0.week_start(true).add(7 * k);
                let mut days: Vec<usize> = by.iter().map(|b| b.1).collect();
                days.order();
                days.into_iter().all(|w| emit(mon.add(w as i64)))
            }
            "MONTHLY" => {
                let first = Date { d: 1, ..d0 }.add_months(k as i32);
                if by.is_empty() {
                    let d = Date { d: d0.d, ..first };
                    if d.d <= first.month_len() {
                        emit(d)
                    } else {
                        first.days() * DAY < hi
                    }
                } else {
                    let len = first.month_len() as i64;
                    let weekday = first.weekday();
                    // Visit each matching date once, in order, before applying COUNT and UNTIL.
                    (0..len)
                        .filter(|&day| {
                            let w = (weekday + day as usize) % 7;
                            let nth = day / 7 + 1;
                            let from_end = -((len - 1 - day) / 7 + 1);
                            by.iter().any(|&(n, weekday)| w == weekday && (n == 0 || n == nth || n == from_end))
                        })
                        .all(|day| emit(first.add(day)))
                }
            }
            "YEARLY" => {
                let d = Date { y: d0.y + k as i32, ..d0 };
                if d.d <= d.month_len() {
                    emit(d)
                } else {
                    true
                }
            }
            _ => {
                emit(d0);
                false
            }
        };
        if !go {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(body: &str, from: Date, days: i64) -> Vec<(String, String)> {
        let t = format!("BEGIN:VCALENDAR\r\n{}\r\nEND:VCALENDAR", body.replace('\n', "\r\n"));
        events(&t, from, from.add(days), &|u, z| if z == "Z" { u + 3600 } else { u })
            .into_iter()
            .map(|e| (e.title, format!("{} {}", Date::of(e.start).key(), crate::date::clock(crate::date::minutes(e.start), true))))
            .collect()
    }
    #[test]
    fn single_folded_and_utc() {
        let r = list("BEGIN:VEVENT\nSUMMARY:Design\\, rev\n iew\nDTSTART:20261224T130000Z\nDTEND:20261224T140000Z\nBEGIN:VALARM\nSUMMARY:no\nEND:VALARM\nEND:VEVENT", Date::new(2026, 12, 24), 1);
        assert_eq!(r, [("Design, review".to_string(), "2026-12-24 14:00".to_string())]);
    }
    #[test]
    fn weekly_with_exceptions_and_moves() {
        let r = list(
            "BEGIN:VEVENT\nUID:a\nSUMMARY:Standup\nDTSTART;TZID=Europe/Warsaw:20261130T093000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\nEXDATE;TZID=Europe/Warsaw:20261225T093000\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261223T093000\nSUMMARY:Standup late\nDTSTART:20261223T110000\nEND:VEVENT",
            Date::new(2026, 12, 21), 7);
        assert_eq!(r.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["2026-12-21 9:30", "2026-12-23 11:00"]);
    }
    #[test]
    fn zones_bells_and_lengths() {
        let t = "BEGIN:VEVENT\nUID:u\nSUMMARY:Call\nDESCRIPTION:one\\ntwo\nDTSTART;TZID=\"America/New_York\":20261224T090000\nDURATION:PT1H30M\nBEGIN:VALARM\nTRIGGER:-PT10M\nEND:VALARM\nEND:VEVENT";
        let v = events(t, Date::new(2026, 12, 24), Date::new(2026, 12, 25), &|t, z| if z == "America/New_York" { t + 6 * 3600 } else { t });
        assert_eq!((v[0].start, v[0].end - v[0].start, v[0].remind), (Date::new(2026, 12, 24).at(900), 5400, Some(10)));
        assert_eq!((v[0].note.as_str(), v[0].uid.as_str(), v[0].first), ("one\ntwo", "u", v[0].start));
        assert_eq!((span("P1D"), span("-P1W"), span("PT"), span("1D"), span("P99999999999999999999D")), (Some(DAY), Some(-7 * DAY), None, None, None));
    }
    #[test]
    fn rules() {
        let one =
            |rule: &str, start: &str, from: Date, days| list(&format!("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:{start}\nRRULE:{rule}\nEND:VEVENT"), from, days).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(one("FREQ=DAILY;COUNT=3", "20261224T100000", Date::new(2026, 12, 20), 30).len(), 3);
        assert_eq!(one("FREQ=DAILY;INTERVAL=2;UNTIL=20261230", "20261224T100000", Date::new(2026, 12, 20), 30).len(), 4);
        assert_eq!(one("FREQ=MONTHLY;BYDAY=-1FR", "20261127T100000", Date::new(2026, 12, 1), 31), ["2026-12-25 10:00"]);
        assert_eq!(one("FREQ=MONTHLY;BYDAY=2TU", "20261110T100000", Date::new(2026, 12, 1), 31), ["2026-12-08 10:00"]);
        assert_eq!(one("FREQ=MONTHLY", "20260131T100000", Date::new(2026, 3, 1), 31), ["2026-03-31 10:00"]);
        assert_eq!(one("FREQ=YEARLY", "19900315", Date::new(2027, 3, 1), 31), ["2027-03-15 0:00"]);
        assert_eq!(one("FREQ=SECONDLY", "20261224T100000", Date::new(2026, 12, 24), 1).len(), 1);
    }
    #[test]
    fn monthly_plain_weekdays_include_every_match() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261207T090000\nRRULE:FREQ=MONTHLY;BYDAY=MO;COUNT=5\nEND:VEVENT", Date::new(2026, 12, 1), 50);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-12-07 9:00", "2026-12-14 9:00", "2026-12-21 9:00", "2026-12-28 9:00", "2027-01-04 9:00",]);
    }
    #[test]
    fn monthly_weekdays_are_counted_in_date_order() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261207T090000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR,1MO;COUNT=3\nEND:VEVENT", Date::new(2026, 12, 1), 62);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-12-07 9:00", "2026-12-25 9:00", "2027-01-04 9:00"]);
    }
    #[test]
    fn monthly_overlapping_weekdays_count_once() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20260803T090000\nRRULE:FREQ=MONTHLY;BYDAY=1MO,-5MO;COUNT=3\nEXDATE:20260907T090000\nEND:VEVENT", Date::new(2026, 8, 1), 92);
        assert_eq!(r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-08-03 9:00", "2026-10-05 9:00"]);
    }
    #[test]
    fn monthly_weekdays_respect_start_and_until() {
        let r = list("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20261209T090000\nRRULE:FREQ=MONTHLY;BYDAY=WE,MO;UNTIL=20270104T090000\nEND:VEVENT", Date::new(2026, 12, 1), 45);
        assert_eq!(
            r.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(),
            ["2026-12-09 9:00", "2026-12-14 9:00", "2026-12-16 9:00", "2026-12-21 9:00", "2026-12-23 9:00", "2026-12-28 9:00", "2026-12-30 9:00", "2027-01-04 9:00",]
        );
    }
    #[test]
    fn garbage_is_harmless() {
        assert!(events("BEGIN:VEVENT\nDTSTART:2026\nDTSTART:ąąąąąąąąąąąą\nRRULE:FREQ=WEEKLY;BYDAY=X\nRRULE:FREQ=WEEKLY;BYDAY=€\nEND:VEVENT", Date::new(2026, 1, 1), Date::new(2026, 2, 1), &|x, _| x)
            .is_empty());
    }
}

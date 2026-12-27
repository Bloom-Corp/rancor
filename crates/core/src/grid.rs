//! How a calendar puts its events on a page, and how something repeats, in the words of a person.
use crate::date::{Date, DAY};
use crate::order::Order as _;

/// Things of one day that overlap stand side by side: which column, of how many, and how many it may fill.
pub fn columns(v: &[(i64, i64)]) -> Vec<(usize, usize, usize)> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.order_key(|&i| (v[i].0, std::cmp::Reverse(v[i].1)));
    let mut out = vec![(0, 1, 1); v.len()];
    // Those that hang together share the width.
    let mut group: Vec<usize> = vec![];
    let mut end = i64::MIN;
    let close = |g: &mut Vec<usize>, out: &mut Vec<(usize, usize, usize)>| {
        let n = g.iter().map(|&i| out[i].0 + 1).max().unwrap_or(1);
        for &i in g.iter() {
            // Is there nothing beside it, it may be wider.
            let free = (out[i].0 + 1..n).take_while(|c| !g.iter().any(|&j| out[j].0 == *c && v[j].0 < v[i].1 && v[i].0 < v[j].1)).count();
            (out[i].1, out[i].2) = (n, 1 + free);
        }
        g.clear();
    };
    for i in order {
        if v[i].0 >= end {
            close(&mut group, &mut out);
        }
        let taken: Vec<usize> = group.iter().filter(|&&j| v[j].1 > v[i].0).map(|&j| out[j].0).collect();
        out[i].0 = (0..).find(|c| !taken.contains(c)).unwrap();
        end = if group.is_empty() { v[i].1 } else { end.max(v[i].1) };
        group.push(i);
    }
    close(&mut group, &mut out);
    out
}

/// A bar over one or more days of a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub i: usize,
    pub from: usize,
    pub len: usize,
    pub lane: usize,
    /// It began before this row, or goes on after it.
    pub before: bool,
    pub after: bool,
}
/// Put things that last from one day up to another (without it) into the lanes of a row that begins on a day.
/// They come in the order in which they should stand.
pub fn lanes(v: &[(Date, Date)], start: Date, days: usize) -> Vec<Bar> {
    let mut used: Vec<Vec<bool>> = vec![];
    let mut out = vec![];
    let (a, b) = (start.days(), start.days() + days as i64);
    for (i, (f, t)) in v.iter().enumerate() {
        let (f, t) = (f.days(), t.days().max(f.days() + 1));
        if t <= a || f >= b {
            continue;
        }
        let (from, to) = ((f.max(a) - a) as usize, (t.min(b) - a) as usize);
        let lane = (0..).find(|&l| used.get(l).is_none_or(|u: &Vec<bool>| !u[from..to].iter().any(|x| *x))).unwrap();
        if lane == used.len() {
            used.push(vec![false; days]);
        }
        used[lane][from..to].fill(true);
        out.push(Bar { i, from, len: to - from, lane, before: f < a, after: t > b });
    }
    out
}
/// The days something takes, the second without itself.
pub fn days(start: i64, end: i64) -> (Date, Date) {
    let a = Date::of(start);
    // What ends at midnight does not belong to the next day.
    (a, Date::of((end - 1).max(start)).add(1))
}
/// The number of the week, as in most of Europe: the first is the one with the fourth of January.
pub fn week(d: Date) -> i64 {
    let thursday = d.week_start(true).add(3);
    (thursday.days() - Date::new(thursday.y, 1, 1).days()) / 7 + 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Often {
    Day,
    Weekday,
    Week,
    Month,
    Year,
}
/// Something that repeats in a way we can show and change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub often: Often,
    pub every: u32,
    /// The last day.
    pub until: Option<Date>,
}
impl Rule {
    pub fn new(often: Often, every: u32) -> Rule {
        Rule { often, every, until: None }
    }
    /// `None`: it repeats in another way, and that has to stay as it is.
    pub fn read(s: &str, start: Date) -> Option<Rule> {
        let mut r = Rule::new(Often::Day, 1);
        let mut weekdays = false;
        for (k, v) in s.split(';').filter_map(|p| p.split_once('=')) {
            match k {
                "FREQ" => {
                    r.often = match v {
                        "DAILY" => Often::Day,
                        "WEEKLY" => Often::Week,
                        "MONTHLY" => Often::Month,
                        "YEARLY" => Often::Year,
                        _ => return None,
                    }
                }
                "INTERVAL" => r.every = v.parse().ok()?,
                "UNTIL" => r.until = Some(Date::new(v.get(..4)?.parse().ok()?, v.get(4..6)?.parse().ok()?, v.get(6..8)?.parse().ok()?)),
                "WKST" => {}
                "BYDAY" if v == "MO,TU,WE,TH,FR" => weekdays = true,
                // That is the day it is on anyway.
                "BYDAY" if v == NAMES[start.weekday()] => {}
                "BYMONTHDAY" if v.parse() == Ok(start.d) => {}
                "BYMONTH" if v.parse() == Ok(start.m) => {}
                _ => return None,
            }
        }
        match (weekdays, r.often) {
            (true, Often::Week) if r.every == 1 => r.often = Often::Weekday,
            (true, _) => return None,
            _ => {}
        }
        Some(r)
    }
    pub fn write(&self) -> String {
        let mut s = match self.often {
            Often::Day => "FREQ=DAILY",
            Often::Weekday => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            Often::Week => "FREQ=WEEKLY",
            Often::Month => "FREQ=MONTHLY",
            Often::Year => "FREQ=YEARLY",
        }
        .to_string();
        if self.every > 1 {
            s += &format!(";INTERVAL={}", self.every);
        }
        match self.until {
            Some(d) => until(&s, d),
            None => s,
        }
    }
}
const NAMES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
/// The same, but it ends with this day.
pub fn until(rule: &str, last: Date) -> String {
    let mut v: Vec<&str> = rule.split(';').filter(|p| !p.starts_with("UNTIL=") && !p.starts_with("COUNT=")).collect();
    let end = format!("UNTIL={:04}{:02}{:02}T235959Z", last.y, last.m, last.d);
    v.push(&end);
    v.join(";")
}
/// A series that is moved by some days repeats on other days of the week.
pub fn moved(rule: &str, by: i64) -> String {
    let one = |d: &str| {
        let (n, name) = d.split_at(d.len().saturating_sub(2));
        // "The second Tuesday" cannot be moved like that.
        NAMES.iter().position(|x| *x == name).filter(|_| n.is_empty()).map_or(d.to_string(), |i| NAMES[(i as i64 + by).rem_euclid(7) as usize].into())
    };
    rule.split(';').map(|p| p.strip_prefix("BYDAY=").map_or(p.to_string(), |v| format!("BYDAY={}", v.split(',').map(one).collect::<Vec<_>>().join(",")))).collect::<Vec<_>>().join(";")
}
/// The nearest quarter of an hour.
pub fn quarter(t: i64) -> i64 {
    (t + 450).div_euclid(900) * 900
}
/// The first address of a page in a text.
pub fn link(s: &str) -> Option<&str> {
    let a = s.find("https://")?;
    let t = &s[a..];
    let end = t.find(|c: char| c.is_whitespace() || "<>\"'".contains(c)).unwrap_or(t.len());
    Some(t[..end].trim_end_matches(['.', ',', ')', ';'])).filter(|t| t.len() > 11)
}
/// All days of a month and those around it that fill its weeks.
pub fn month(d: Date, monday: bool) -> (Date, usize) {
    let first = Date::new(d.y, d.m, 1);
    let start = first.week_start(monday);
    (start, ((first.days() - start.days() + first.month_len() as i64) as usize).div_ceil(7))
}
/// How long something is at least drawn.
pub const LEAST: i64 = 25 * 60;
pub fn shown(start: i64, end: i64) -> (i64, i64) {
    (start, end.max(start + LEAST))
}
/// A day of the week later or earlier.
pub fn whole_days(a: i64, b: i64) -> i64 {
    b.div_euclid(DAY) - a.div_euclid(DAY)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn side_by_side() {
        // Two at the same time, one after them, and one beside a long one.
        assert_eq!(columns(&[(0, 10), (0, 10), (10, 20)]), [(0, 2, 1), (1, 2, 1), (0, 1, 1)]);
        assert_eq!(columns(&[(0, 100), (10, 20), (10, 20), (50, 60)]), [(0, 3, 1), (1, 3, 1), (2, 3, 1), (1, 3, 2)]);
        assert!(columns(&[]).is_empty());
    }
    #[test]
    fn bars_do_not_touch() {
        let d = |n| Date::new(2026, 12, n);
        let v = [(d(5), d(9)), (d(7), d(8)), (d(9), d(20)), (d(20), d(21))];
        let b = lanes(&v, d(7), 7);
        assert_eq!(b.iter().map(|b| (b.i, b.from, b.len, b.lane, b.before, b.after)).collect::<Vec<_>>(), [(0, 0, 2, 0, true, false), (1, 0, 1, 1, false, false), (2, 2, 5, 0, false, true)]);
        assert_eq!(days(d(7).at(600), d(8).at(0)), (d(7), d(8)));
        assert_eq!(days(d(7).at(600), d(7).at(600)), (d(7), d(8)));
        assert_eq!((week(d(28)), week(Date::new(2027, 1, 3)), week(Date::new(2027, 1, 4))), (53, 53, 1));
        assert_eq!(month(d(5), true), (Date::new(2026, 11, 30), 5));
    }
    #[test]
    fn how_it_repeats() {
        let d = Date::new(2026, 12, 28);
        for r in [Rule::new(Often::Day, 1), Rule::new(Often::Weekday, 1), Rule::new(Often::Week, 2), Rule { until: Some(d.add(30)), ..Rule::new(Often::Month, 1) }] {
            assert_eq!(Rule::read(&r.write(), d), Some(r));
        }
        assert_eq!(Rule::read("FREQ=WEEKLY;WKST=SU;BYDAY=MO", d), Some(Rule::new(Often::Week, 1)));
        assert_eq!(Rule::read("FREQ=WEEKLY;BYDAY=MO,WE", d), None);
        assert_eq!(until("FREQ=WEEKLY;COUNT=4;BYDAY=MO", d), "FREQ=WEEKLY;BYDAY=MO;UNTIL=20261228T235959Z");
        assert_eq!(moved("FREQ=WEEKLY;BYDAY=MO,SU", 2), "FREQ=WEEKLY;BYDAY=WE,TU");
        assert_eq!(moved("FREQ=MONTHLY;BYDAY=2TU", 2), "FREQ=MONTHLY;BYDAY=2TU");
    }
    #[test]
    fn small_things() {
        assert_eq!(link("Zoom: https://us02.zoom.us/j/1?x=2, see you"), Some("https://us02.zoom.us/j/1?x=2"));
        assert_eq!(link("nothing"), None);
        assert_eq!((quarter(1000), quarter(1400)), (900, 1800));
    }
}

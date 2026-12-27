//! Alarms, timers and a stopwatch: when each of them is due, and what it says. Times are local seconds.
use crate::date::Date;
use serde::{Deserialize, Serialize};

pub const DAY: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    pub id: u32,
    /// Minutes since midnight.
    pub at: i64,
    /// Bit 0 is Monday. None of them: only once.
    pub days: u8,
    pub name: String,
    pub on: bool,
    /// Which of the sounds.
    pub sound: usize,
}
impl Default for Alarm {
    fn default() -> Self {
        Alarm { id: 0, at: 7 * 60, days: 0, name: String::new(), on: true, sound: 0 }
    }
}
impl Alarm {
    /// The next moment it rings after `now`.
    pub fn next(&self, now: i64) -> Option<i64> {
        if !self.on {
            return None;
        }
        let today = Date::of(now);
        (0..=7).map(|d| today.add(d)).filter(|d| self.days == 0 || self.days & (1 << d.weekday()) != 0).map(|d| d.at(self.at)).find(|t| *t > now)
    }
    pub fn rings_on(&self, day: usize) -> bool {
        self.days & (1 << day) != 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timer {
    pub id: u32,
    pub name: String,
    /// How long it was set to.
    pub secs: i64,
    /// When it is over, as long as it runs.
    pub ends: Option<i64>,
    /// What is left, as long as it does not.
    pub left: i64,
}
impl Timer {
    pub fn left(&self, now: i64) -> i64 {
        self.ends.map_or(self.left, |e| (e - now).max(0))
    }
    pub fn toggle(&mut self, now: i64) {
        match self.ends.take() {
            Some(e) => self.left = (e - now).max(0),
            None => self.ends = Some(now + if self.left > 0 { self.left } else { self.secs }),
        }
    }
    pub fn reset(&mut self) {
        (self.ends, self.left) = (None, self.secs);
    }
}

/// In thousandths, as a stopwatch counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    /// When it was started, while it runs.
    pub since: Option<i64>,
    pub before: i64,
    /// What it stood at when a lap ended.
    pub laps: Vec<i64>,
}
impl Watch {
    pub fn at(&self, now: i64) -> i64 {
        self.before + self.since.map_or(0, |s| (now - s).max(0))
    }
    pub fn toggle(&mut self, now: i64) {
        match self.since.take() {
            Some(s) => self.before += (now - s).max(0),
            None => self.since = Some(now),
        }
    }
    pub fn lap(&mut self, now: i64) {
        self.laps.push(self.at(now));
    }
    /// How long each lap took, the last one first.
    pub fn each(&self) -> Vec<(usize, i64)> {
        let mut v: Vec<(usize, i64)> = self.laps.iter().enumerate().map(|(i, t)| (i + 1, t - if i == 0 { 0 } else { self.laps[i - 1] })).collect();
        v.reverse();
        v
    }
    /// The quickest and the slowest lap, once there are enough to compare.
    pub fn ends(&self) -> Option<(usize, usize)> {
        let v = self.each();
        (v.len() > 2).then(|| (v.iter().min_by_key(|l| l.1).unwrap().0, v.iter().max_by_key(|l| l.1).unwrap().0))
    }
}
/// `03:07.25`, `1:03:07.25`.
pub fn fine(ms: i64) -> String {
    let (s, c) = (ms / 1000, ms % 1000 / 10);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{c:02}")
    } else {
        format!("{m:02}:{s:02}.{c:02}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clocks {
    pub places: Vec<String>,
    pub alarms: Vec<Alarm>,
    pub timers: Vec<Timer>,
    pub watch: Watch,
}
impl Clocks {
    pub fn free_id(&self) -> u32 {
        self.alarms.iter().map(|a| a.id).chain(self.timers.iter().map(|t| t.id)).max().unwrap_or(0) + 1
    }
    /// The next alarm of all.
    pub fn next(&self, now: i64) -> Option<(&Alarm, i64)> {
        self.alarms.iter().filter_map(|a| Some((a, a.next(now)?))).min_by_key(|a| a.1)
    }
    /// Take what has rung out of the way: a timer stands at its beginning again, an alarm for once is off.
    pub fn rung(&mut self, id: u32) {
        if let Some(t) = self.timers.iter_mut().find(|t| t.id == id) {
            t.reset();
        }
        if let Some(a) = self.alarms.iter_mut().find(|a| a.id == id && a.days == 0) {
            a.on = false;
        }
    }
}

/// What a person types for a time: `7`, `730`, `7:30`, `7.30 pm`, `19:05`.
pub fn time(s: &str) -> Option<i64> {
    let s = s.trim().to_lowercase();
    let (pm, am) = (s.ends_with("pm") || s.ends_with('p'), s.ends_with("am") || s.ends_with('a'));
    let s = s.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    let (h, m): (i64, i64) = match s.split_once([':', '.', ' ']) {
        Some((h, m)) => (h.parse().ok()?, m.parse().ok()?),
        None if s.len() > 2 => (s.get(..s.len() - 2)?.parse().ok()?, s.get(s.len() - 2..)?.parse().ok()?),
        None => (s.parse().ok()?, 0),
    };
    let h = match (pm, am) {
        (true, _) if h < 12 => h + 12,
        (_, true) if h == 12 => 0,
        _ => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 2026-12-25 is a Friday.
    fn at(day: u8, min: i64) -> i64 {
        Date::new(2026, 12, day).at(min)
    }
    #[test]
    fn when_it_rings() {
        let once = Alarm { at: 420, ..Default::default() };
        assert_eq!(once.next(at(25, 419)), Some(at(25, 420)));
        assert_eq!(once.next(at(25, 420)), Some(at(26, 420)));
        let week = Alarm { at: 420, days: 0b11111, ..Default::default() };
        assert_eq!(week.next(at(25, 500)), Some(at(28, 420)));
        let friday = Alarm { at: 420, days: 0b10000, ..Default::default() };
        assert_eq!(friday.next(at(25, 500)), Some(Date::new(2027, 1, 1).at(420)));
        assert_eq!(Alarm { on: false, ..once }.next(0), None);
    }
    #[test]
    fn a_timer_can_wait() {
        let mut t = Timer { secs: 300, left: 300, ..Default::default() };
        t.toggle(1000);
        assert_eq!((t.left(1000), t.left(1060), t.left(9999)), (300, 240, 0));
        t.toggle(1060);
        assert_eq!((t.left(5000), t.ends), (240, None));
        t.toggle(5000);
        assert_eq!(t.ends, Some(5240));
        t.reset();
        assert_eq!(t.left(0), 300);
    }
    #[test]
    fn laps() {
        let mut w = Watch::default();
        w.toggle(0);
        [1000, 3500, 4200].into_iter().for_each(|t| w.lap(t));
        assert_eq!(w.each(), [(3, 700), (2, 2500), (1, 1000)]);
        assert_eq!(w.ends(), Some((3, 2)));
        w.toggle(5000);
        assert_eq!((w.at(9000), fine(187_250), fine(3_787_250)), (5000, "03:07.25".into(), "1:03:07.25".into()));
    }
    #[test]
    fn times() {
        for (s, m) in [("7", 420), ("730", 450), ("7:30", 450), ("7.30 pm", 1170), ("19:05", 1145), ("12am", 0), ("12 pm", 720), ("0005", 5)] {
            assert_eq!(time(s), Some(m), "{s}");
        }
        for s in ["", "25", "7:77", "later", "é9"] {
            assert_eq!(time(s), None, "{s}");
        }
    }
    #[test]
    fn once_is_once() {
        let mut c = Clocks { alarms: vec![Alarm { id: 1, ..Default::default() }, Alarm { id: 2, days: 1, ..Default::default() }], ..Default::default() };
        c.rung(1);
        c.rung(2);
        assert_eq!((c.alarms[0].on, c.alarms[1].on, c.free_id()), (false, true, 3));
    }
}

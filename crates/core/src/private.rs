//! What nobody else should read in a picture: numbers of cards and accounts, telephones, addresses of mail, keys. Finds
//! what looks like one; it cannot find everything, and says so wherever it is used.
use crate::order::Order as _;
use crate::words::Word;
use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Face,
    Card,
    Account,
    Phone,
    Mail,
    Key,
    /// Of a person, as some countries give them.
    Number,
}

/// Which of the words belong to something private.
pub fn find(words: &[Word]) -> Vec<(Kind, Rect)> {
    let mut out = vec![];
    let mut at = 0;
    while at < words.len() {
        let n = words[at..].iter().take_while(|w| w.line == words[at].line).count();
        let line = &words[at..at + n];
        at += n;
        // The line as one text, and which word every letter is of.
        let (mut text, mut of) = (vec![], vec![]);
        for (i, w) in line.iter().enumerate() {
            if i > 0 {
                text.push(' ');
                of.push(i);
            }
            w.text.chars().for_each(|c| {
                text.push(c);
                of.push(i);
            });
        }
        for (kind, a, b) in spans(&text) {
            let r = line[of[a]..=of[b - 1]].iter().map(|w| w.r).reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
            });
            out.extend(r.map(|r| (kind, r)));
        }
    }
    out
}
/// Parts of a line, as places of letters.
pub fn spans(t: &[char]) -> Vec<(Kind, usize, usize)> {
    let mut out: Vec<(Kind, usize, usize)> = vec![];
    let mut add = |k, a, b| {
        if out.iter().all(|(_, c, d)| b <= *c || *d <= a) {
            out.push((k, a, b));
        }
    };
    let mut words = vec![];
    let mut from = None;
    for i in 0..=t.len() {
        let gap = t.get(i).is_none_or(|c| c.is_whitespace());
        match (gap, from) {
            (true, Some(a)) => {
                words.push((a, i));
                from = None;
            }
            (false, None) => from = Some(i),
            _ => {}
        }
    }
    for (a, b) in &words {
        let w: String = t[*a..*b].iter().collect();
        if mail(&w) {
            add(Kind::Mail, *a, *b);
        } else if w.split(['=', ':', '"', '\'']).any(key) {
            add(Kind::Key, *a, *b);
        }
    }
    // Accounts: two letters, two figures, and more of both in groups.
    for (i, (a, _)) in words.iter().enumerate() {
        let mut best = None;
        for (_, b) in &words[i..] {
            let s: String = t[*a..*b].iter().filter(|c| !matches!(c, ' ' | ':' | '-')).collect();
            if s.len() > 34 || !s.chars().all(|c| c.is_ascii_alphanumeric()) {
                break;
            }
            if account(&s) {
                best = Some(*b);
            }
        }
        if let Some(b) = best {
            add(Kind::Account, *a, b);
        }
    }
    // Everything of figures, with what is put between them.
    let mut i = 0;
    while i < t.len() {
        let starts = t[i].is_ascii_digit() || matches!(t[i], '+' | '(') && t[i + 1..].iter().take(2).any(|c| c.is_ascii_digit());
        if !starts || i > 0 && (t[i - 1].is_alphanumeric() || matches!(t[i - 1], '.' | ',' | '/' | '$' | '€' | '£') && t[i].is_ascii_digit()) {
            i += 1;
            continue;
        }
        let mut b = i;
        let mut end = i;
        while b < t.len() && (t[b].is_ascii_digit() || matches!(t[b], ' ' | '-' | '(' | ')' | '+' | '.' | '\u{2011}' | '–' | '\u{a0}')) {
            // Two gaps in a row end it.
            if b > i && !t[b].is_ascii_digit() && !t[b - 1].is_ascii_digit() && t[b] == ' ' && t[b - 1] == ' ' {
                break;
            }
            b += 1;
            if t[b - 1].is_ascii_digit() || t[b - 1] == ')' {
                end = b;
            }
        }
        let after = t.get(end).copied().unwrap_or(' ');
        if after.is_alphanumeric() || matches!(after, '%' | '€' | '$' | '£' | '/' | ':') {
            // The last group is something else, like a day.
            end = t[i..end].iter().rposition(|c| *c == ' ').map_or(i, |k| i + k);
        }
        if end > i {
            figures(t, i, end, &mut add);
        }
        i = b.max(i + 1);
    }
    out.order_key(|s| s.1);
    out
}
fn figures(t: &[char], a: usize, b: usize, add: &mut impl FnMut(Kind, usize, usize)) {
    let digits: Vec<u32> = t[a..b].iter().filter_map(|c| c.to_digit(10)).collect();
    let n = digits.len();
    let s = &t[a..b];
    let groups: Vec<usize> = s.split(|c| !c.is_ascii_digit()).map(|g| g.len()).filter(|n| *n > 0).collect();
    if (13..=19).contains(&n) && luhn(&digits) && matches!(digits[0], 2..=6) && (groups.len() == 1 || groups.iter().all(|g| *g >= 2)) {
        return add(Kind::Card, a, b);
    }
    // A card with something after it: the day it ends, three figures.
    for n in [16, 15] {
        let mut left = n;
        let end = s.iter().position(|c| {
            left -= c.is_ascii_digit() as usize;
            left == 0
        });
        if let Some(e) = end.filter(|_| digits.len() > n && luhn(&digits[..n]) && matches!(digits[0], 2..=6)) {
            if s.get(e + 1).is_none_or(|c| !c.is_ascii_digit()) {
                add(Kind::Card, a, a + e + 1);
            }
        }
    }
    if n == 26 && groups.len() > 3 {
        return add(Kind::Account, a, b);
    }
    if n == 11 && groups.len() == 1 && person(&digits) {
        return add(Kind::Number, a, b);
    }
    let dots = s.iter().filter(|c| **c == '.').count();
    // Dates, addresses in a network and versions are groups with dots as well.
    let telephone = match s[0] {
        '+' => (8..=15).contains(&n),
        '(' => (7..=12).contains(&n) && groups[0] <= 5,
        _ if dots > 0 && dots != groups.len() - 1 => false,
        _ if dots > 0 => groups == [3, 3, 4] || groups == [3, 3, 3],
        '0' => (9..=12).contains(&n) && groups.iter().all(|g| *g >= 2),
        _ => match groups[..] {
            [3, 3, 3] | [3, 3, 4] | [2, 3, 2, 2] | [3, 2, 2, 2] | [1, 3, 3, 4] => true,
            [9] => matches!(digits[0], 4..=9) && s.len() == 9,
            [10] => matches!(digits[0], 2..=9) && digits[3] >= 2,
            _ => false,
        },
    };
    if telephone {
        add(Kind::Phone, a, b);
    }
}
fn mail(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_alphanumeric());
    let Some((who, at)) = w.split_once('@') else { return false };
    let host = at.rsplit_once('.');
    !who.is_empty() && host.is_some_and(|(h, t)| !h.is_empty() && t.len() >= 2 && t.chars().all(|c| c.is_alphabetic()))
}
/// What programs use instead of a password.
fn key(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    const FRONTS: [&str; 16] = ["sk-", "sk_", "pk_live", "rk_live", "ghp_", "gho_", "ghs_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "AKIA", "ASIA", "AIza", "hf_", "npm_"];
    if w.len() >= 16 && FRONTS.iter().any(|f| w.starts_with(f)) {
        return true;
    }
    if w.starts_with("eyJ") && w.len() > 40 {
        return true;
    }
    // Long, and mixed as nobody would write it.
    let ok = w.len() >= 32 && w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '='));
    let has = |f: fn(&char) -> bool| w.chars().filter(f).count();
    let (up, low, num) = (has(|c| c.is_ascii_uppercase()), has(|c| c.is_ascii_lowercase()), has(|c| c.is_ascii_digit()));
    ok && num >= 4 && (up >= 4 && low >= 4)
}
fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, n)| match i % 2 {
            1 if *n > 4 => n * 2 - 9,
            1 => n * 2,
            _ => *n,
        })
        .sum();
    sum.is_multiple_of(10) && d.iter().any(|n| *n != d[0])
}
fn account(s: &str) -> bool {
    let b = s.as_bytes();
    if !(15..=34).contains(&b.len()) || !b[..2].iter().all(u8::is_ascii_uppercase) || !b[2..4].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let mut n = 0u32;
    for c in b[4..].iter().chain(&b[..4]) {
        let Some(v) = (*c as char).to_digit(36) else { return false };
        n = if v > 9 { (n * 100 + v) % 97 } else { (n * 10 + v) % 97 };
    }
    n == 1
}
/// Eleven figures that begin with a birthday and end with a check, as in Poland.
fn person(d: &[u32]) -> bool {
    let sum: u32 = d.iter().zip([1, 3, 7, 9, 1, 3, 7, 9, 1, 3]).map(|(a, b)| a * b).sum();
    let (month, day) = ((d[2] * 10 + d[3]) % 20, d[4] * 10 + d[5]);
    (10 - sum % 10) % 10 == d[10] && (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(s: &str) -> Vec<(Kind, String)> {
        let t: Vec<char> = s.chars().collect();
        spans(&t).into_iter().map(|(k, a, b)| (k, t[a..b].iter().collect())).collect()
    }
    fn one(s: &str) -> Option<Kind> {
        let v = of(s);
        assert!(v.len() < 2, "{v:?}");
        v.first().map(|v| v.0)
    }
    #[test]
    fn private_things_are_found() {
        use Kind::*;
        for (s, k) in [
            ("4111 1111 1111 1111", Card),
            ("Karta: 5555-5555-5555-4444", Card),
            ("378282246310005", Card),
            ("+48 601 234 567", Phone),
            ("tel. 601-234-567", Phone),
            ("601234567", Phone),
            ("(212) 555-0147", Phone),
            ("212.555.0147", Phone),
            ("+1 (415) 555-0123.", Phone),
            ("Mail: jan.kowalski+x@example.com,", Mail),
            ("PL61 1090 1014 0000 0712 1981 2874", Account),
            ("GB82WEST12345698765432", Account),
            ("61 1090 1014 0000 0712 1981 2874", Account),
            ("PESEL 44051401359", Number),
            ("sk-proj-abcdEFGH1234567890", Key),
            ("token=ghp_16C7e42F292c6912E7710c838347Ae178B4a", Key),
            ("aZ3fG7hJ9kLmN2pQrS5tUvWxYz1B4cD6", Key),
        ] {
            assert_eq!(one(s), Some(k), "{s}");
        }
        assert_eq!(of("4111 1111 1111 1111 12/29 123")[0], (Card, "4111 1111 1111 1111".into()));
    }
    #[test]
    fn ordinary_things_are_left_alone() {
        for s in [
            "2026-12-26 21:34:57",
            "26.12.2026",
            "192.168.0.142",
            "1 234 567,89 zł",
            "1,234,567",
            "Version 10.0.26300",
            "Order 4111 1111 1111 1112",
            "1024 768",
            "12:30 - 14:00",
            "it is 50% of 100",
            "0000 0000 0000 0000",
            "@someone said",
            "ISBN 978-3-16-148410-0",
            "a1b2c3",
            "C:/Users/Somebody/AppData/Local",
            "3840x2160",
        ] {
            assert_eq!(of(s), [], "{s}");
        }
    }
    #[test]
    fn the_right_words_are_covered() {
        let w = |line, x: f32, text: &str| Word { line, r: rect(x, line as f32 * 20.0, 40.0, 14.0), text: text.into() };
        let v = [w(0, 0.0, "Call"), w(0, 50.0, "+48"), w(0, 100.0, "601"), w(0, 150.0, "234"), w(0, 200.0, "567"), w(0, 250.0, "now"), w(1, 0.0, "a@b.pl")];
        assert_eq!(find(&v), [(Kind::Phone, rect(50.0, 0.0, 190.0, 14.0)), (Kind::Mail, rect(0.0, 20.0, 40.0, 14.0))]);
    }
}

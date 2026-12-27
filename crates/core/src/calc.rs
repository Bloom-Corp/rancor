//! The calculator inside search: `2*(3+4)`, `sqrt(2)`, `15% of 80`.

pub fn eval(src: &str) -> Option<f64> {
    work(src, false).filter(|_| src.trim().trim_end_matches('=').replace(',', ".").parse::<f64>().is_err())
}
/// The same for the calculator, where a number alone is fine too. `degrees`: how angles are meant.
pub fn work(src: &str, degrees: bool) -> Option<f64> {
    let s = src.trim().trim_end_matches('=').replace(',', ".").replace('×', "*").replace('÷', "/").replace('−', "-").replace('√', "sqrt").replace('π', "pi").replace(" of ", "*").replace(" z ", "*");
    if !s.chars().any(|c| c.is_ascii_digit()) && !s.contains("pi") {
        return None;
    }
    let mut p = P { c: s.chars().filter(|c| !c.is_whitespace()).collect(), i: 0, depth: 0, turn: if degrees { std::f64::consts::PI / 180.0 } else { 1.0 } };
    let v = p.sum()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

pub fn show(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct P {
    c: Vec<char>,
    i: usize,
    depth: u32,
    /// What an angle is multiplied with.
    turn: f64,
}

impl P {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let ok = self.peek() == Some(c);
        self.i += ok as usize;
        ok
    }
    fn sum(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let mut v = self.product()?;
        loop {
            let from = self.i + 1;
            if self.eat('+') {
                let w = self.product()?;
                v += if self.part(from) { v * w } else { w }
            } else if self.eat('-') {
                let w = self.product()?;
                v -= if self.part(from) { v * w } else { w }
            } else {
                self.depth -= 1;
                return Some(v);
            }
        }
    }
    /// `80 + 10%`: ten percent of the eighty are meant.
    fn part(&self, from: usize) -> bool {
        let s = &self.c[from..self.i];
        s.last() == Some(&'%') && s[..s.len() - 1].iter().all(|c| c.is_ascii_digit() || *c == '.')
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?
            } else if self.eat('/') {
                v /= self.unary()?
            } else if self.peek().is_some_and(|c| c == '(' || c.is_ascii_alphabetic()) {
                v *= self.unary()?
            } else {
                return Some(v);
            }
        }
    }
    fn unary(&mut self) -> Option<f64> {
        let mut neg = false;
        while let Some(c @ ('-' | '+')) = self.peek() {
            neg ^= c == '-';
            self.i += 1;
        }
        let v = self.power()?;
        Some(if neg { -v } else { v })
    }
    fn power(&mut self) -> Option<f64> {
        let mut b = self.atom()?;
        while self.eat('%') {
            b /= 100.0;
        }
        while self.eat('!') {
            b = factorial(b)?;
        }
        if self.eat('^') {
            self.depth += 1;
            if self.depth > 64 {
                return None;
            }
            b = b.powf(self.unary()?);
            self.depth -= 1;
        }
        Some(b)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.eat('(') {
            let v = self.sum()?;
            return self.eat(')').then_some(v);
        }
        let s = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.i += 1;
        }
        // `1.5e-3`, but not `2e` or `2exp`.
        let n = self.i + self.c.get(self.i + 1).is_some_and(|c| "+-".contains(*c)) as usize;
        if self.i > s && self.peek().is_some_and(|c| c == 'E' || c == 'e') && self.c.get(n + 1).is_some_and(|c| c.is_ascii_digit()) {
            self.i = n + 1;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if self.i > s {
            return self.c[s..self.i].iter().collect::<String>().parse().ok();
        }
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let name: String = self.c[s..self.i].iter().collect();
        match name.as_str() {
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        if !self.eat('(') {
            return None;
        }
        let v = self.sum()?;
        if !self.eat(')') {
            return None;
        }
        let t = self.turn;
        Some(match name.as_str() {
            "sqrt" => v.sqrt(),
            "cbrt" => v.cbrt(),
            "sin" => clean((v * t).sin()),
            "cos" => clean((v * t).cos()),
            "tan" if clean((v * t).cos()) == 0.0 => return None,
            "tan" => clean((v * t).tan()),
            "asin" => v.asin() / t,
            "acos" => v.acos() / t,
            "atan" => v.atan() / t,
            "exp" => v.exp(),
            "ln" => v.ln(),
            "log" => v.log10(),
            "abs" => v.abs(),
            "round" => v.round(),
            _ => return None,
        })
    }
}

/// 180° has a sine of nothing, not of almost nothing.
fn clean(v: f64) -> f64 {
    if v.abs() < 1e-15 {
        0.0
    } else {
        v
    }
}
fn factorial(v: f64) -> Option<f64> {
    (v.fract() == 0.0 && (0.0..=170.0).contains(&v)).then(|| (1..=v as u64).map(|n| n as f64).product())
}
/// The way the language of Rancor writes a number: Polish has a comma where English has a point.
pub fn local(s: &str) -> String {
    if crate::i18n::polish() {
        s.replace('.', ",")
    } else {
        s.into()
    }
}
/// With spaces between the thousands, as people write large numbers down.
pub fn grouped(v: f64) -> String {
    let s = if v != 0.0 && (v.abs() >= 1e15 || v.abs() < 1e-9) { format!("{v:e}") } else { show(v) };
    if s.contains('e') {
        return s;
    }
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (whole, rest) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let mut out = String::from(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    rest.map_or(out.clone(), |r| format!("{out}.{r}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn works() {
        let ok = |s: &str, v: &str| assert_eq!(eval(s).map(show).as_deref(), Some(v), "{s}");
        ok("2*(3+4)", "14");
        ok("2+3*4-1", "13");
        ok("-2^2", "-4");
        ok("15% of 80", "12");
        ok("1,5 * 2", "3");
        ok("0.1+0.2", "0.3");
        ok("sqrt(2)*10", "14.1421356237");
        ok("2(3)", "6");
        for bad in ["42", "disc", "3+", "1/0", "c++", "2026-", "x64"] {
            assert_eq!(eval(bad), None, "{bad}");
        }
        assert_eq!(eval(&"(".repeat(100_000)), None);
        assert_eq!(eval(&"2^".repeat(100_000)), None);
        ok("2^3^2", "512");
        ok("5!", "120");
        ok("2pi - 2*pi", "0");
        ok("1.5e3 + 1", "1501");
        ok("2e", "5.4365636569");
    }
    #[test]
    fn for_the_calculator() {
        assert_eq!(work("42", false), Some(42.0));
        assert_eq!(work("sin(180)", true), Some(0.0));
        assert_eq!(work("asin(1)", true), Some(90.0));
        assert_eq!(work("tan(90)", true), None);
        assert_eq!(work("√(16)×3−2", false), Some(10.0));
        assert_eq!(work("171!", false), None);
        assert_eq!((grouped(-1234567.25), grouped(999.0), grouped(1e20)), ("-1\u{202f}234\u{202f}567.25".into(), "999".into(), "1e20".into()));
    }
}

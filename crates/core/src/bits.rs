//! Sums for programmers: whole numbers of a certain width, written in any of four ways.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Hex,
    Dec,
    Oct,
    Bin,
}
impl Base {
    pub const ALL: [Base; 4] = [Base::Hex, Base::Dec, Base::Oct, Base::Bin];
    fn radix(self) -> u32 {
        match self {
            Base::Hex => 16,
            Base::Dec => 10,
            Base::Oct => 8,
            Base::Bin => 2,
        }
    }
    pub fn allows(self, c: char) -> bool {
        c.is_digit(self.radix())
    }
}

/// `v` as it is kept in this many bits.
pub fn fit(v: i128, bits: u32, signed: bool) -> i128 {
    let m = v & ((1i128 << bits) - 1);
    if signed && m >> (bits - 1) & 1 == 1 {
        m - (1i128 << bits)
    } else {
        m
    }
}
/// How a number is written, in groups that can be read.
pub fn show(v: i128, base: Base, bits: u32) -> String {
    let raw = v & ((1i128 << bits) - 1);
    let (s, n) = match base {
        Base::Dec => (v.unsigned_abs().to_string(), 3),
        Base::Hex => (format!("{raw:X}"), 4),
        Base::Oct => (format!("{raw:o}"), 3),
        Base::Bin => (format!("{raw:b}"), 4),
    };
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % n == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    if base == Base::Dec && v < 0 {
        out.insert(0, '-');
    }
    out
}

/// Work out `0xFF & 12 << 2`. Numbers without a sign of their own are in `base`.
pub fn eval(s: &str, base: Base, bits: u32, signed: bool) -> Option<i128> {
    let s = s.to_uppercase().replace("AND", "&").replace("XOR", "^").replace("OR", "|").replace("NOT", "~").replace("MOD", "%").replace('×', "*").replace('÷', "/").replace('−', "-");
    let mut p = P { c: s.chars().filter(|c| !c.is_whitespace() && *c != '_').collect(), i: 0, base, bits, signed, deep: 0 };
    let v = p.level(0)?;
    (p.i == p.c.len()).then_some(v)
}
struct P {
    c: Vec<char>,
    i: usize,
    base: Base,
    bits: u32,
    signed: bool,
    deep: u32,
}
/// Weakest first, as in C.
const ORDER: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
impl P {
    fn eat(&mut self, s: &str) -> bool {
        let ok = s.chars().enumerate().all(|(k, c)| self.c.get(self.i + k) == Some(&c));
        self.i += if ok { s.len() } else { 0 };
        ok
    }
    fn fit(&self, v: i128) -> i128 {
        fit(v, self.bits, self.signed)
    }
    fn level(&mut self, n: usize) -> Option<i128> {
        let Some(ops) = ORDER.get(n) else { return self.one() };
        let mut v = self.level(n + 1)?;
        while let Some(op) = ops.iter().copied().find(|o| self.eat(o)) {
            let w = self.level(n + 1)?;
            v = match op {
                "|" => v | w,
                "^" => v ^ w,
                "&" => v & w,
                "<<" => v.checked_shl(u32::try_from(w).ok()?.min(100)).unwrap_or(0),
                ">>" => v >> u32::try_from(w).ok()?.min(100),
                "+" => v + w,
                "-" => v - w,
                "*" => v.wrapping_mul(w),
                "/" => v.checked_div(w)?,
                _ => v.checked_rem(w)?,
            };
            v = self.fit(v);
        }
        Some(v)
    }
    fn one(&mut self) -> Option<i128> {
        self.deep += 1;
        if self.deep > 64 {
            return None;
        }
        let v = if self.eat("~") {
            !self.one()?
        } else if self.eat("-") {
            -self.one()?
        } else if self.eat("+") {
            self.one()?
        } else if self.eat("(") {
            let v = self.level(0)?;
            if !self.eat(")") {
                return None;
            }
            v
        } else {
            let base = if self.eat("0X") {
                Base::Hex
            } else if self.eat("0O") {
                Base::Oct
            } else if self.base != Base::Hex && self.eat("0B") {
                Base::Bin
            } else {
                self.base
            };
            let from = self.i;
            while self.c.get(self.i).is_some_and(|c| base.allows(*c)) {
                self.i += 1;
            }
            i128::from_str_radix(&self.c[from..self.i].iter().collect::<String>(), base.radix()).ok()?
        };
        self.deep -= 1;
        Some(self.fit(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums() {
        let d = |s: &str| eval(s, Base::Dec, 32, true);
        assert_eq!(d("0xFF & 12"), Some(12));
        assert_eq!(d("1 << 4 | 1"), Some(17));
        assert_eq!(d("2 + 3 * 4"), Some(14));
        assert_eq!(d("not 0"), Some(-1));
        assert_eq!(d("7 mod 4 xor 1"), Some(2));
        assert_eq!(d("0b101 + 0o17"), Some(20));
        assert_eq!(eval("ff + 1", Base::Hex, 8, false), Some(0));
        assert_eq!(eval("b1", Base::Hex, 16, true), Some(0xb1));
        assert_eq!(eval("127 + 1", Base::Dec, 8, true), Some(-128));
        ["", "1/0", "5 5 +", "(1", "2 << -1", "9 9 z"].into_iter().for_each(|b| assert_eq!(d(b), None, "{b}"));
        assert_eq!(d(&"(".repeat(10_000)), None);
        assert_eq!(d(&"~".repeat(10_000)), None);
    }
    #[test]
    fn written() {
        assert_eq!(show(-1, Base::Hex, 16), "FFFF");
        assert_eq!(show(-1234567, Base::Dec, 32), "-1 234 567");
        assert_eq!(show(0b1010_1111, Base::Bin, 8), "1010 1111");
        assert_eq!(show(511, Base::Oct, 32), "777");
    }
}

//! Units, currencies and days in search: `10 km in miles`, `72 f`, `50 usd to eur`, `255 in hex`, `days until 24 dec`.
use crate::calc;
use crate::date::Date;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Length,
    Mass,
    Heat,
    Volume,
    Area,
    Speed,
    Time,
    Data,
    Power,
    Energy,
    Pressure,
    Angle,
}
/// The words for it, what it is in the first of its kind, what to add to that, and what to turn it into when nothing is said.
type Unit = (&'static [&'static str], &'static str, Kind, f64, f64, &'static str);
use Kind::*;
const UNITS: &[Unit] = &[
    (&["m", "meter", "meters", "metre", "metres", "metr", "metry", "metrów"], "m", Length, 1.0, 0.0, "ft"),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres", "kilometry", "kilometrów"], "km", Length, 1000.0, 0.0, "mi"),
    (&["cm", "centimeter", "centimeters", "centimetres", "centymetry", "centymetrów"], "cm", Length, 0.01, 0.0, "in"),
    (&["mm", "millimeter", "millimeters", "millimetres", "milimetry", "milimetrów"], "mm", Length, 0.001, 0.0, "in"),
    (&["mi", "mile", "miles", "mila", "mile", "mil"], "mi", Length, 1609.344, 0.0, "km"),
    (&["yd", "yard", "yards", "jardy", "jardów"], "yd", Length, 0.9144, 0.0, "m"),
    (&["ft", "foot", "feet", "stopy", "stóp"], "ft", Length, 0.3048, 0.0, "m"),
    (&["in", "inch", "inches", "\"", "cal", "cale", "cali"], "in", Length, 0.0254, 0.0, "cm"),
    (&["kg", "kilogram", "kilograms", "kilo", "kilos", "kilogramy", "kilogramów"], "kg", Mass, 1.0, 0.0, "lb"),
    (&["g", "gram", "grams", "gramy", "gramów"], "g", Mass, 0.001, 0.0, "oz"),
    (&["mg", "milligram", "milligrams"], "mg", Mass, 1e-6, 0.0, "g"),
    (&["t", "ton", "tons", "tonne", "tonnes", "tony"], "t", Mass, 1000.0, 0.0, "lb"),
    (&["lb", "lbs", "pound", "pounds", "funt", "funty", "funtów"], "lb", Mass, 0.45359237, 0.0, "kg"),
    (&["oz", "ounce", "ounces", "uncja", "uncje", "uncji"], "oz", Mass, 0.028349523125, 0.0, "g"),
    (&["st", "stone", "stones"], "st", Mass, 6.35029318, 0.0, "kg"),
    (&["c", "°c", "celsius", "celsjusza"], "°C", Heat, 1.0, 0.0, "°F"),
    (&["f", "°f", "fahrenheit", "fahrenheita"], "°F", Heat, 5.0 / 9.0, -160.0 / 9.0, "°C"),
    (&["k", "kelvin", "kelwin"], "K", Heat, 1.0, -273.15, "°C"),
    (&["l", "liter", "liters", "litre", "litres", "litr", "litry", "litrów"], "l", Volume, 1.0, 0.0, "gal"),
    (&["ml", "milliliter", "milliliters", "millilitres", "mililitry", "mililitrów"], "ml", Volume, 0.001, 0.0, "fl oz"),
    (&["gal", "gallon", "gallons", "galon", "galony", "galonów"], "gal", Volume, 3.785411784, 0.0, "l"),
    (&["floz", "fl"], "fl oz", Volume, 0.0295735295625, 0.0, "ml"),
    (&["cup", "cups"], "cups", Volume, 0.2365882365, 0.0, "ml"),
    (&["pint", "pints", "pt"], "pt", Volume, 0.473176473, 0.0, "ml"),
    (&["tbsp", "tablespoon", "tablespoons"], "tbsp", Volume, 0.01478676478125, 0.0, "ml"),
    (&["tsp", "teaspoon", "teaspoons"], "tsp", Volume, 0.00492892159375, 0.0, "ml"),
    (&["m2", "m²", "sqm"], "m²", Area, 1.0, 0.0, "ft²"),
    (&["km2", "km²"], "km²", Area, 1e6, 0.0, "mi²"),
    (&["mi2", "mi²"], "mi²", Area, 2589988.110336, 0.0, "km²"),
    (&["ft2", "ft²", "sqft"], "ft²", Area, 0.09290304, 0.0, "m²"),
    (&["ha", "hectare", "hectares", "hektar", "hektary", "hektarów"], "ha", Area, 10_000.0, 0.0, "acres"),
    (&["acre", "acres", "akr", "akry", "akrów"], "acres", Area, 4046.8564224, 0.0, "ha"),
    (&["kmh", "km/h", "kph"], "km/h", Speed, 1.0 / 3.6, 0.0, "mph"),
    (&["mph"], "mph", Speed, 0.44704, 0.0, "km/h"),
    (&["m/s", "mps"], "m/s", Speed, 1.0, 0.0, "km/h"),
    (&["kn", "knot", "knots", "węzły", "węzłów"], "kn", Speed, 1852.0 / 3600.0, 0.0, "km/h"),
    (&["s", "sec", "second", "seconds", "sekundy", "sekund"], "s", Time, 1.0, 0.0, "min"),
    (&["ms", "millisecond", "milliseconds"], "ms", Time, 0.001, 0.0, "s"),
    (&["min", "minute", "minutes", "minuty", "minut"], "min", Time, 60.0, 0.0, "h"),
    (&["h", "hour", "hours", "godziny", "godzin"], "h", Time, 3600.0, 0.0, "min"),
    (&["d", "day", "days", "dni", "dzień"], "d", Time, 86_400.0, 0.0, "h"),
    (&["week", "weeks", "tygodnie", "tygodni"], "weeks", Time, 604_800.0, 0.0, "d"),
    (&["year", "years", "lata", "lat"], "years", Time, 31_557_600.0, 0.0, "d"),
    (&["b", "byte", "bytes", "bajty", "bajtów"], "B", Data, 1.0, 0.0, "KB"),
    (&["kb"], "KB", Data, 1e3, 0.0, "KiB"),
    (&["mb"], "MB", Data, 1e6, 0.0, "MiB"),
    (&["gb"], "GB", Data, 1e9, 0.0, "GiB"),
    (&["tb"], "TB", Data, 1e12, 0.0, "TiB"),
    (&["kib"], "KiB", Data, 1024.0, 0.0, "KB"),
    (&["mib"], "MiB", Data, 1048576.0, 0.0, "MB"),
    (&["gib"], "GiB", Data, 1073741824.0, 0.0, "GB"),
    (&["tib"], "TiB", Data, 1099511627776.0, 0.0, "TB"),
    (&["w", "watt", "watts", "wat", "waty", "watów"], "W", Power, 1.0, 0.0, "hp"),
    (&["kw"], "kW", Power, 1000.0, 0.0, "hp"),
    (&["hp", "horsepower"], "hp", Power, 745.699872, 0.0, "kW"),
    (&["km_", "km(moc)"], "KM", Power, 735.49875, 0.0, "kW"),
    (&["j", "joule", "joules", "dżul", "dżule"], "J", Energy, 1.0, 0.0, "cal"),
    (&["kj"], "kJ", Energy, 1000.0, 0.0, "kcal"),
    (&["kcal", "calories", "kalorie", "kalorii"], "kcal", Energy, 4184.0, 0.0, "kJ"),
    (&["wh"], "Wh", Energy, 3600.0, 0.0, "kJ"),
    (&["kwh"], "kWh", Energy, 3.6e6, 0.0, "MJ"),
    (&["mj"], "MJ", Energy, 1e6, 0.0, "kWh"),
    (&["pa", "pascal"], "Pa", Pressure, 1.0, 0.0, "hPa"),
    (&["hpa", "mbar"], "hPa", Pressure, 100.0, 0.0, "psi"),
    (&["bar", "bars", "bary", "barów"], "bar", Pressure, 1e5, 0.0, "psi"),
    (&["psi"], "psi", Pressure, 6894.757293168, 0.0, "bar"),
    (&["atm"], "atm", Pressure, 101_325.0, 0.0, "bar"),
    (&["deg", "°", "degree", "degrees", "stopnie", "stopni"], "°", Angle, std::f64::consts::PI / 180.0, 0.0, "rad"),
    (&["rad", "radian", "radians", "radiany", "radianów"], "rad", Angle, 1.0, 0.0, "°"),
];
fn unit(w: &str) -> Option<&'static Unit> {
    let w = w.trim().to_lowercase();
    UNITS.iter().find(|u| u.0.contains(&w.as_str())).or_else(|| UNITS.iter().find(|u| u.1.to_lowercase() == w))
}
impl Kind {
    pub const ALL: [Kind; 12] = [Length, Mass, Heat, Volume, Area, Speed, Time, Data, Power, Energy, Pressure, Angle];
    /// The signs of everything of this kind.
    pub fn units(self) -> Vec<&'static str> {
        UNITS.iter().filter(|u| u.2 == self).map(|u| u.1).collect()
    }
    /// The two to begin with.
    pub fn first(self) -> (&'static str, &'static str) {
        let u = UNITS.iter().find(|u| u.2 == self && u.3 >= if matches!(self, Length | Speed | Time) { 0.2 } else { 1.0 }).unwrap();
        (u.1, u.5)
    }
}
/// From one sign to another.
pub fn between(v: f64, a: &str, b: &str) -> Option<f64> {
    let of = |s: &str| UNITS.iter().find(|u| u.1 == s);
    let (a, b) = (of(a)?, of(b)?);
    (a.2 == b.2).then(|| turn(v, a, b))
}
fn turn(v: f64, a: &Unit, b: &Unit) -> f64 {
    (v * a.3 + a.4 - b.4) / b.3
}
/// Names and signs people use for money, besides its three letters.
const MONEY: &[(&str, &str)] = &[
    ("$", "USD"),
    ("dollar", "USD"),
    ("dollars", "USD"),
    ("dolar", "USD"),
    ("dolary", "USD"),
    ("dolarów", "USD"),
    ("€", "EUR"),
    ("euro", "EUR"),
    ("euros", "EUR"),
    ("£", "GBP"),
    ("quid", "GBP"),
    ("¥", "JPY"),
    ("yen", "JPY"),
    ("yuan", "CNY"),
    ("₹", "INR"),
    ("rupee", "INR"),
    ("rupees", "INR"),
    ("₩", "KRW"),
    ("won", "KRW"),
    ("zł", "PLN"),
    ("zl", "PLN"),
    ("złoty", "PLN"),
    ("złote", "PLN"),
    ("złotych", "PLN"),
    ("franc", "CHF"),
    ("francs", "CHF"),
];
/// How many of each a euro is worth, and the day that was so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rates {
    pub of: BTreeMap<String, f64>,
    pub day: String,
}
impl Rates {
    /// From the daily list of the European Central Bank.
    pub fn read(xml: &str) -> Option<Rates> {
        let value = |s: &str, k: &str| {
            let t = &s[s.find(k)? + k.len()..];
            let t = t.strip_prefix('=')?;
            let q = t.chars().next()?;
            t[1..].split(q).next().map(str::to_string)
        };
        let mut r = Rates { day: value(xml, "time")?, ..Default::default() };
        for c in xml.split("<Cube ").skip(1) {
            if let (Some(name), Some(rate)) = (value(c, "currency"), value(c, "rate").and_then(|v| v.parse::<f64>().ok())) {
                if name.len() == 3 && rate > 0.0 {
                    r.of.insert(name, rate);
                }
            }
        }
        r.of.insert("EUR".into(), 1.0);
        (r.of.len() > 5).then_some(r)
    }
    fn code(&self, w: &str) -> Option<&str> {
        let w = w.trim().to_lowercase();
        let named = MONEY.iter().find(|m| m.0 == w).map(|m| m.1.to_string()).unwrap_or(w.to_uppercase());
        self.of.get_key_value(&named).map(|k| k.0.as_str())
    }
}

/// An answer, and what it is the answer to.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub sub: String,
}
/// As many digits as say something.
fn neat(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-4..1e15).contains(&a) {
        return format!("{v:.4e}");
    }
    let digits = if a >= 1000.0 { 2 } else { 4 };
    let s = format!("{v:.digits$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (whole, rest) = s.split_once('.').map_or((s, String::new()), |(w, r)| (w, format!(".{r}")));
    // A thin space between thousands, so that a point can only mean one thing.
    let n = whole.len();
    let whole: String = whole.chars().enumerate().flat_map(|(i, c)| ((n > 4 && i > 0 && (n - i) % 3 == 0).then_some('\u{202f}')).into_iter().chain([c])).collect();
    format!("{sign}{whole}{rest}")
}
/// A number or a sum in front, and what follows it.
fn amount(s: &str) -> Option<(f64, &str)> {
    let s = s.trim();
    // A sign for money may come first.
    if let Some(c) = s.chars().next().filter(|c| "$€£¥₹₩".contains(*c)) {
        let v = number(&s[c.len_utf8()..])?;
        return Some((v, &s[..c.len_utf8()]));
    }
    // Units with digits of their own end the number at the last space or at the first letter.
    let end = s.char_indices().find(|(_, c)| !(c.is_ascii_digit() || " .,+-*/()^".contains(*c))).map_or(s.len(), |p| p.0);
    Some((number(&s[..end])?, s[end..].trim()))
}
fn number(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    s.replace(' ', "").parse().ok().or_else(|| calc::eval(&s)).filter(|v: &f64| v.is_finite())
}
/// Turn one thing into another, if that is what this asks for.
pub fn convert(q: &str, rates: Option<&Rates>) -> Option<Answer> {
    let q = q.trim().trim_end_matches(['=', '?']).trim();
    let low = q.to_lowercase();
    // The last one counts: `5 in in cm`.
    let cut = [" in ", " to ", " as ", " na ", " w ", " = "].iter().filter_map(|s| low.rfind(s).map(|i| (i, s.len()))).max_by_key(|c| c.0);
    // Letters of other languages may change their length in lower case.
    let (from, to) = match cut.filter(|c| q.is_char_boundary(c.0) && q.is_char_boundary(c.0 + c.1)) {
        Some((i, n)) => (&q[..i], Some(q[i + n..].trim())),
        None => (q, None),
    };
    let (v, what) = amount(from)?;
    if let Some(to) = to {
        if what.is_empty() {
            return base(v, to).map(|t| Answer { text: t, sub: neat(v) });
        }
        if let (Some(a), Some(b)) = (unit(what), unit(to)) {
            return (a.2 == b.2).then(|| Answer { text: format!("{} {}", neat(turn(v, a, b)), b.1), sub: format!("{} {}", neat(v), a.1) });
        }
        let r = rates?;
        let (a, b) = (r.code(what)?, r.code(to)?);
        return Some(money(v, a, b, r));
    }
    if what.is_empty() {
        return None;
    }
    if let Some(a) = unit(what) {
        // One letter alone is hardly meant, unless there is no space before it.
        if a.0.contains(&what.to_lowercase().as_str()) && what.len() == 1 && from.contains(' ') {
            return None;
        }
        let b = unit(a.5)?;
        return Some(Answer { text: format!("{} {}", neat(turn(v, a, b)), b.1), sub: format!("{} {}", neat(v), a.1) });
    }
    let r = rates?;
    let a = r.code(what)?;
    Some(money(v, a, if a == "EUR" { "USD" } else { "EUR" }, r))
}
/// Is this about money? Then the rates would help.
pub fn about_money(q: &str) -> bool {
    const KNOWN: &str = "EUR USD JPY CZK DKK GBP HUF PLN RON SEK CHF ISK NOK TRY AUD BRL CAD CNY HKD IDR ILS INR KRW MXN MYR NZD PHP SGD THB ZAR";
    let r = Rates { of: KNOWN.split(' ').map(|c| (c.to_string(), 1.0)).collect(), day: String::new() };
    convert(q, None).is_none() && convert(q, Some(&r)).is_some()
}
fn money(v: f64, a: &str, b: &str, r: &Rates) -> Answer {
    let x = v / r.of[a] * r.of[b];
    let s = if x.abs() < 0.1 { neat(x) } else { neat((x * 100.0).round() / 100.0) };
    Answer { text: format!("{s} {b}"), sub: format!("{} {a} · {}", neat(v), r.day) }
}
fn base(v: f64, to: &str) -> Option<String> {
    let n = (v.fract() == 0.0 && (0.0..9e15).contains(&v)).then_some(v as u64)?;
    Some(match to.to_lowercase().as_str() {
        "hex" | "hexadecimal" => format!("0x{n:X}"),
        "bin" | "binary" => format!("0b{n:b}"),
        "oct" | "octal" => format!("0o{n:o}"),
        _ => return None,
    })
}

/// Something about days: how many until then, or which one that is. The number of days from today, the day, and whether
/// it was the day that was asked for.
pub fn days(q: &str, today: Date) -> Option<(i64, Date, bool)> {
    let q = q.trim().to_lowercase();
    let q = q.trim_end_matches('?').trim();
    for p in ["days until ", "days till ", "days to ", "days since ", "how long until ", "dni do ", "ile dni do ", "dni od "] {
        if let Some(rest) = q.strip_prefix(p) {
            let back = p.contains("since") || p.contains(" od ");
            let d = day(rest.trim(), today, back)?;
            return Some((d.days() - today.days(), d, false));
        }
    }
    // `90 days from now`, `in 3 weeks`, `za 10 dni`, `2 weeks ago`
    let (rest, sign) = if let Some(r) = q.strip_prefix("in ").or(q.strip_prefix("za ")) {
        (r, 1)
    } else if let Some(r) = q.strip_suffix(" from now").or(q.strip_suffix(" from today")) {
        (r, 1)
    } else {
        (q.strip_suffix(" ago").or(q.strip_suffix(" temu"))?, -1)
    };
    let (n, w) = rest.trim().split_once(' ')?;
    let n: i64 = n.parse().ok().filter(|n| (0..40_000).contains(n))?;
    let n = match w.trim() {
        "day" | "days" | "dni" | "dzień" => n,
        "week" | "weeks" | "tygodnie" | "tygodni" | "tydzień" => n * 7,
        _ => return None,
    } * sign;
    Some((n, today.add(n), true))
}
const MONTHS: [[&str; 3]; 12] = [
    ["jan", "sty", "january"],
    ["feb", "lut", "february"],
    ["mar", "marz", "march"],
    ["apr", "kwi", "april"],
    ["may", "maj", "maja"],
    ["jun", "cze", "june"],
    ["jul", "lip", "july"],
    ["aug", "sie", "august"],
    ["sep", "wrz", "september"],
    ["oct", "paź", "october"],
    ["nov", "lis", "november"],
    ["dec", "gru", "december"],
];
fn day(s: &str, today: Date, back: bool) -> Option<Date> {
    let fixed = match s {
        "christmas" | "xmas" | "święta" | "boże narodzenie" => Some((12, 25)),
        "christmas eve" | "wigilia" | "wigilii" => Some((12, 24)),
        "new year" | "new years" | "new year's" | "nowy rok" | "nowego roku" => Some((1, 1)),
        "halloween" => Some((10, 31)),
        "valentine's day" | "valentines day" | "walentynki" | "walentynek" => Some((2, 14)),
        _ => None,
    };
    let v: Vec<&str> = s.split(|c: char| c.is_whitespace() || c == ',' || c == '.' || c == '-' || c == '/').filter(|w| !w.is_empty()).collect();
    let month = |w: &str| MONTHS.iter().position(|m| m.iter().any(|x| w.starts_with(x))).map(|i| i as u32 + 1);
    let num = |w: &str| w.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<u32>().ok();
    let (m, d, y) = match (fixed, &v[..]) {
        (Some((m, d)), _) => (m, d, None),
        // 2027-03-01
        (_, [y, m, d]) if y.len() == 4 && num(y).is_some() => (num(m)?, num(d)?, num(y)),
        (_, [a, b, rest @ ..]) if rest.len() < 2 => {
            let y = match rest.first() {
                Some(y) => Some(num(y).filter(|y| (1000..=9999).contains(y))?),
                None => None,
            };
            match (month(a), month(b)) {
                (Some(m), None) => (m, num(b)?, y),
                (None, Some(m)) => (m, num(a)?, y),
                _ => return None,
            }
        }
        _ => return None,
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let (m, d) = (m as u8, d as u8);
    let at = |y: i32| Some(Date::new(y, m, d)).filter(|x| x.d == d && x.m == m && x.add(0) == *x);
    match y {
        Some(y) => at(y as i32),
        // The next one, or the last one.
        None => (0..=8).map(|n| today.y + if back { -n } else { n }).filter_map(at).find(|x| if back { x.days() <= today.days() } else { x.days() >= today.days() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(q: &str) -> Option<String> {
        convert(q, None).map(|a| a.text)
    }
    #[test]
    fn units() {
        for (q, a) in [
            ("10 km in miles", "6.2137 mi"),
            ("10km", "6.2137 mi"),
            ("72 f to c", "22.2222 °C"),
            ("72°f", "22.2222 °C"),
            ("5 in in cm", "12.7 cm"),
            ("2*3 ft to m", "1.8288 m"),
            ("1 gb to mib", "953.6743 MiB"),
            ("100 mph in km/h", "160.9344 km/h"),
            ("1,5 kg to lb", "3.3069 lb"),
            ("120000 m to km", "120 km"),
            ("100 km to m", "100\u{202f}000 m"),
            ("255 to hex", "0xFF"),
            ("10 in binary", "0b1010"),
            ("2 cups to ml", "473.1765 ml"),
            ("0 k to c", "-273.15 °C"),
            ("90 min to h", "1.5 h"),
        ] {
            assert_eq!(get(q).as_deref(), Some(a), "{q}");
        }
        for q in ["10 km to kg", "10", "km", "hello", "10 things", "word in 2024", "3 c", "10 usd to eur", "", " in ", "5 in", "a to b"] {
            assert!(get(q).is_none() || q == "5 in", "{q}: {:?}", get(q));
        }
    }
    #[test]
    fn money_of_today() {
        let xml = "<Cube><Cube time='2026-12-24'><Cube currency='USD' rate='1.25'/><Cube currency='PLN' rate='4.0'/><Cube currency='JPY' rate='180'/><Cube currency='GBP' rate='0.8'/><Cube currency='CHF' rate='0.9'/></Cube></Cube>";
        let r = Rates::read(xml).unwrap();
        let get = |q: &str| convert(q, Some(&r)).map(|a| a.text);
        assert_eq!(get("50 usd to eur").as_deref(), Some("40 EUR"));
        assert_eq!(get("$10 in pln").as_deref(), Some("32 PLN"));
        assert_eq!(get("100 zł").as_deref(), Some("25 EUR"));
        assert_eq!(get("10 pounds to kg").as_deref(), Some("4.5359 kg"));
        assert_eq!(get("10 usd to xyz"), None);
        assert_eq!(convert("2 eur to gbp", Some(&r)).unwrap().sub, "2 EUR · 2026-12-24");
        assert!(Rates::read("<html>").is_none());
        assert!(about_money("50 usd to eur") && about_money("$10") && !about_money("10 km") && !about_money("notepad") && !about_money("10 pounds to kg"));
    }
    #[test]
    fn days_until() {
        let t = Date::new(2026, 12, 26);
        let n = |q: &str| days(q, t).map(|d| d.0);
        assert_eq!(n("days until 31 dec"), Some(5));
        assert_eq!(n("days until christmas"), Some(364));
        assert_eq!(n("days until 1 january 2027?"), Some(6));
        assert_eq!(n("days until 2027-01-05"), Some(10));
        assert_eq!(n("days since march 1st"), Some(-300));
        assert_eq!(n("days until feb 29"), Some(430));
        assert_eq!(days("90 days from now", t).unwrap().1, Date::new(2027, 3, 26));
        assert_eq!(days("in 2 weeks", t).unwrap().1, Date::new(2027, 1, 9));
        assert_eq!(days("3 weeks ago", t).unwrap().1, Date::new(2026, 12, 5));
        for q in ["days until", "in the end", "days until 31 feb 2027", "in 3 apples", "days until 99 dec"] {
            assert_eq!(n(q), None, "{q}");
        }
    }
}

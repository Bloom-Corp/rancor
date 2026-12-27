//! Which city is near a place on earth. The list is made from GeoNames (geonames.org, CC BY 4.0).
use crate::i18n::polish;
use std::sync::LazyLock;

/// A degree has this many steps.
const STEPS: f32 = 180.0;

struct City {
    north: i16,
    east: i16,
    land: u8,
    /// Ten times the power of two of how many live there.
    big: u8,
    name: &'static str,
}
struct All {
    lands: Vec<&'static str>,
    cities: Vec<City>,
}
static ALL: LazyLock<All> = LazyLock::new(|| {
    let raw = crate::unpack(include_bytes!(concat!(env!("OUT_DIR"), "/cities.bin")));
    let n = raw[0] as usize;
    let text = |a: usize, b: usize| std::str::from_utf8(&raw[a..b]).unwrap_or("");
    let lands = (0..n).map(|i| text(1 + i * 2, 3 + i * 2)).collect();
    let mut at = 1 + n * 2;
    let mut cities = Vec::with_capacity(32_000);
    while at < raw.len() {
        let b = &raw[at..];
        let end = at + 7 + b[6] as usize;
        cities.push(City { north: i16::from_le_bytes([b[0], b[1]]), east: i16::from_le_bytes([b[2], b[3]]), land: b[4], big: b[5], name: text(at + 7, end) });
        at = end;
    }
    All { lands, cities }
});

/// The number of the city that names this place best, if there is one within 60 km. Its number is good only for this program version.
pub fn near(north: f32, east: f32) -> Option<u32> {
    let v = &ALL.cities;
    let reach = 0.55 * STEPS;
    let (n, e) = (north * STEPS, east * STEPS);
    let from = v.partition_point(|c| (c.north as f32) < n - reach);
    let to = v.partition_point(|c| (c.north as f32) <= n + reach);
    let k = north.to_radians().cos().max(0.05);
    let away = |c: &City| {
        let mut x = (c.east as f32 - e).abs();
        x = x.min(360.0 * STEPS - x) * k;
        // In kilometres; a large city reaches further than a village.
        let km = x.hypot(c.north as f32 - n) / STEPS * 111.2;
        (km, km - (c.big as f32 / 10.0 - 14.0).max(0.0) * 1.6)
    };
    let best = (from..to).map(|i| (i, away(&v[i]))).filter(|(_, a)| a.0 < 60.0).min_by(|a, b| a.1 .1.total_cmp(&b.1 .1))?;
    Some(best.0 as u32)
}
pub fn city(i: u32) -> &'static str {
    match ALL.cities.get(i as usize).map_or("", |c| c.name) {
        "Warsaw" if polish() => "Warszawa",
        n => n,
    }
}
/// The two letters of its country.
pub fn land(i: u32) -> &'static str {
    ALL.cities.get(i as usize).and_then(|c| ALL.lands.get(c.land as usize)).copied().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cities_are_found() {
        for (n, e, name, land_is) in [
            (52.2297, 21.0122, "Warsaw", "PL"),
            (50.0614, 19.9366, "Kraków", "PL"),
            (48.8584, 2.2945, "Paris", "FR"),
            (40.6892, -74.0445, "New York City", "US"),
            (-33.8568, 151.2153, "Sydney", "AU"),
            (35.6586, 139.7454, "Tokyo", "JP"),
        ] {
            let i = near(n, e).unwrap();
            assert_eq!((ALL.cities[i as usize].name, land(i)), (name, land_is));
        }
        assert_eq!(near(0.0, -30.0), None);
        assert!(near(90.0, 0.0).is_none() && near(-90.0, 180.0).is_none());
    }
}

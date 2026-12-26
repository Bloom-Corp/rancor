//! Pictures that have to be small enough: for a form, for a mail.

/// How good a picture is kept, and how large: tried from the best on.
const QUALITY: [f32; 5] = [0.92, 0.84, 0.75, 0.66, 0.56];
const SIZES: [f32; 9] = [1.0, 0.8, 0.64, 0.5, 0.4, 0.3, 0.2, 0.12, 0.06];

/// The best that is not larger than `most` bytes. `make` turns a quality and a scale into the file.
pub fn below<E>(most: usize, mut make: impl FnMut(f32, f32) -> Result<Vec<u8>, E>) -> Result<Option<Vec<u8>>, E> {
    for k in SIZES {
        // The worst first: if even that is too large, the others need not be tried.
        let worst = make(QUALITY[QUALITY.len() - 1], k)?;
        if worst.len() > most {
            continue;
        }
        // Halving, as each try takes a while.
        let (mut good, mut lo, mut hi) = (worst, 0, QUALITY.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let v = make(QUALITY[mid], k)?;
            if v.len() <= most {
                (good, hi) = (v, mid);
            } else {
                lo = mid + 1;
            }
        }
        return Ok(Some(good));
    }
    Ok(None)
}

/// How large it gets when its longer side is to be `side`. It never gets larger than it is.
pub fn within((w, h): (u32, u32), side: u32) -> (u32, u32) {
    let k = (side as f64 / w.max(h).max(1) as f64).min(1.0);
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

/// A size in words: `10 MB`, `500 KB`, `1.5 MB`, `2mb`.
pub fn bytes(s: &str) -> Option<u64> {
    let s = s.trim().to_lowercase().replace(',', ".");
    let end = s.find(|c: char| c.is_alphabetic())?;
    let n: f64 = s[..end].trim().parse().ok()?;
    let unit = match s[end..].trim() {
        "kb" | "k" | "kilobytes" => 1e3,
        "mb" | "m" | "mega" | "megabytes" => 1e6,
        "gb" | "g" | "gigabytes" => 1e9,
        _ => return None,
    };
    (n > 0.0 && n < 1e4).then_some((n * unit) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A file as large as its quality and its area say.
    fn file(all: f32) -> impl FnMut(f32, f32) -> Result<Vec<u8>, ()> {
        move |q, k| Ok(vec![0; (all * q * k * k) as usize])
    }
    #[test]
    fn the_best_that_fits() {
        // It fits as it is.
        assert_eq!(below(1000, file(1000.0)).unwrap().unwrap().len(), 920);
        assert_eq!(below(800, file(1000.0)).unwrap().unwrap().len(), 750);
        // Smaller, but then as good as possible again.
        let v = below(500, file(1000.0)).unwrap().unwrap().len();
        assert!((400..=500).contains(&v), "{v}");
        assert_eq!(below(1, file(1e6)).unwrap(), None);
        assert_eq!(below(1, |_, _| Err("no")), Err("no"));
    }
    #[test]
    fn never_larger() {
        assert_eq!((within((4000, 3000), 1920), within((800, 600), 1920), within((1, 5000), 100)), ((1920, 1440), (800, 600), (1, 100)));
    }
    #[test]
    fn sizes_in_words() {
        assert_eq!((bytes("10 MB"), bytes("1,5mb"), bytes("500 KB"), bytes("2g")), (Some(10_000_000), Some(1_500_000), Some(500_000), Some(2_000_000_000)));
        for bad in ["", "MB", "10", "ten mb", "-3 mb", "10 cm"] {
            assert_eq!(bytes(bad), None, "{bad}");
        }
    }
}

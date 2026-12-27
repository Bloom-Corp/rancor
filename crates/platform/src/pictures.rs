//! More that can be done with pictures: read the codes in them, find faces, put several on one sheet, and WebP.
use crate::image::{self, Pixels};
use crate::snap;
use rancor_core::order::Order as _;
use rancor_core::private::{self, Kind};
use rancor_core::{rect, Rect};
use windows::core::*;
use windows::Graphics::Imaging::*;
use windows::Media::FaceAnalysis::FaceDetector;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::E_FAIL;

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub text: String,
    /// In dots of the picture.
    pub r: Rect,
}
/// The codes in a picture, also from the side and light on dark.
pub fn codes(p: &Pixels) -> Vec<Code> {
    let mut out: Vec<Code> = vec![];
    let most = p.w.max(p.h);
    let mut sizes = vec![1000, 1800, 600];
    sizes.retain(|s| *s < most);
    sizes.insert(0, most.min(3000));
    sizes.dedup();
    for s in sizes {
        let k = s as f32 / most as f32;
        let small = if s == most { None } else { image::scaled(p, (((p.w as f32 * k) as u32).max(1), ((p.h as f32 * k) as u32).max(1))).ok() };
        let q = small.as_ref().unwrap_or(p);
        let light = |x: usize, y: usize| {
            let c = &q.bgra[(y * q.w as usize + x) * 4..][..4];
            // What is transparent is paper.
            let paper = 255 - c[3] as u32;
            ((c[0] as u32 * 29 + c[1] as u32 * 150 + c[2] as u32 * 77) / 256 + paper).min(255) as u8
        };
        for turned in [false, true] {
            let mut img = rqrr::PreparedImage::prepare_from_greyscale(q.w as usize, q.h as usize, |x, y| if turned { 255 - light(x, y) } else { light(x, y) });
            for g in img.detect_grids() {
                let Ok((_, text)) = g.decode() else { continue };
                let (xs, ys) = (g.bounds.map(|b| b.x as f32 / k), g.bounds.map(|b| b.y as f32 / k));
                let (x0, x1) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
                let (y0, y1) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
                let r = rect(x0, y0, x1 - x0, y1 - y0);
                let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                if !text.is_empty() && !out.iter().any(|c| c.text == text && c.r.contains(cx, cy)) {
                    out.push(Code { text, r });
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out.order_by(|a, b| (a.r.y, a.r.x).partial_cmp(&(b.r.y, b.r.x)).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Where Windows sees faces.
pub fn faces(p: &Pixels) -> Result<Vec<Rect>> {
    if !FaceDetector::IsSupported()? {
        return Err(E_FAIL.into());
    }
    let find = FaceDetector::CreateAsync()?.join()?;
    let mut out: Vec<Rect> = vec![];
    // Small faces in a large picture are only seen in it as it is, large ones only when it is smaller.
    for most in [2400u32, 1000] {
        let k = (most as f32 / p.w.max(p.h) as f32).min(1.0);
        let small = if k < 1.0 { Some(image::scaled(p, ((p.w as f32 * k) as u32, (p.h as f32 * k) as u32))?) } else { None };
        let q = small.as_ref().unwrap_or(p);
        let grey: Vec<u8> = q.bgra.as_chunks::<4>().0.iter().map(|c| ((c[0] as u32 * 29 + c[1] as u32 * 150 + c[2] as u32 * 77) / 256) as u8).collect();
        let w = DataWriter::new()?;
        w.WriteBytes(&grey)?;
        let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Gray8, q.w as i32, q.h as i32)?;
        for f in find.DetectFacesAsync(&b)?.join()? {
            let f = f.FaceBox()?;
            let r = rect(f.X as f32 / k, f.Y as f32 / k, f.Width as f32 / k, f.Height as f32 / k);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            if !out.iter().any(|o| o.contains(cx, cy)) {
                out.push(r);
            }
        }
        if k >= 1.0 {
            break;
        }
    }
    Ok(out)
}
/// Everything in a picture that should not be seen by everybody, as far as it can be told.
pub fn private(p: &Pixels) -> Vec<(Kind, Rect)> {
    let mut v: Vec<(Kind, Rect)> = faces(p).unwrap_or_default().into_iter().map(|r| (Kind::Face, r.inset(-r.w * 0.12, -r.h * 0.18))).collect();
    if let Ok(w) = snap::words(p) {
        v.extend(private::find(&w).into_iter().map(|(k, r)| (k, r.inset(-r.h * 0.3, -r.h * 0.2))));
    }
    // Nothing outside of the picture.
    let (w, h) = (p.w as f32, p.h as f32);
    for (_, r) in &mut v {
        let (x, y) = (r.x.max(0.0), r.y.max(0.0));
        *r = rect(x, y, r.right().min(w) - x, r.bottom().min(h) - y);
    }
    v.retain(|(_, r)| r.w > 1.0 && r.h > 1.0);
    v
}

/// Several pictures on one white sheet.
pub fn collage(from: &[String], step: &dyn Fn(f32) -> bool) -> Result<Pixels> {
    const WIDE: f32 = 3000.0;
    const GAP: f32 = 24.0;
    let sizes: Vec<(f32, f32)> = from.iter().map(|f| image::size(f).map(|s| (s.0 as f32, s.1 as f32))).collect::<Result<_>>()?;
    let (places, h) = rancor_core::collage::rows(&sizes, WIDE, GAP);
    let (w, h) = (WIDE as usize, h.round() as usize);
    let mut out = Pixels { w: w as u32, h: h as u32, bgra: vec![255; w * h * 4] };
    for (i, (f, r)) in from.iter().zip(&places).enumerate() {
        if !step(i as f32 / from.len() as f32) {
            return Err(windows::Win32::Foundation::E_ABORT.into());
        }
        let (x, y) = (r.x.round() as usize, r.y.round() as usize);
        let (pw, ph) = ((r.right().round() as usize).min(w) - x, (r.bottom().round() as usize).min(h) - y);
        let p = image::on_paper(&image::scaled(&image::load(f, (pw.max(ph) * 2) as u32)?, (pw as u32, ph as u32))?);
        for l in 0..ph {
            let to = ((y + l) * w + x) * 4;
            out.bgra[to..to + pw * 4].copy_from_slice(&p.bgra[l * pw * 4..(l + 1) * pw * 4]);
        }
    }
    Ok(out)
}

/// The bytes of a WebP file. `quality` 0–1; nothing is lost at 1.
pub fn webp(p: &Pixels, quality: f32) -> Option<Vec<u8>> {
    if p.w > 16383 || p.h > 16383 {
        return None;
    }
    // It wants the colours as they are, not already mixed with nothing.
    let mut b = p.bgra.clone();
    for q in b.as_chunks_mut::<4>().0.iter_mut().filter(|q| !matches!(q[3], 0 | 255)) {
        let a = q[3] as u32;
        (0..3).for_each(|i| q[i] = (q[i] as u32 * 255 / a).min(255) as u8);
    }
    unsafe {
        let mut to = std::ptr::null_mut();
        let (w, h) = (p.w as i32, p.h as i32);
        let n = if quality >= 1.0 { libwebp_sys::WebPEncodeLosslessBGRA(b.as_ptr(), w, h, w * 4, &mut to) } else { libwebp_sys::WebPEncodeBGRA(b.as_ptr(), w, h, w * 4, quality * 100.0, &mut to) };
        if n == 0 || to.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(to, n).to_vec();
        libwebp_sys::WebPFree(to as _);
        Some(v)
    }
}
/// The picture in the bytes of a WebP file, for computers where Windows does not know them.
pub fn from_webp(b: &[u8]) -> Option<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        let p = libwebp_sys::WebPDecodeBGRA(b.as_ptr(), b.len(), &mut w, &mut h);
        if p.is_null() {
            return None;
        }
        let mut bgra = std::slice::from_raw_parts(p, w as usize * h as usize * 4).to_vec();
        libwebp_sys::WebPFree(p as _);
        for q in bgra.as_chunks_mut::<4>().0.iter_mut().filter(|q| q[3] < 255) {
            let a = q[3] as u32;
            (0..3).for_each(|i| q[i] = (q[i] as u32 * a / 255) as u8);
        }
        Some(Pixels { w: w as u32, h: h as u32, bgra })
    }
}
/// How large it is, without reading all of it.
pub fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    let (mut w, mut h) = (0, 0);
    let ok = unsafe { libwebp_sys::WebPGetInfo(b.as_ptr(), b.len(), &mut w, &mut h) };
    (ok != 0 && w > 0 && h > 0).then_some((w as u32, h as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A code as a camera sees it from the side: every corner somewhere else, and a little noise.
    fn photo(text: &str, to: [(f32, f32); 4], dark: bool) -> Pixels {
        let c = rancor_core::qr::Code::of(text).unwrap();
        let n = c.side as f32 + 8.0;
        let (w, h) = (1400usize, 1000usize);
        // The inverse of a view of a square: solved for every dot by a few steps.
        let [a, b, d, e] = to;
        let mut bgra = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let (mut u, mut v) = (0.5f32, 0.5f32);
                for _ in 0..8 {
                    let p = |i: fn((f32, f32)) -> f32| (1.0 - v) * ((1.0 - u) * i(a) + u * i(b)) + v * ((1.0 - u) * i(d) + u * i(e));
                    let du = |i: fn((f32, f32)) -> f32| (1.0 - v) * (i(b) - i(a)) + v * (i(e) - i(d));
                    let dv = |i: fn((f32, f32)) -> f32| (1.0 - u) * (i(d) - i(a)) + u * (i(e) - i(b));
                    let (ex, ey) = (x as f32 - p(|q| q.0), y as f32 - p(|q| q.1));
                    let (m, n, o, q) = (du(|q| q.0), dv(|q| q.0), du(|q| q.1), dv(|q| q.1));
                    let det = m * q - n * o;
                    u += (ex * q - ey * n) / det;
                    v += (ey * m - ex * o) / det;
                }
                let on = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
                let (i, j) = ((u * n) as i32 - 4, (v * n) as i32 - 4);
                let black = on && (0..c.side as i32).contains(&i) && (0..c.side as i32).contains(&j) && c.at(i as usize, j as usize);
                let noise = ((x * 7919 + y * 104_729) % 23) as u8;
                let light: u8 = if on != black {
                    225
                } else if on {
                    35
                } else {
                    120
                };
                let l: u8 = if dark && on { 255 - light } else { light };
                bgra.extend([l.saturating_add(noise / 2), l, l.saturating_sub(noise / 2), 255]);
            }
        }
        Pixels { w: w as u32, h: h as u32, bgra }
    }
    #[test]
    fn a_code_is_read_at_an_angle() {
        let url = "https://example.com/a?b=1";
        for (to, dark) in [
            ([(300.0, 150.0), (900.0, 150.0), (300.0, 750.0), (900.0, 750.0)], false),
            ([(420.0, 180.0), (980.0, 260.0), (330.0, 700.0), (900.0, 860.0)], false),
            ([(420.0, 180.0), (980.0, 260.0), (330.0, 700.0), (900.0, 860.0)], true),
        ] {
            let v = codes(&photo(url, to, dark));
            assert_eq!(v.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), [url], "{to:?} {dark}");
            assert!(v[0].r.contains(650.0, 500.0));
        }
        assert_eq!(codes(&Pixels { w: 300, h: 300, bgra: vec![200; 360_000] }), []);
    }
    #[test]
    fn webp_there_and_back() {
        unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let p = Pixels { w: 64, h: 40, bgra: (0..64 * 40).flat_map(|i| if i % 64 < 32 { [200, 100, 50, 255] } else { [0, 0, 0, 0] }).collect() };
        let b = webp(&p, 1.0).unwrap();
        assert_eq!(from_webp(&b).unwrap().bgra, p.bgra);
        let q = from_webp(&webp(&p, 0.86).unwrap()).unwrap();
        assert!((q.w, q.h) == (64, 40) && q.bgra[0].abs_diff(200) < 12 && q.bgra[63 * 4 + 3] == 0);
        // Where Windows does not know them we do it alone.
        assert_eq!(webp_size(&b), Some((64, 40)));
        assert_eq!(image::own_webp(&b, 32).map(|p| (p.w, p.h)).unwrap(), (32, 20));
        assert!(webp_size(b"RIFF").is_none());
        // Under its own name it is read by whoever can.
        let f = std::env::temp_dir().join(format!("rancor-{}.webp", std::process::id()));
        image::save(&f, &p).unwrap();
        assert_eq!(image::load(&f.to_string_lossy(), 32).map(|p| (p.w, p.h)).unwrap(), (32, 20));
        let s = collage(&vec![f.to_string_lossy().into_owned(); 5], &|_| true).unwrap();
        assert!(s.w == 3000 && s.h > 600 && s.bgra[..4] == [255; 4]);
        std::fs::remove_file(&f).unwrap();
    }
}

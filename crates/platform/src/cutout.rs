//! Cut out what a picture is about. A small free model says what belongs to it, Windows runs it on this computer, and
//! the edge is worked out from the picture itself, so that hair stays hair.
use crate::image::{self, Pixels};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{E_ABORT, E_FAIL};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::AI::MachineLearning::*;

/// The option of our program that does it: what it takes in memory is gone afterwards.
pub const OPTION: &str = "--cut-out";
/// A model: what it is called here, where it comes from, how large it is, what it has to be, and what it wants to see.
struct Model {
    name: &'static str,
    from: &'static str,
    size: usize,
    sum: &'static str,
    taste: Taste,
}
/// Both are free for everybody (Apache 2.0): MODNet by Zhanghan Ke and others, U²-Net by Xuebin Qin and others.
const HAIR: Model = Model {
    name: "modnet.onnx",
    from: "https://huggingface.co/Xenova/modnet/resolve/main/onnx/model.onnx",
    size: 25_888_640,
    sum: "07c308cf0fc7e6e8b2065a12ed7fc07e1de8febb7dc7839d7b7f15dd66584df9",
    taste: Taste { side: 512, mean: [0.5; 3], dev: [0.5; 3], shape: true },
};
const THING: Model = Model {
    name: "u2netp.onnx",
    from: "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx",
    size: 4_574_861,
    sum: "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8",
    taste: Taste { side: 320, mean: [0.485, 0.456, 0.406], dev: [0.229, 0.224, 0.225], shape: false },
};
/// What has to be fetched once, in bytes.
pub const SIZE: usize = HAIR.size + THING.size;

fn at(m: &Model) -> PathBuf {
    crate::util::data_dir().join("models").join(m.name)
}
/// Is everything here?
pub fn have() -> bool {
    [HAIR, THING].iter().all(|m| std::fs::metadata(at(m)).is_ok_and(|f| f.len() == m.size as u64))
}
pub fn forget() {
    [HAIR, THING].iter().for_each(|m| _ = std::fs::remove_file(at(m)));
}
/// Fetch what is missing. `step` hears how far it is. What comes has to be exactly what it was when it was tried.
pub fn fetch(step: &dyn Fn(f32)) -> bool {
    let mut before = 0;
    for m in [HAIR, THING] {
        let to = at(&m);
        if std::fs::metadata(&to).is_ok_and(|f| f.len() == m.size as u64) {
            before += m.size;
            continue;
        }
        let Ok(b) = crate::web::fetch(m.from, m.size, |n| step((before + n) as f32 / SIZE as f32)) else { return false };
        let _ = std::fs::create_dir_all(to.parent().unwrap());
        let part = to.with_extension("part");
        if crate::util::sha256(&b) != m.sum || std::fs::write(&part, b).and_then(|_| std::fs::rename(&part, &to)).is_err() {
            return false;
        }
        before += m.size;
    }
    true
}
/// Cut out what is in this picture, and wait for it.
pub fn make(from: &str, to: &Path, go_on: &dyn Fn(f32) -> bool) -> Result<()> {
    let mut c = std::env::current_exe()
        .and_then(|e| Command::new(e).arg(OPTION).arg(from).arg(to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn())
        .map_err(|_| Error::from(E_FAIL))?;
    let since = Instant::now();
    loop {
        if let Ok(Some(s)) = c.try_wait() {
            return if s.success() && to.exists() { Ok(()) } else { Err(E_FAIL.into()) };
        }
        // Nobody knows how far it is; it takes about so long.
        if !go_on(1.0 - (-since.elapsed().as_secs_f32() / 1.5).exp()) || since.elapsed() > Duration::from_secs(120) {
            let _ = c.kill();
            let _ = c.wait();
            let _ = std::fs::remove_file(to);
            return Err(E_ABORT.into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}
/// The other side.
pub fn serve(from: &str, to: &str) -> bool {
    let work = || -> Result<()> {
        let p = image::load(from, 6000)?;
        // What is transparent already does not count.
        let seen = image::on_paper(&p);
        let one = |m: &Model| ask(&at(m).to_string_lossy(), &m.taste, &seen);
        let m = both(&one(&HAIR)?, &one(&THING)?)?;
        image::save(Path::new(to), &apply(&p, &m)?)
    };
    work().is_ok()
}

/// What a model wants to see.
#[derive(Clone, Copy, Debug)]
pub struct Taste {
    /// Its pictures are so large.
    pub side: u32,
    pub mean: [f32; 3],
    pub dev: [f32; 3],
    /// Keep the shape of the picture; the shorter side is `side` then.
    pub shape: bool,
}
/// How much of each dot belongs to it, 0–1.
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

pub fn ask(model: &str, t: &Taste, p: &Pixels) -> Result<Mask> {
    let size = if t.shape {
        let k = t.side as f32 / p.w.min(p.h) as f32;
        let to = |v: u32| ((v as f32 * k / 32.0).round() as u32).max(1) * 32;
        (to(p.w), to(p.h))
    } else {
        (t.side, t.side)
    };
    let s = image::scaled(p, size)?;
    let (w, h) = (size.0 as usize, size.1 as usize);
    let mut v = vec![0f32; w * h * 3];
    for (i, q) in s.bgra.as_chunks::<4>().0.iter().enumerate() {
        for c in 0..3 {
            v[c * w * h + i] = (q[2 - c] as f32 / 255.0 - t.mean[c]) / t.dev[c];
        }
    }
    let m = LearningModel::LoadFromFilePath(&HSTRING::from(model))?;
    let (from, to) = (m.InputFeatures()?.GetAt(0)?.Name()?, m.OutputFeatures()?.GetAt(0)?.Name()?);
    let run = LearningModelSession::CreateFromModelOnDevice(&m, &LearningModelDevice::Create(LearningModelDeviceKind::Cpu)?)?;
    let b = LearningModelBinding::CreateFromSession(&run)?;
    b.Bind(&from, &TensorFloat::CreateFromShapeArrayAndDataArray(&[1, 3, h as i64, w as i64], &v)?)?;
    let out = run.Evaluate(&b, h!(""))?.Outputs()?.Lookup(&to)?.cast::<TensorFloat>()?;
    let shape: Vec<i64> = out.Shape()?.into_iter().collect();
    let (h, w) = match shape[..] {
        [.., h, w] => (h as usize, w as usize),
        _ => return Err(E_FAIL.into()),
    };
    let mut v = vec![0f32; w * h];
    let all = out.GetAsVectorView()?;
    let mut at = 0;
    while at < v.len() {
        let mut part = vec![0f32; (v.len() - at).min(1 << 16)];
        let n = all.GetMany(at as u32, &mut part)? as usize;
        if n == 0 {
            return Err(E_FAIL.into());
        }
        v[at..at + n].copy_from_slice(&part[..n]);
        at += n;
    }
    Ok(Mask { w, h, v })
}

/// Both together. One knows people down to their hair, the other one sees that there is something at all.
pub fn both(hair: &Mask, thing: &Mask) -> Result<Mask> {
    let as_picture = |m: &Mask| Pixels { w: m.w as u32, h: m.h as u32, bgra: m.v.iter().flat_map(|v| [(v.clamp(0.0, 1.0) * 255.0) as u8, 0, 0, 255]).collect() };
    let t = image::scaled(&as_picture(thing), (hair.w as u32, hair.h as u32))?;
    let mut v: Vec<f32> = hair
        .v
        .iter()
        .zip(t.bgra.as_chunks::<4>().0)
        .map(|(a, q)| {
            // It is vague about its edges: only what it is sure of counts.
            let k = ((q[0] as f32 / 255.0 - 0.45) / 0.45).clamp(0.0, 1.0);
            a.max(k * k * (3.0 - 2.0 * k))
        })
        .collect();
    specks(&mut v, hair.w, hair.h);
    Ok(Mask { w: hair.w, h: hair.h, v })
}
/// Small pieces far from everything else were a mistake.
fn specks(v: &mut [f32], w: usize, h: usize) {
    const SEEN: f32 = 0.1;
    let mut part = vec![0u32; w * h];
    let mut sizes = vec![0usize];
    for from in 0..w * h {
        if v[from] < SEEN || part[from] != 0 {
            continue;
        }
        let me = sizes.len() as u32;
        let (mut todo, mut n) = (vec![from], 0);
        part[from] = me;
        while let Some(k) = todo.pop() {
            n += 1;
            let (x, y) = (k % w, k / w);
            for (go, to) in [(x > 0, k.wrapping_sub(1)), (x + 1 < w, k + 1), (y > 0, k.wrapping_sub(w)), (y + 1 < h, k + w)] {
                if go && part[to] == 0 && v[to] >= SEEN {
                    part[to] = me;
                    todo.push(to);
                }
            }
        }
        sizes.push(n);
    }
    let most = sizes.iter().copied().max().unwrap_or(0);
    v.iter_mut().zip(part).for_each(|(v, p)| {
        if p == 0 || sizes[p as usize] * 12 < most {
            *v = 0.0;
        }
    });
}
/// The mean of a square around every dot.
fn mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let line = |v: &[f32], w: usize, h: usize| {
        let mut out = vec![0f32; w * h];
        for y in 0..h {
            let l = &v[y * w..(y + 1) * w];
            let (mut sum, mut n) = (l[..r.min(w)].iter().map(|x| *x as f64).sum::<f64>(), r.min(w));
            for x in 0..w {
                if x + r < w {
                    sum += l[x + r] as f64;
                    n += 1;
                }
                if x > r {
                    sum -= l[x - r - 1] as f64;
                    n -= 1;
                }
                // On its side, so that the other way is the same work.
                out[x * h + y] = (sum / n as f64) as f32;
            }
        }
        out
    };
    line(&line(v, w, h), h, w)
}
/// The mask follows the edges of the picture: where the picture has a hair, the mask gets one.
fn follow(light: &[f32], mask: &[f32], w: usize, h: usize, r: usize, eps: f32) -> Vec<f32> {
    let mul = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).collect::<Vec<_>>();
    let (i, p) = (mean(light, w, h, r), mean(mask, w, h, r));
    let (ii, ip) = (mean(&mul(light, light), w, h, r), mean(&mul(light, mask), w, h, r));
    let (mut a, mut b) = (vec![0f32; w * h], vec![0f32; w * h]);
    for k in 0..w * h {
        a[k] = (ip[k] - i[k] * p[k]) / (ii[k] - i[k] * i[k] + eps);
        b[k] = p[k] - a[k] * i[k];
    }
    let (a, b) = (mean(&a, w, h, r), mean(&b, w, h, r));
    (0..w * h).map(|k| (a[k] * light[k] + b[k]).clamp(0.0, 1.0)).collect()
}
/// The picture with everything else gone.
pub fn apply(p: &Pixels, m: &Mask) -> Result<Pixels> {
    let (w, h) = (p.w as usize, p.h as usize);
    let small = Pixels { w: m.w as u32, h: m.h as u32, bgra: m.v.iter().flat_map(|v| [(v.clamp(0.0, 1.0) * 255.0) as u8, 0, 0, 255]).collect() };
    let big = image::scaled(&small, (p.w, p.h))?;
    let mask: Vec<f32> = big.bgra.as_chunks::<4>().0.iter().map(|q| q[0] as f32 / 255.0).collect();
    let px = p.bgra.as_chunks::<4>().0;
    let light: Vec<f32> = px.iter().map(|q| (q[0] as f32 * 0.11 + q[1] as f32 * 0.59 + q[2] as f32 * 0.3) / 255.0).collect();
    let r = (w.max(h) / 160).clamp(2, 40);
    let mut a = follow(&light, &mask, w, h, r, 1e-4);
    // Only at the edge: what is well inside or outside stays that.
    for (a, m) in a.iter_mut().zip(&mask) {
        let edge = 1.0 - (2.0 * m - 1.0).abs().powi(6);
        *a = *a * edge + m * (1.0 - edge);
    }
    for v in &mut a {
        *v = ((*v - 0.04) / 0.92).clamp(0.0, 1.0);
    }
    // At the edge the colour is a mix with what was behind. Take that out again.
    let r = (w.max(h) / 60).max(3);
    let blur = |f: &dyn Fn(usize) -> f32| mean(&(0..w * h).map(f).collect::<Vec<_>>(), w, h, r);
    let part = blur(&|k| a[k]);
    let mut out = vec![0u8; w * h * 4];
    for c in 0..3 {
        let front = blur(&|k| px[k][c] as f32 * a[k]);
        let back = blur(&|k| px[k][c] as f32 * (1.0 - a[k]));
        for k in 0..w * h {
            let (f, b) = (front[k] / part[k].max(1e-3), back[k] / (1.0 - part[k]).max(1e-3));
            let i = px[k][c] as f32;
            let f = if a[k] > 0.995 { i } else { f + a[k] * (i - a[k] * f - (1.0 - a[k]) * b) };
            out[k * 4 + c] = (f.clamp(0.0, 255.0) * a[k]) as u8;
        }
    }
    a.iter().zip(px).enumerate().for_each(|(k, (a, q))| out[k * 4 + 3] = (a * 255.0).min(q[3] as f32) as u8);
    let p = Pixels { w: p.w, h: p.h, bgra: out };
    // Nothing around it but a little air.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    a.iter().enumerate().filter(|(_, a)| **a > 0.05).for_each(|(k, _)| {
        (x0, y0) = (x0.min(k % w), y0.min(k / w));
        (x1, y1) = (x1.max(k % w + 1), y1.max(k / w + 1));
    });
    if x1 <= x0 {
        return Err(E_FAIL.into());
    }
    let air = w.max(h) / 100;
    let (x0, y0) = (x0.saturating_sub(air), y0.saturating_sub(air));
    let (x1, y1) = ((x1 + air).min(w), (y1 + air).min(h));
    Ok(p.cut(rancor_core::rect(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_mask_follows_the_picture() {
        unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        // A dark square on light ground, and a mask that is off by a little and has a speck.
        let (w, h) = (200usize, 120usize);
        let inside = |x: usize, y: usize| (60..140).contains(&x) && (30..90).contains(&y);
        let p = Pixels { w: 200, h: 120, bgra: (0..w * h).flat_map(|k| if inside(k % w, k / w) { [20, 30, 200, 255] } else { [230, 230, 230, 255] }).collect() };
        let v: Vec<f32> = (0..50 * 30)
            .map(|k| {
                let (x, y) = (k % 50, k / 50);
                (((15..35).contains(&x) && (8..22).contains(&y)) || (x == 2 && y == 2)) as u8 as f32
            })
            .collect();
        let m = Mask { w: 50, h: 30, v };
        let empty = Mask { w: 50, h: 30, v: vec![0.0; 1500] };
        let m = both(&empty, &m).unwrap();
        assert_eq!(m.v[2 * 50 + 2], 0.0, "the speck");
        let c = apply(&p, &m).unwrap();
        assert!(c.w < 100 && c.h < 80, "{} {}", c.w, c.h);
        let mid = &c.bgra[((c.h / 2 * c.w + c.w / 2) * 4) as usize..][..4];
        assert_eq!(mid, [20, 30, 200, 255]);
        assert!(c.bgra[3] < 20);
    }
}

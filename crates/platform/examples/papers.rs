//! Every PDF in a folder is written anew, turned, put together with another one, locked and opened again, and Windows
//! draws its pages before and after. `papers <folder>`
use rancor_platform::image::Pixels;
use rancor_platform::paper::{self, Book, Mark, Sheet};
use rancor_platform::pdf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

fn draw(p: &str, key: &str, pages: &[usize]) -> Option<Vec<Pixels>> {
    let mut v = vec![];
    pdf::draw(p, key, pages, 300, &mut |_, p| {
        v.push(p);
        true
    })
    .ok()?;
    Some(v)
}
/// How many of a thousand dots are clearly different.
fn off(a: &Pixels, b: &Pixels) -> usize {
    if (a.w, a.h) != (b.w, b.h) {
        return 1000;
    }
    let n = a.bgra.as_chunks::<4>().0.iter().zip(b.bgra.as_chunks::<4>().0).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 48)).count();
    n * 1000 / (a.w * a.h) as usize
}
fn main() {
    let dir = std::env::args().nth(1).expect("a folder");
    let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path().to_string_lossy().into_owned()).filter(|p| p.ends_with(".pdf")).collect();
    all.sort();
    let other = all.iter().find(|p| paper::pages(p, "").is_ok_and(|n| n > 1) && draw(p, "", &[0, 1]).is_some()).unwrap().clone();
    let (next, said) = (AtomicUsize::new(0), Mutex::new(vec![]));
    let since = std::time::Instant::now();
    std::thread::scope(|s| {
        for t in 0..4 {
            let (all, other, next, said) = (&all, &other, &next, &said);
            s.spawn(move || {
                unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
                let to = std::env::temp_dir().join(format!("rancor-papers-{}-{t}.pdf", std::process::id()));
                let path = to.to_string_lossy().into_owned();
                while let Some(p) = all.get(next.fetch_add(1, Relaxed)) {
                    let name = p.rsplit('\\').next().unwrap();
                    let n = match paper::pages(p, "") {
                        Ok(n) => n,
                        Err(e) => {
                            let win = draw(p, "", &[0]).is_some();
                            said.lock().unwrap().push(format!("{} {name}: {e:?}, Windows {}", if win { "BAD " } else { "skip" }, if win { "opens it" } else { "does not open it either" }));
                            continue;
                        }
                    };
                    let look: Vec<usize> = (0..n.min(3)).collect();
                    let Some(was) = draw(p, "", &look) else {
                        said.lock().unwrap().push(format!("skip {name}: Windows does not draw it"));
                        continue;
                    };
                    let file = |p: &str| (p.to_string(), String::new());
                    let mut bad = vec![];
                    let mut blank = false;
                    let mut one = |what: &str, b: Book, key: &str, at: &[usize], want: &[Pixels]| {
                        if let Err(e) = paper::write(&b, &to, &|_| true) {
                            return bad.push(format!("{what} {e:?}"));
                        }
                        match draw(&path, key, at) {
                            None => bad.push(format!("{what} does not open")),
                            Some(v) => {
                                if let Some(o) = v.iter().zip(want).map(|(a, b)| off(a, b)).max().filter(|o| *o > 4) {
                                    bad.push(format!("{what} looks different: {o}"));
                                }
                            }
                        }
                    };
                    one("again", Book { files: vec![file(p)], ..Default::default() }, "", &look, &was);
                    one("locked", Book { files: vec![file(p)], lock: Some("zażółć 1".into()), ..Default::default() }, "zażółć 1", &look, &was);
                    if draw(&path, "wrong", &[0]).is_some() || paper::pages(&path, "wrong").is_ok() || paper::pages(&path, "zażółć 1") != Ok(n) {
                        said.lock().unwrap().push(format!("BAD  {name}: the lock does not hold"));
                    }
                    one(
                        "second",
                        Book {
                            files: vec![file(other), file(p)],
                            sheets: std::iter::once(Sheet::default()).chain(look.iter().map(|i| Sheet { file: 1, page: *i, turn: 0 })).collect(),
                            ..Default::default()
                        },
                        "",
                        &look.iter().map(|i| i + 1).collect::<Vec<_>>(),
                        &was,
                    );
                    one(
                        "around",
                        Book {
                            files: vec![file(p)],
                            sheets: vec![Sheet { page: 0, ..Default::default() }; 2],
                            marks: vec![(1, Mark::Text { at: (0.4, 0.4), size: 30.0, text: "Zażółć".into(), color: [1.0, 0.0, 0.0], turn: 0 })],
                            ..Default::default()
                        },
                        "",
                        &[0],
                        &was,
                    );
                    if draw(&path, "", &[1]).is_none_or(|v| off(&v[0], &was[0]) == 0) {
                        blank = true;
                    }
                    one("lean", Book { files: vec![file(p)], lean: true, ..Default::default() }, "", &look, &was);
                    if blank {
                        bad.push("nothing was written on it".into());
                    }
                    said.lock().unwrap().push(format!("{} {name}: {n} {} fields {}", if bad.is_empty() { "ok  " } else { "BAD " }, paper::fields(p, "").len(), bad.join(", ")));
                }
                let _ = std::fs::remove_file(&to);
            });
        }
    });
    // Locks made by other programs: `papers <folder> <file> <password> …`
    for c in std::env::args().skip(2).collect::<Vec<_>>().chunks(2) {
        println!("{} {}", c[0], draw(&c[0], &c[1], &[0]).is_some() && draw(&c[0], "wrong", &[0]).is_none());
    }
    let mut v = said.into_inner().unwrap();
    v.sort();
    v.iter().filter(|l| !l.starts_with("ok")).for_each(|l| println!("{l}"));
    println!("{} fine of {}, {:?}", v.iter().filter(|l| l.starts_with("ok")).count(), all.len(), since.elapsed());
}

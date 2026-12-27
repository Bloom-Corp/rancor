//! The files of a photo library: finding them, what is known about each, and small pictures of all of them in one file.
use crate::image::{self, Pixels};
use crate::util::to_local;
use rancor_core::exif::{self, Facts};
use rancor_core::listing::{Item, Kind};
use rancor_core::photos::Shot;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::HSTRING;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT};

/// The longer side of a small picture.
pub const SMALL: u32 = 320;
/// How much of a file is read to find out what the camera wrote.
const HEAD: u64 = 256 * 1024;

/// Every photo and film below these folders. `go_on` is asked in every folder.
pub fn walk(roots: &[String], go_on: impl Fn() -> bool) -> Option<Vec<Item>> {
    walk_for(roots, go_on, |i| i.kind == Kind::Video || i.kind == Kind::Image && !["svg", "ico", "icns", "cur"].contains(&rancor_core::listing::extension(&i.name).as_str()))
}
/// Everything of one kind below these folders.
pub fn walk_for(roots: &[String], go_on: impl Fn() -> bool, keep: impl Fn(&Item) -> bool) -> Option<Vec<Item>> {
    let (mut out, mut seen) = (vec![], std::collections::HashSet::new());
    let mut open: Vec<(String, u8)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, deep)) = open.pop() {
        if !go_on() {
            return None;
        }
        if deep > 24 || !seen.insert(dir.to_lowercase()) {
            continue;
        }
        for i in crate::folder::list(&dir).unwrap_or_default() {
            if i.hidden {
                continue;
            }
            match i.kind {
                Kind::Folder => open.push((i.path, deep + 1)),
                _ if keep(&i) => out.push(i),
                _ => {}
            }
        }
    }
    Some(out)
}
/// It lies only on the net: to read it would be to download it.
fn far(path: &str) -> bool {
    const FAR: u32 = 0x1000 | 0x40000 | 0x400000;
    std::fs::metadata(path).is_ok_and(|m| m.file_attributes() & FAR != 0)
}
/// What the camera wrote into it.
pub fn facts(path: &str) -> Option<Facts> {
    let mut b = vec![];
    File::open(path).ok()?.take(HEAD).read_to_end(&mut b).ok()?;
    exif::facts(&b)
}
struct Known(IPropertyStore);
impl Known {
    fn of(path: &str) -> Option<Known> {
        unsafe { SHGetPropertyStoreFromParsingName(&HSTRING::from(path), None, GPS_DEFAULT) }.ok().map(Known)
    }
    fn get(&self, k: &windows::Win32::Foundation::PROPERTYKEY) -> Option<PROPVARIANT> {
        unsafe { self.0.GetValue(k) }.ok().filter(|v| !v.is_empty())
    }
    fn number(&self, k: &windows::Win32::Foundation::PROPERTYKEY) -> Option<u64> {
        let v = self.get(k)?;
        u64::try_from(&v).ok().or_else(|| u32::try_from(&v).ok().map(u64::from))
    }
    fn words(&self, k: &windows::Win32::Foundation::PROPERTYKEY) -> String {
        use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
        let Some(v) = self.get(k) else { return String::new() };
        unsafe {
            PropVariantToStringAlloc(&v).map_or(String::new(), |p| {
                let s = p.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s.trim().into()
            })
        }
    }
    fn time(&self, k: &windows::Win32::Foundation::PROPERTYKEY) -> Option<i64> {
        let t = unsafe { windows::Win32::System::Com::StructuredStorage::PropVariantToFileTime(&self.get(k)?, windows::Win32::System::Variant::PSTF_UTC) }.ok()?;
        let n = (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        // Films without a date say 1904 or 1970.
        Some(n as i64 / 10_000_000 - 11_644_473_600).filter(|t| *t > 100_000_000).map(to_local)
    }
}
/// All that is to be known about a file, without its picture.
pub fn about(i: &Item) -> Shot {
    let mut s = Shot { path: i.path.clone(), size: i.size, modified: i.modified, film: i.kind == Kind::Video, hue: 0x808080, ..Default::default() };
    let mut taken = None;
    if !far(&i.path) {
        if s.film {
            if let Some(k) = Known::of(&i.path) {
                s.secs = (k.number(&PKEY_Media_Duration).unwrap_or(0) / 10_000_000) as u32;
                taken = k.time(&PKEY_Media_DateEncoded);
                (s.w, s.h) = (k.number(&PKEY_Video_FrameWidth).unwrap_or(0) as u16, k.number(&PKEY_Video_FrameHeight).unwrap_or(0) as u16);
            }
        } else if let Some(f) = facts(&i.path) {
            (taken, s.place) = (f.taken, f.place);
        } else if matches!(rancor_core::listing::extension(&i.name).as_str(), "heic" | "heif" | "avif" | "dng" | "cr2" | "cr3" | "nef" | "arw") {
            taken = Known::of(&i.path).and_then(|k| k.time(&PKEY_Photo_DateTaken));
        }
    }
    // A copy is newer than the photo, so of the two dates of a file the older one is nearer to the truth.
    s.taken = taken.or_else(|| exif::named(&i.name)).unwrap_or(i.modified.min(i.added));
    s
}
/// A song or a film, with what is written into it.
pub fn tune(i: &Item) -> rancor_core::tunes::Tune {
    let mut t = rancor_core::tunes::Tune { path: i.path.clone(), size: i.size, modified: i.modified, film: i.kind == Kind::Video, ..Default::default() };
    if let Some(k) = Known::of(&i.path).filter(|_| !far(&i.path)) {
        t.secs = (k.number(&PKEY_Media_Duration).unwrap_or(0) / 10_000_000) as u32;
        if !t.film {
            (t.title, t.artist, t.album, t.of) = (k.words(&PKEY_Title), k.words(&PKEY_Music_Artist), k.words(&PKEY_Music_AlbumTitle), k.words(&PKEY_Music_AlbumArtist));
            t.track = k.number(&PKEY_Music_TrackNumber).unwrap_or(0) as u16;
            t.year = k.number(&PKEY_Media_Year).unwrap_or(0) as u16;
            // "2/3": the second of three.
            t.disc = k.words(&PKEY_Music_PartOfSet).split('/').next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        }
    }
    t.guess();
    t
}
/// A small picture of it, how large it really is, and its middle colour.
pub fn small(path: &str, film: bool) -> Option<(Pixels, (u32, u32), u32)> {
    let far = far(path);
    let p = if film || far { None } else { image::load(path, SMALL).ok() };
    let mut p = p.or_else(|| crate::apps::thumbnail(path, SMALL as i32))?;
    let most = p.w.max(p.h);
    if most > SMALL {
        p = p.shrink((p.w * SMALL / most).max(1), (p.h * SMALL / most).max(1));
    }
    let size = if film || far { (0, 0) } else { image::size(path).unwrap_or((p.w, p.h)) };
    let (mut sum, mut n) = ([0u64; 3], 0);
    for q in p.bgra.as_chunks::<4>().0.iter().step_by(37) {
        (0..3).for_each(|i| sum[i] += q[i] as u64);
        n += 1;
    }
    let m = |i: usize| (sum[i] / n.max(1)) as u32;
    Some((p, size, m(2) << 16 | m(1) << 8 | m(0)))
}

/// Small pictures, one after the other in a file.
pub struct Pack {
    path: PathBuf,
    file: Mutex<Option<(File, u64)>>,
}
impl Pack {
    pub fn new(path: &Path) -> Pack {
        Pack { path: path.into(), file: Mutex::new(None) }
    }
    fn with<T>(&self, f: impl FnOnce(&mut File, &mut u64) -> Option<T>) -> Option<T> {
        let mut g = self.file.lock().unwrap();
        if g.is_none() {
            std::fs::create_dir_all(self.path.parent()?).ok()?;
            let mut f = File::options().read(true).write(true).create(true).truncate(false).open(&self.path).ok()?;
            let end = f.seek(SeekFrom::End(0)).ok()?;
            *g = Some((f, end));
        }
        let (a, b) = g.as_mut()?;
        f(a, b)
    }
    /// Transparent pictures keep that; all others are small.
    pub fn put(&self, p: &Pixels) -> Option<(u64, u32)> {
        let b = image::jpeg_at(&image::on_paper(p), 0.8).ok()?;
        self.with(|f, end| {
            f.seek(SeekFrom::Start(*end)).ok()?;
            f.write_all(&b).ok()?;
            let at = *end;
            *end += b.len() as u64;
            Some((at, b.len() as u32))
        })
    }
    pub fn get(&self, (at, n): (u64, u32), max: u32) -> Option<Pixels> {
        if n == 0 || n > 4_000_000 {
            return None;
        }
        let mut b = vec![0; n as usize];
        self.with(|f, _| (f.seek_read(&mut b, at).ok()? == b.len()).then_some(()))?;
        image::decode(&b, max).ok()
    }
    pub fn size(&self) -> u64 {
        std::fs::metadata(&self.path).map_or(0, |m| m.len())
    }
    /// Leave out what nobody needs any more. Answers where each of these is now.
    pub fn tidy(&self, used: &[(u64, u32)]) -> Option<Vec<(u64, u32)>> {
        let new = self.path.with_extension("new");
        let mut out = File::create(&new).ok()?;
        let (mut at, mut v) = (0, vec![]);
        for u in used {
            let mut b = vec![0; u.1 as usize];
            let there = self.with(|f, _| (f.seek_read(&mut b, u.0).ok()? == b.len()).then_some(())).is_some();
            if !there {
                b.clear();
            }
            out.write_all(&b).ok()?;
            v.push((at, b.len() as u32));
            at += b.len() as u64;
        }
        out.sync_all().ok()?;
        drop(out);
        let mut g = self.file.lock().unwrap();
        *g = None;
        std::fs::rename(&new, &self.path).ok()?;
        Some(v)
    }
}
/// What a language is called, in the language of Windows.
pub fn tongue(code: &str) -> String {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SLOCALIZEDDISPLAYNAME};
    let mut b = [0u16; 128];
    let n = if code.is_empty() { 0 } else { unsafe { GetLocaleInfoEx(&HSTRING::from(code), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut b)) } };
    if n > 1 {
        rancor_core::i18n::capital(&String::from_utf16_lossy(&b[..n as usize - 1]))
    } else {
        code.into()
    }
}
/// What a country is called, in the language of Rancor. Windows' list of all languages knows it; it is loaded when it is first asked.
pub fn land(code: &str) -> String {
    use windows::core::{s, PCSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    type Name = unsafe extern "C" fn(PCSTR, PCSTR, *mut u16, i32, *mut i32) -> i32;
    static NAME: std::sync::LazyLock<Option<Name>> = std::sync::LazyLock::new(|| unsafe {
        let dll = LoadLibraryExW(windows::core::w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(dll, s!("uloc_getDisplayCountry")).map(|f| std::mem::transmute(f))
    });
    if let Some(f) = *NAME {
        let place = format!("und_{code}\0");
        let (mut b, mut wrong) = ([0u16; 128], 0);
        let n = unsafe { f(PCSTR(place.as_ptr()), if rancor_core::i18n::polish() { s!("pl") } else { s!("en") }, b.as_mut_ptr(), 128, &mut wrong) };
        if wrong <= 0 && n > 0 && n < 128 {
            return String::from_utf16_lossy(&b[..n as usize]);
        }
    }
    windows_name(code)
}
fn windows_name(code: &str) -> String {
    use windows::Win32::Globalization::{GetGeoInfoEx, GEO_FRIENDLYNAME};
    let mut b = [0u16; 128];
    let n = unsafe { GetGeoInfoEx(&HSTRING::from(code), GEO_FRIENDLYNAME, Some(&mut b)) };
    if n > 1 {
        String::from_utf16_lossy(&b[..n as usize - 1])
    } else {
        code.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countries_have_names() {
        assert_eq!((land("FR"), land("JP")), ("France".into(), "Japan".into()));
        assert_eq!(land("??"), "??");
    }
    #[test]
    fn a_pack_keeps_pictures() {
        let dir = std::env::temp_dir().join(format!("rancor-pack-{}", std::process::id()));
        let p = Pack::new(&dir.join("a.bin"));
        let of = |v: u8| Pixels { w: 8, h: 6, bgra: vec![v; 8 * 6 * 4] };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let v: Vec<_> = [255u8, 128, 60].iter().map(|c| p.put(&Pixels { bgra: of(*c).bgra.as_chunks::<4>().0.iter().flat_map(|q| [q[0], q[1], q[2], 255]).collect(), ..of(*c) }).unwrap()).collect();
        let look = |k| p.get(k, 0).map(|x| (x.w, x.h, x.bgra[0]));
        assert!(look(v[1]).is_some_and(|x| (x.0, x.1) == (8, 6) && x.2.abs_diff(128) < 4));
        let n = p.tidy(&[v[2], v[0]]).unwrap();
        assert!(look(n[0]).is_some_and(|x| x.2.abs_diff(60) < 4) && look(n[1]).is_some_and(|x| x.2 > 250));
        assert_eq!(p.size(), (n[0].1 + n[1].1) as u64);
        // It goes on after that.
        assert!(p.put(&of(255)).is_some_and(|k| k.0 == p.size() - k.1 as u64));
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }
}

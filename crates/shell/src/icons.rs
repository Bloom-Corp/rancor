//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use rancor_platform::image::Pixels;
use rancor_platform::{apps, image};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Things in a folder of the dock.
pub const SHELF: &str = "shelf:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// Icons on the tile of the dock: `tile:`, two letters for the look, and the key of the icon itself.
pub const TILE: &str = "tile:";
/// Pixels of such a tile.
pub static TILE_SIZE: AtomicI32 = AtomicI32::new(112);

/// Apps of the phone: `phone:` and the name Apple knows them by. Only if the user wants them from there.
pub static STORE: AtomicBool = AtomicBool::new(false);

/// Pictures of apps from the last time. Windows takes some 25 ms for each of them, a file a small part of one.
mod kept {
    use super::*;
    use rancor_platform::util::{data_dir, now};
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::path::PathBuf;
    use std::time::Duration;

    /// Changes when they are made in another way.
    const MADE: u32 = 0x0001_4352;
    /// Then they are looked at again, and those nobody asked for are gone.
    const DAY: Duration = Duration::from_secs(20 * 3600);
    const MONTH: Duration = Duration::from_secs(30 * 86400);

    fn dir() -> PathBuf {
        data_dir().join("icons")
    }
    fn file(key: &str) -> PathBuf {
        let mut h = DefaultHasher::new();
        (key, SIZE.load(Relaxed), TILE_SIZE.load(Relaxed), MADE).hash(&mut h);
        dir().join(format!("{:016x}", h.finish()))
    }
    /// Only what Windows gives us for apps. A picture the user chose is a file already.
    pub fn wanted(key: &str) -> bool {
        let k = key.strip_prefix(TILE).and_then(|k| k.split_once(':')).map_or(key, |k| k.1);
        let own = [".png", ".jpg", ".jpeg", ".ico", ".webp", ".bmp"].iter().any(|e| k.to_lowercase().ends_with(e));
        let other = ["folder:", SHELF, "preview:", BIG, "wall:", FACE, "tray:", crate::phone::APP].iter().any(|p| k.starts_with(p));
        !k.is_empty() && !own && !other
    }
    /// The picture, and whether it is still good.
    pub fn get(key: &str) -> Option<(Pixels, bool)> {
        let f = file(key);
        let b = std::fs::read(&f).ok()?;
        let n = |i: usize| b.get(i * 4..i * 4 + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()));
        let (made, w, h, long) = (n(0)?, n(1)?, n(2)?, n(3)? as usize);
        let px = b.get(16 + long..)?;
        if made != MADE || &b[16..16 + long] != key.as_bytes() || w == 0 || w > 1024 || h > 1024 || px.len() != (w * h * 4) as usize {
            return None;
        }
        let age = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).unwrap_or_default();
        Some((Pixels { w, h, bgra: px.to_vec() }, age < DAY))
    }
    pub fn put(key: &str, p: &Pixels) {
        let head = [MADE, p.w, p.h, key.len() as u32].map(u32::to_le_bytes).concat();
        let all = [&head[..], key.as_bytes(), &p.bgra].concat();
        if std::fs::create_dir_all(dir()).is_ok() {
            let _ = rancor_core::store::write_atomic(&file(key), &all);
        }
    }
    /// Those that have not been needed for a month go.
    pub fn tidy() {
        let note = dir().join("tidied");
        let last = std::fs::read_to_string(&note).ok().and_then(|t| t.parse::<i64>().ok()).unwrap_or(0);
        if now() - last < 7 * 86400 || std::fs::write(&note, now().to_string()).is_err() {
            return;
        }
        for f in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
            if f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > MONTH) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}
pub use kept::{put, tidy, wanted};

/// From the last time, at once; and whether it has to be looked at again.
pub fn quick(key: &str) -> Option<(Pixels, bool)> {
    kept::wanted(key).then(|| kept::get(key)).flatten()
}
/// Ask Windows, and keep it for the next time. `None` if it is the same as before.
pub fn again(key: &str) -> Option<Pixels> {
    let p = load(key)?;
    let same = kept::get(key).is_some_and(|o| o.0.bgra == p.bgra);
    kept::put(key, &p);
    (!same).then_some(p)
}

/// Slow; runs on a worker thread.
pub fn load(key: &str) -> Option<Pixels> {
    if let Some((look, k)) = key.strip_prefix(TILE).and_then(|k| k.split_once(':')) {
        let px = TILE_SIZE.load(Relaxed);
        let own = if k.contains(":\\") { image::load(k, px as u32).ok() } else { None };
        let p = own.or_else(|| apps::icon(k, px)).or_else(|| apps::sender_icon(k))?;
        return Some(rancor_platform::tile::tile(&p, px as u32, rancor_platform::tile::Look { clear: look.starts_with('c'), dark: look.ends_with('d') }));
    }
    if let Some(n) = key.strip_prefix(crate::friends::APP) {
        return crate::friends::icon(n);
    }
    if let Some(b) = key.strip_prefix(crate::phone::APP) {
        return if STORE.load(Relaxed) { crate::phone::store_icon(b) } else { None };
    }
    if key == "folder:" {
        return apps::icon(&std::env::var("SystemRoot").unwrap_or_default(), 128);
    }
    if let Some(p) = key.strip_prefix(SHELF) {
        // Small icons of programs would come in a white frame.
        let program = ["exe", "msi", "lnk"].contains(&rancor_core::listing::extension(p).as_str());
        return if program { apps::icon(p, 112) } else { None }.or_else(|| apps::preview(p, 112));
    }
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    apps::icon(key, SIZE.load(Relaxed)).or_else(|| apps::sender_icon(key))
}

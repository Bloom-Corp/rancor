//! Documents made new: pages put together, taken apart, in another order, turned, signed, filled in, locked, made smaller,
//! and scans whose text can be found. What is on a page stays what it was; only what is asked for changes.
use crate::image;
use crate::outline::{self, Step};
use crate::pdf;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Dictionary, Document, EncryptionState, EncryptionVersion, LoadOptions, Object, ObjectId, Permissions, Stream, StringFormat};
use rancor_core::listing::Kind;
use rancor_core::words::Word;
use rancor_core::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

/// Why there is no new document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Damaged,
    Locked,
    Stopped,
    Disk,
}
type Sure<T> = Result<T, Why>;

/// A page of the new document: which one it was in which file, and quarters it is turned to the right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub file: usize,
    pub page: usize,
    pub turn: u8,
}
/// Something put on a page. Places are parts of the page as its own file shows it, from the upper left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mark {
    /// A signature: lines of points, and how thick they are, in points of the paper.
    Lines { lines: Vec<Vec<(f32, f32)>>, thick: f32, color: [f32; 3] },
    /// `size` in points. `turn`: quarters the page is turned to the right while this stands upright.
    Text {
        at: (f32, f32),
        size: f32,
        text: String,
        color: [f32; 3],
        #[serde(default)]
        turn: u8,
    },
}
/// What is asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// Where they are, and what they are locked with.
    pub files: Vec<(String, String)>,
    /// Empty: all pages of all of them.
    pub sheets: Vec<Sheet>,
    /// On which sheet, and what.
    pub marks: Vec<(usize, Mark)>,
    /// What is written into the fields of the first one.
    pub fields: Vec<(String, String)>,
    /// The new password; an empty one takes the lock off.
    pub lock: Option<String>,
    /// Text in scans can be found.
    pub words: bool,
    /// Pictures as small as a screen needs them.
    pub lean: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// More than one line?
    Text(bool),
    /// What it is called when it is on.
    Tick(String),
    Choice(Vec<String>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub page: usize,
    /// As parts of the page as it is shown.
    pub r: Rect,
    pub kind: FieldKind,
    pub value: String,
}

fn load(path: &str, key: &str) -> Sure<Document> {
    let b = std::fs::read(path).map_err(|_| Why::Disk)?;
    let b = if Kind::of(path, false) == Kind::Image { pictured(path)? } else { b };
    let with = |o: LoadOptions| std::panic::catch_unwind(|| Document::load_mem_with_options(&b, o)).unwrap_or(Err(lopdf::Error::MissingXrefEntry));
    let first = if key.is_empty() { LoadOptions::default() } else { LoadOptions::with_password(key) };
    let locked = |e: &lopdf::Error| matches!(e, lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_));
    let d = match with(first.clone()) {
        Ok(d) => d,
        Err(e) if locked(&e) => return Err(Why::Locked),
        // The list of what is where is wrong: look for everything itself.
        Err(_) => with(LoadOptions { force_reconstruct: true, ..first.clone() }).map_err(|e| if locked(&e) { Why::Locked } else { Why::Damaged })?,
    };
    if d.is_encrypted() && d.encryption_state.is_none() {
        return Err(Why::Locked);
    }
    let whole = |d: &Document| d.page_iter().next().is_some() && d.page_iter().all(|p| d.get_dictionary(p).is_ok());
    if whole(&d) {
        return Ok(d);
    }
    // The list is there, but it is off by some.
    with(LoadOptions { force_reconstruct: true, ..first }).ok().filter(whole).ok_or(Why::Damaged)
}
/// A picture as a page of its own.
fn pictured(path: &str) -> Sure<Vec<u8>> {
    let p = image::load(path, 3000).map_err(|_| Why::Damaged)?;
    let jpeg = image::jpeg(&p).map_err(|_| Why::Damaged)?;
    Ok(rancor_core::paper::pdf(&[rancor_core::paper::Page { w: p.w, h: p.h, jpeg }]))
}
/// How many pages it has.
pub fn pages(path: &str, key: &str) -> Sure<usize> {
    Ok(load(path, key)?.page_iter().count())
}
/// Pages as they are typed: `1-3, 5, 8-`. Counted from zero; nothing if it makes no sense.
pub fn chosen(s: &str, all: usize) -> Option<Vec<usize>> {
    let mut v = vec![];
    for p in s.split([',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let n = |t: &str| t.trim().parse::<usize>().ok().filter(|n| *n >= 1);
        let (a, b) = match p.split_once(['-', '–']) {
            Some((a, b)) => (if a.trim().is_empty() { 1 } else { n(a)? }, if b.trim().is_empty() { all } else { n(b)? }),
            None => (n(p)?, n(p)?),
        };
        if a > all || b > all {
            return None;
        }
        if a <= b {
            v.extend(a - 1..b);
        } else {
            v.extend((b - 1..a).rev());
        }
    }
    (!v.is_empty()).then_some(v)
}

// Where things are on a page.

/// What a page has from those above it in the tree.
fn above(d: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let (mut at, mut seen) = (page, HashSet::new());
    while seen.insert(at) {
        let q = d.get_dictionary(at).ok()?;
        if let Ok(v) = q.get(key) {
            return Some(v.clone());
        }
        at = q.get(b"Parent").and_then(Object::as_reference).ok()?;
    }
    None
}
fn numbers(d: &Document, o: &Object) -> Option<[f64; 4]> {
    let v = d.dereference(o).ok()?.1.as_array().ok()?;
    let n = |i: usize| d.dereference(v.get(i)?).ok()?.1.as_float_f64().ok();
    let (a, b, c, e) = (n(0)?, n(1)?, n(2)?, n(3)?);
    Some([a.min(c), b.min(e), a.max(c), b.max(e)])
}
/// The part of the paper that is shown, and how it is held.
#[derive(Clone, Copy, Debug)]
struct Held {
    b: [f64; 4],
    turn: u8,
}
impl Held {
    fn of(d: &Document, page: ObjectId) -> Held {
        let get = |k: &[u8]| above(d, page, k).and_then(|o| numbers(d, &o)).filter(|b| b[2] - b[0] > 0.5 && b[3] - b[1] > 0.5);
        let all = get(b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let c = get(b"CropBox").unwrap_or(all);
        let b = [c[0].max(all[0]), c[1].max(all[1]), c[2].min(all[2]), c[3].min(all[3])];
        let b = if b[2] - b[0] > 0.5 && b[3] - b[1] > 0.5 { b } else { all };
        let turn = above(d, page, b"Rotate").and_then(|o| d.dereference(&o).ok().and_then(|x| x.1.as_float_f64().ok())).unwrap_or(0.0);
        Held { b, turn: ((turn / 90.0).round() as i64).rem_euclid(4) as u8 }
    }
    /// As it is shown, in points.
    fn size(&self) -> (f64, f64) {
        let (w, h) = (self.b[2] - self.b[0], self.b[3] - self.b[1]);
        if self.turn % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// From places as they are shown, in points from the upper left corner, to those of the paper.
    fn matrix(&self) -> [f64; 6] {
        let [x0, y0, x1, y1] = self.b;
        match self.turn {
            0 => [1.0, 0.0, 0.0, -1.0, x0, y1],
            1 => [0.0, 1.0, 1.0, 0.0, x0, y0],
            2 => [-1.0, 0.0, 0.0, 1.0, x1, y0],
            _ => [0.0, -1.0, -1.0, 0.0, x1, y1],
        }
    }
    /// A place on the paper as parts of what is shown.
    fn seen(&self, x: f64, y: f64) -> (f64, f64) {
        let [x0, y0, x1, y1] = self.b;
        let (w, h) = (x1 - x0, y1 - y0);
        match self.turn {
            0 => ((x - x0) / w, (y1 - y) / h),
            1 => ((y - y0) / h, (x - x0) / w),
            2 => ((x1 - x) / w, (y - y0) / h),
            _ => ((y1 - y) / h, (x1 - x) / w),
        }
    }
    fn rect(&self, r: [f64; 4]) -> Rect {
        let (a, b) = (self.seen(r[0], r[1]), self.seen(r[2], r[3]));
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        rect(x as f32, y as f32, (a.0 - b.0).abs() as f32, (a.1 - b.1).abs() as f32)
    }
}

fn dict(v: &[(&str, Object)]) -> Dictionary {
    let mut d = Dictionary::new();
    v.iter().for_each(|(k, o)| d.set(*k, o.clone()));
    d
}
fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}
fn stream(s: String) -> Stream {
    let mut s = Stream::new(Dictionary::new(), s.into_bytes());
    let _ = s.compress();
    s
}
fn text_of(b: &[u8]) -> String {
    match b {
        [0xfe, 0xff, r @ ..] => String::from_utf16_lossy(&r.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        _ => b.iter().map(|c| *c as char).collect(),
    }
}
fn to_text(s: &str) -> Object {
    if s.is_ascii() {
        return Object::String(s.as_bytes().to_vec(), StringFormat::Literal);
    }
    let v = [0xfe, 0xff].into_iter().chain(s.encode_utf16().flat_map(|c| c.to_be_bytes())).collect();
    Object::String(v, StringFormat::Hexadecimal)
}
/// Lines and curves in the words of a page.
fn drawn(v: &[Step], (x, y): (f64, f64)) -> String {
    let mut s = String::new();
    for p in v {
        let at = |a: f32, b: f32| (a as f64 + x, b as f64 + y);
        let _ = match p {
            Step::Go(a, b) => {
                let p = at(*a, *b);
                write!(s, "{:.3} {:.3} m ", p.0, p.1)
            }
            Step::Line(a, b) => {
                let p = at(*a, *b);
                write!(s, "{:.3} {:.3} l ", p.0, p.1)
            }
            Step::Curve(c) => {
                let (a, b, e) = (at(c[0], c[1]), at(c[2], c[3]), at(c[4], c[5]));
                write!(s, "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ", a.0, a.1, b.0, b.1, e.0, e.1)
            }
            Step::Close => write!(s, "h "),
        };
    }
    s
}
const FONT: &str = "Segoe UI";
/// Invisible writing over what is seen, so that it can be found and copied. Places in points as shown.
const HIDDEN: &str = "RancorHidden";
fn hidden(at: Rect, t: &str) -> String {
    let utf: Vec<u16> = t.encode_utf16().collect();
    if utf.is_empty() || at.w <= 0.0 || at.h <= 0.0 {
        return String::new();
    }
    let mut hex = String::new();
    utf.iter().for_each(|c| _ = write!(hex, "{c:04X}"));
    format!("BT 3 Tr /{HIDDEN} 1 Tf {:.3} 0 0 {:.3} {:.3} {:.3} Tm <{hex}> Tj ET\n", at.w as f64 / (utf.len() as f64 * 0.5), -(at.h as f64), at.x, at.y as f64 + at.h as f64 * 0.8)
}

/// Everything that is being put together.
struct Desk {
    d: Document,
    font: Option<ObjectId>,
}
impl Desk {
    fn hidden_font(&mut self) -> ObjectId {
        if let Some(f) = self.font {
            return f;
        }
        // Every letter is its own number, and this says so.
        let mut map = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /Adobe-Identity-UCS def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
        for part in (0..256u32).collect::<Vec<_>>().chunks(100) {
            let _ = writeln!(map, "{} beginbfrange", part.len());
            part.iter().for_each(|h| _ = writeln!(map, "<{h:02X}00> <{h:02X}FF> <{h:02X}00>"));
            map.push_str("endbfrange\n");
        }
        map.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
        let d = &mut self.d;
        let map = d.add_object(stream(map));
        let n = |v: i64| Object::Integer(v);
        let about = d.add_object(dict(&[
            ("Type", name("FontDescriptor")),
            ("FontName", name(HIDDEN)),
            ("Flags", n(4)),
            ("FontBBox", Object::Array(vec![n(0), n(-200), n(500), n(800)])),
            ("ItalicAngle", n(0)),
            ("Ascent", n(800)),
            ("Descent", n(-200)),
            ("CapHeight", n(700)),
            ("StemV", n(80)),
        ]));
        let info = dict(&[("Registry", Object::string_literal("Adobe")), ("Ordering", Object::string_literal("Identity")), ("Supplement", n(0))]);
        let kid = d.add_object(dict(&[
            ("Type", name("Font")),
            ("Subtype", name("CIDFontType2")),
            ("BaseFont", name(HIDDEN)),
            ("CIDSystemInfo", Object::Dictionary(info)),
            ("FontDescriptor", Object::Reference(about)),
            ("DW", n(500)),
            ("CIDToGIDMap", name("Identity")),
        ]));
        let f = d.add_object(dict(&[
            ("Type", name("Font")),
            ("Subtype", name("Type0")),
            ("BaseFont", name(HIDDEN)),
            ("Encoding", name("Identity-H")),
            ("DescendantFonts", Object::Array(vec![Object::Reference(kid)])),
            ("ToUnicode", Object::Reference(map)),
        ]));
        self.font = Some(f);
        f
    }
    /// Put something on top of a page, whatever the page has left its pen at.
    fn over(&mut self, page: ObjectId, what: String) -> Option<()> {
        let font = what.contains(HIDDEN).then(|| self.hidden_font());
        let before = self.d.add_object(stream("q\n".into()));
        let after = self.d.add_object(stream(format!("\nQ\n{what}")));
        let old = self.d.get_dictionary(page).ok()?.get(b"Contents").cloned();
        let mut all = vec![Object::Reference(before)];
        match old {
            Ok(Object::Array(v)) => all.extend(v),
            Ok(Object::Reference(r)) => match self.d.get_object(r) {
                Ok(Object::Array(v)) => all.extend(v.clone()),
                _ => all.push(Object::Reference(r)),
            },
            _ => {}
        }
        all.push(Object::Reference(after));
        let mut res = match self.d.get_dictionary(page).ok()?.get(b"Resources").cloned() {
            Ok(Object::Dictionary(r)) => r,
            Ok(Object::Reference(r)) => self.d.get_dictionary(r).cloned().unwrap_or_default(),
            _ => Dictionary::new(),
        };
        if let Some(f) = font {
            let mut fonts = match res.get(b"Font") {
                Ok(Object::Dictionary(r)) => r.clone(),
                Ok(Object::Reference(r)) => self.d.get_dictionary(*r).cloned().unwrap_or_default(),
                _ => Dictionary::new(),
            };
            fonts.set(HIDDEN, Object::Reference(f));
            res.set("Font", Object::Dictionary(fonts));
        }
        let p = self.d.get_dictionary_mut(page).ok()?;
        p.set("Contents", Object::Array(all));
        p.set("Resources", Object::Dictionary(res));
        Some(())
    }
    /// Boxes to fill in are always painted last, over everything. Where a mark goes they become part of the page.
    fn settle(&mut self, page: ObjectId, h: &Held, m: &Mark) -> Option<()> {
        let (x, y, r, b) = room(m, h.size());
        let to = h.matrix();
        let at = |x: f64, y: f64| (to[0] * x + to[2] * y + to[4], to[1] * x + to[3] * y + to[5]);
        let (p, q) = (at(x, y), at(r, b));
        let mine = [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)];
        let all = array(&self.d, self.d.get_dictionary(page).ok()?, b"Annots");
        let (mut left, mut what, mut looks) = (vec![], String::new(), vec![]);
        for a in all {
            let q = self.d.dereference(&a).ok().and_then(|x| x.1.as_dict().ok().cloned()).unwrap_or_default();
            let is = q.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Widget");
            let Some(r) = q.get(b"Rect").ok().and_then(|r| numbers(&self.d, r)).filter(|r| is && r[0] < mine[2] && mine[0] < r[2] && r[1] < mine[3] && mine[1] < r[3]) else {
                left.push(a);
                continue;
            };
            if let Ok(id) = a.as_reference() {
                self.unlist(id, &q);
            }
            let hidden = q.get(b"F").and_then(Object::as_i64).unwrap_or(0) & 2 != 0;
            if let Some((look, m)) = self.look(&q, r).filter(|_| !hidden) {
                let k = format!("RancorBox{}", look.0);
                let _ = writeln!(what, "q {:.5} {:.5} {:.5} {:.5} {:.4} {:.4} cm /{k} Do Q", m[0], m[1], m[2], m[3], m[4], m[5]);
                looks.push((k, look));
            }
        }
        if left.len() == array(&self.d, self.d.get_dictionary(page).ok()?, b"Annots").len() {
            return None;
        }
        self.over(page, what)?;
        let mut res = self.d.get_dictionary(page).ok()?.get(b"Resources").and_then(Object::as_dict).cloned().unwrap_or_default();
        let mut have = part(&self.d, &res, b"XObject").unwrap_or_default();
        looks.into_iter().for_each(|(k, o)| have.set(k, Object::Reference(o)));
        res.set("XObject", Object::Dictionary(have));
        let p = self.d.get_dictionary_mut(page).ok()?;
        p.set("Resources", Object::Dictionary(res));
        p.set("Annots", Object::Array(left));
        Some(())
    }
    /// How a box looks now, and where that goes.
    fn look(&self, q: &Dictionary, r: [f64; 4]) -> Option<(ObjectId, [f64; 6])> {
        let n = part(&self.d, q, b"AP")?.get(b"N").ok()?.clone();
        let id = match self.d.dereference(&n).ok()?.1 {
            Object::Stream(_) => n.as_reference().ok()?,
            Object::Dictionary(ways) => ways.get(q.get(b"AS").ok()?.as_name().ok()?).ok()?.as_reference().ok()?,
            _ => return None,
        };
        let s = self.d.get_object(id).ok()?.as_stream().ok()?;
        let b = s.dict.get(b"BBox").ok().and_then(|b| numbers(&self.d, b))?;
        let m: Vec<f64> = array(&self.d, &s.dict, b"Matrix").iter().filter_map(|n| n.as_float_f64().ok()).collect();
        let m: [f64; 6] = m.try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])].map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
        let low = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min);
        let high = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max);
        let (x, y, w, h) = (low(|c| c.0), low(|c| c.1), high(|c| c.0) - low(|c| c.0), high(|c| c.1) - low(|c| c.1));
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (kx, ky) = ((r[2] - r[0]) / w, (r[3] - r[1]) / h);
        Some((id, [kx, 0.0, 0.0, ky, r[0] - x * kx, r[1] - y * ky]))
    }
    /// Take a box off the list of what can be filled in.
    fn unlist(&mut self, id: ObjectId, q: &Dictionary) {
        let without = |v: Vec<Object>| Object::Array(v.into_iter().filter(|o| !matches!(o, Object::Reference(r) if *r == id)).collect());
        if let Ok(up) = q.get(b"Parent").and_then(Object::as_reference) {
            let v = self.d.get_dictionary(up).map(|p| array(&self.d, p, b"Kids")).unwrap_or_default();
            if let Ok(p) = self.d.get_dictionary_mut(up) {
                p.set("Kids", without(v));
            }
            return;
        }
        let Some(mut form) = self.d.catalog().ok().and_then(|r| part(&self.d, r, b"AcroForm")) else { return };
        form.set("Fields", without(array(&self.d, &form, b"Fields")));
        if let Ok(root) = self.d.catalog_mut() {
            root.set("AcroForm", Object::Dictionary(form));
        }
    }
}
/// What a mark takes up, in points as shown: left, top, right, bottom.
fn room(m: &Mark, (w, h): (f64, f64)) -> (f64, f64, f64, f64) {
    match m {
        Mark::Lines { lines, thick, .. } => {
            let all = || lines.iter().flatten();
            let t = *thick as f64;
            let low = |f: fn(&(f32, f32)) -> f32| all().map(f).fold(1.0f32, f32::min) as f64;
            let high = |f: fn(&(f32, f32)) -> f32| all().map(f).fold(0.0f32, f32::max) as f64;
            (low(|p| p.0) * w - t, low(|p| p.1) * h - t, high(|p| p.0) * w + t, high(|p| p.1) * h + t)
        }
        Mark::Text { at, size, text, turn, .. } => {
            let (tw, th) = outline::text(text, FONT, *size, None).map(|t| t.1).unwrap_or_default();
            let (x, y, t) = (at.0 as f64 * w, at.1 as f64 * h, *size as f64 * 0.3);
            let (dx, dy) = upright(*turn, tw as f64, th as f64);
            (x.min(x + dx) - t, y.min(y + dy) - t, x.max(x + dx) + t, y.max(y + dy) + t)
        }
    }
}
/// Where a way of the viewer goes on a page that is turned so far to the right.
fn upright(turn: u8, x: f64, y: f64) -> (f64, f64) {
    match turn % 4 {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    }
}
fn shown(m: [f64; 6], what: &str) -> String {
    format!("q {} {} {} {} {:.4} {:.4} cm\n{what}Q\n", m[0], m[1], m[2], m[3], m[4], m[5])
}
fn put(h: &Held, m: &Mark) -> String {
    let (w, hi) = h.size();
    let rgb = |c: &[f32; 3], op: &str| format!("{:.3} {:.3} {:.3} {op} ", c[0], c[1], c[2]);
    match m {
        Mark::Lines { lines, thick, color } => {
            let mut s = format!("{}{thick:.3} w 1 J 1 j ", rgb(color, "RG"));
            for l in lines.iter().filter(|l| !l.is_empty()) {
                let at = |p: (f32, f32)| (p.0 as f64 * w, p.1 as f64 * hi);
                let a = at(l[0]);
                let _ = write!(s, "{:.3} {:.3} m ", a.0, a.1);
                if l.len() == 1 {
                    let _ = write!(s, "{:.3} {:.3} l ", a.0 + 0.01, a.1);
                }
                // Through the middles, bent by the points: no corners where the hand made none.
                for i in 1..l.len() {
                    let (p, q) = (at(l[i - 1]), at(l[i]));
                    let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
                    if i == 1 {
                        let _ = write!(s, "{:.3} {:.3} l ", mid.0, mid.1);
                    }
                    let end = l.get(i + 1).map_or(q, |n| {
                        let n = at(*n);
                        ((q.0 + n.0) / 2.0, (q.1 + n.1) / 2.0)
                    });
                    let c1 = (mid.0 + (q.0 - mid.0) * 2.0 / 3.0, mid.1 + (q.1 - mid.1) * 2.0 / 3.0);
                    let c2 = (end.0 + (q.0 - end.0) * 2.0 / 3.0, end.1 + (q.1 - end.1) * 2.0 / 3.0);
                    let _ = write!(s, "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ", c1.0, c1.1, c2.0, c2.1, end.0, end.1);
                }
                s.push_str("S\n");
            }
            shown(h.matrix(), &s)
        }
        Mark::Text { at, size, text, color, turn } => {
            let (x, y) = (at.0 as f64 * w, at.1 as f64 * hi);
            let Ok((v, (_, _))) = outline::text(text, FONT, *size, None) else { return String::new() };
            let (a, c) = (upright(*turn, 1.0, 0.0), upright(*turn, 0.0, 1.0));
            let mut s = format!("{} {} {} {} {x:.3} {y:.3} cm {}{}f\n", a.0, a.1, c.0, c.1, rgb(color, "rg"), drawn(&v, (0.0, 0.0)));
            for (i, l) in text.lines().enumerate() {
                if let Ok((_, (lw, lh))) = outline::text(l, FONT, *size, None) {
                    s += &hidden(rect(0.0, i as f32 * lh, lw, lh), l);
                }
            }
            shown(h.matrix(), &s)
        }
    }
}

// Putting it together.

/// The dictionary behind a key of the catalog, wherever it is kept.
fn part(d: &Document, root: &Dictionary, key: &[u8]) -> Option<Dictionary> {
    d.dereference(root.get(key).ok()?).ok()?.1.as_dict().ok().cloned()
}
fn array(d: &Document, o: &Dictionary, key: &[u8]) -> Vec<Object> {
    o.get(key).ok().and_then(|v| d.dereference(v).ok()).and_then(|v| v.1.as_array().ok().cloned()).unwrap_or_default()
}
/// Places in a document that have names.
fn named(d: &Document, root: &Dictionary) -> HashMap<Vec<u8>, Object> {
    let mut out = HashMap::new();
    let whole = |o: &Object| {
        let o = d.dereference(o).ok()?.1;
        Some(match o {
            Object::Dictionary(q) => d.dereference(q.get(b"D").ok()?).ok()?.1.clone(),
            o => o.clone(),
        })
    };
    if let Some(v) = part(d, root, b"Dests") {
        v.iter().for_each(|(k, o)| _ = whole(o).map(|o| out.insert(k.clone(), o)));
    }
    let mut todo: Vec<Dictionary> = part(d, root, b"Names").and_then(|n| part(d, &n, b"Dests")).into_iter().collect();
    let mut left = 20_000;
    while let Some(n) = todo.pop().filter(|_| left > 0) {
        left -= 1;
        todo.extend(array(d, &n, b"Kids").iter().filter_map(|k| d.dereference(k).ok()?.1.as_dict().ok().cloned()));
        for p in array(d, &n, b"Names").as_chunks::<2>().0 {
            if let (Ok(k), Some(o)) = (d.dereference(&p[0]).map(|x| x.1.as_str().unwrap_or_default().to_vec()), whole(&p[1])) {
                out.insert(k, o);
            }
        }
    }
    out
}
/// Make it, and write it there. `go_on` hears how far it is and says whether it is still wanted.
pub fn write(b: &Book, to: &std::path::Path, go_on: &dyn Fn(f32) -> bool) -> Sure<()> {
    let out = made(b, go_on)?;
    if !go_on(0.97) {
        return Err(Why::Stopped);
    }
    // Under another name first, so that there is never half a file.
    let part = to.with_extension("part");
    std::fs::write(&part, out).and_then(|_| std::fs::rename(&part, to)).map_err(|_| {
        let _ = std::fs::remove_file(&part);
        Why::Disk
    })
}
/// The same document without its lock, written anew. For memory only.
pub fn plain(path: &str, key: &str) -> Sure<Vec<u8>> {
    made(&Book { files: vec![(path.to_string(), key.to_string())], ..Default::default() }, &|_| true)
}
fn made(b: &Book, go_on: &dyn Fn(f32) -> bool) -> Sure<Vec<u8>> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compose(b, go_on))).unwrap_or(Err(Why::Damaged))
}
fn compose(b: &Book, go_on: &dyn Fn(f32) -> bool) -> Sure<Vec<u8>> {
    let mut docs = b.files.iter().map(|(p, k)| load(p, k)).collect::<Sure<Vec<_>>>()?;

    // Every file gets numbers of its own.
    let mut next = 1;
    for d in &mut docs {
        // How it was locked has nothing to do with how the new one is.
        d.trailer.remove(b"Encrypt");
        d.renumber_objects_with(next);
        next = d.max_id + 1;
    }
    let ids: Vec<Vec<ObjectId>> = docs.iter().map(|d| d.page_iter().collect()).collect();
    let sheets = if b.sheets.is_empty() { ids.iter().enumerate().flat_map(|(file, v)| (0..v.len()).map(move |page| Sheet { file, page, turn: 0 })).collect() } else { b.sheets.clone() };
    if sheets.iter().any(|s| ids.get(s.file).is_none_or(|v| s.page >= v.len())) {
        return Err(Why::Damaged);
    }
    let same = docs.len() == 1 && sheets.iter().enumerate().all(|(i, s)| s.page == i) && sheets.len() == ids[0].len();
    let roots: Vec<Dictionary> = docs.iter().map(|d| d.catalog().cloned().unwrap_or_default()).collect();
    let root_id = docs[0].trailer.get(b"Root").and_then(Object::as_reference).map_err(|_| Why::Damaged)?;

    // What pages have from above goes into themselves, as they get a new parent.
    let mut flat: HashMap<ObjectId, Dictionary> = HashMap::new();
    for (f, d) in docs.iter().enumerate() {
        let places = if f > 0 { named(d, &roots[f]) } else { HashMap::new() };
        for id in &ids[f] {
            let mut p = d.get_dictionary(*id).cloned().unwrap_or_default();
            for k in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if !p.has(k) {
                    if let Some(o) = above(d, *id, k) {
                        p.set(k, o);
                    }
                }
            }
            if f > 0 {
                p.remove(b"StructParents");
                // Links to places with names, which would be gone.
                let notes: Vec<Object> = array(d, &p, b"Annots")
                    .into_iter()
                    .map(|a| {
                        let Ok(n) = d.dereference(&a).and_then(|x| x.1.as_dict()) else { return a };
                        let mut n = n.clone();
                        let find = |o: &Object| match d.dereference(o).ok()?.1 {
                            Object::Name(k) | Object::String(k, _) => places.get(k).cloned(),
                            _ => None,
                        };
                        if let Some(to) = n.get(b"Dest").ok().and_then(find) {
                            n.set("Dest", to);
                            return Object::Dictionary(n);
                        }
                        let act = part(d, &n, b"A").filter(|q| q.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"GoTo"));
                        if let Some((mut q, to)) = act.and_then(|q| q.get(b"D").ok().and_then(find).map(|t| (q.clone(), t))) {
                            q.set("D", to);
                            n.set("A", Object::Dictionary(q));
                            return Object::Dictionary(n);
                        }
                        a
                    })
                    .collect();
                if !notes.is_empty() {
                    p.set("Annots", Object::Array(notes));
                }
            }
            flat.insert(*id, p);
        }
    }
    let mut d = std::mem::take(&mut docs[0]);
    for o in docs.iter_mut().skip(1) {
        d.objects.append(&mut o.objects);
        d.max_id = d.max_id.max(o.max_id);
        if o.version > d.version {
            d.version = o.version.clone();
        }
    }
    let mut desk = Desk { d, font: None };
    // Pages that do not come along are gone, also for whatever still points to them.
    for id in ids.iter().flatten() {
        desk.d.objects.remove(id);
    }
    let tree = desk.d.new_object_id();
    let mut kids = vec![];
    let mut used = HashSet::new();
    let mut held = vec![];
    for s in &sheets {
        let was = ids[s.file][s.page];
        // The same page twice needs two of them.
        let id = if used.insert(was) { was } else { desk.d.new_object_id() };
        let mut p = flat[&was].clone();
        p.set("Type", name("Page"));
        p.set("Parent", Object::Reference(tree));
        desk.d.objects.insert(id, Object::Dictionary(p));
        let h = Held::of(&desk.d, id);
        if s.turn % 4 != 0 {
            desk.d.get_dictionary_mut(id).map_err(|_| Why::Damaged)?.set("Rotate", Object::Integer((h.turn + s.turn) as i64 % 4 * 90));
        }
        kids.push(id);
        held.push(h);
    }
    let n = kids.len();
    desk.d
        .objects
        .insert(tree, Object::Dictionary(dict(&[("Type", name("Pages")), ("Count", Object::Integer(n as i64)), ("Kids", Object::Array(kids.iter().map(|k| Object::Reference(*k)).collect()))])));
    let mut root = roots[0].clone();
    root.set("Pages", Object::Reference(tree));
    if !same {
        root.remove(b"PageLabels");
        root.remove(b"OpenAction");
    }
    if roots.len() > 1 {
        join(&mut desk.d, &mut root, &roots, b, &sheets, &kids);
    }
    if !b.fields.is_empty() {
        fill(&mut desk.d, &root, &b.fields, &kids);
        // A program that reads it need not make the looks up itself.
        if let Some(mut f) = part(&desk.d, &root, b"AcroForm") {
            f.remove(b"NeedAppearances");
            f.remove(b"XFA");
            root.set("AcroForm", Object::Dictionary(f));
        }
    }
    desk.d.objects.insert(root_id, Object::Dictionary(root));

    if b.words {
        let mut at = 0;
        for (f, (path, key)) in b.files.iter().enumerate() {
            let want: Vec<usize> = sheets.iter().enumerate().filter(|(_, s)| s.file == f).filter(|(i, _)| !written(&desk.d, kids[*i])).map(|x| x.0).collect();
            let pages: Vec<usize> = want.iter().map(|i| sheets[*i].page).collect();
            let mut found = vec![];
            let ok = pdf::draw(path, key, &pages, 2200, &mut |k, p| {
                found.push((want[k], crate::snap::words(&p).unwrap_or_default(), (p.w, p.h)));
                at += 1;
                go_on(0.9 * at as f32 / n as f32)
            });
            if ok.is_err() && !go_on(0.9) {
                return Err(Why::Stopped);
            }
            for (i, words, px) in found {
                let s = laid(&held[i], &words, px);
                if !s.is_empty() {
                    let _ = desk.over(kids[i], s);
                }
            }
        }
    }
    let mut marks: BTreeMap<usize, String> = BTreeMap::new();
    for (i, m) in &b.marks {
        if let Some(h) = held.get(*i) {
            let _ = desk.settle(kids[*i], h, m);
            marks.entry(*i).or_default().push_str(&put(h, m));
        }
    }
    for (i, s) in marks {
        let _ = desk.over(kids[i], s);
    }
    let mut d = desk.d;
    d.trailer.remove(b"Prev");
    d.trailer.remove(b"XRefStm");
    let _ = d.prune_objects();
    if b.lean {
        lean(&mut d, go_on)?;
    }
    if !go_on(0.95) {
        return Err(Why::Stopped);
    }
    let id: Vec<u8> = random(16);
    let id = Object::String(id, StringFormat::Hexadecimal);
    d.trailer.set("ID", Object::Array(vec![id.clone(), id]));
    d.encryption_state = None;
    // An older version of the format does not know how it is locked.
    if let Some(key) = b.lock.as_deref().filter(|k| !k.is_empty()) {
        d.version = "2.0".into();
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let secret: [u8; 32] = random(32).try_into().unwrap_or([7; 32]);
        let how = EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            file_encryption_key: &secret,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: key,
            user_password: key,
            permissions: Permissions::all(),
        };
        let state = EncryptionState::try_from(how).map_err(|_| Why::Damaged)?;
        d.encrypt(&state).map_err(|_| Why::Damaged)?;
    }
    let mut out = vec![];
    d.save_to(&mut out).map_err(|_| Why::Damaged)?;
    Ok(out)
}
fn random(n: usize) -> Vec<u8> {
    use windows::Win32::Security::Cryptography::*;
    let mut v = vec![0; n];
    unsafe {
        let _ = BCryptGenRandom(None, &mut v, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    }
    v
}
/// Contents, forms and layers of several documents become those of one.
fn join(d: &mut Document, root: &mut Dictionary, roots: &[Dictionary], b: &Book, sheets: &[Sheet], kids: &[ObjectId]) {
    // One line for each file, with its own contents below.
    let top = d.new_object_id();
    let mut lines = vec![];
    for (f, (path, _)) in b.files.iter().enumerate() {
        let Some(first) = sheets.iter().position(|s| s.file == f) else { continue };
        let id = d.new_object_id();
        let to = Object::Array(vec![Object::Reference(kids[first]), name("Fit")]);
        let mut line = dict(&[("Title", to_text(&crate::util::file_stem(path))), ("Parent", Object::Reference(top)), ("Dest", to)]);
        if let Some(old) = part(d, &roots[f], b"Outlines") {
            if let (Ok(a), Ok(z)) = (old.get(b"First").cloned(), old.get(b"Last").cloned()) {
                let places = if f > 0 { named(d, &roots[f]) } else { HashMap::new() };
                let (mut at, mut seen) = (a.as_reference().ok(), HashSet::new());
                let mut n = 0;
                while let Some(k) = at.filter(|k| seen.insert(*k)) {
                    n += 1;
                    at = d.get_dictionary(k).ok().and_then(|q| q.get(b"Next").and_then(Object::as_reference).ok());
                    if let Ok(q) = d.get_dictionary_mut(k) {
                        q.set("Parent", Object::Reference(id));
                    }
                }
                let all: Vec<ObjectId> = below(d, a.as_reference().ok());
                for k in all {
                    let to = d.get_dictionary(k).ok().and_then(|q| match q.get(b"Dest").ok()? {
                        Object::Name(k) | Object::String(k, _) => places.get(k).cloned(),
                        _ => None,
                    });
                    if let (Some(to), Ok(q)) = (to, d.get_dictionary_mut(k)) {
                        q.set("Dest", to);
                    }
                }
                line.set("First", a);
                line.set("Last", z);
                line.set("Count", Object::Integer(-n));
            }
        }
        lines.push(id);
        d.objects.insert(id, Object::Dictionary(line));
    }
    for (i, id) in lines.iter().enumerate() {
        if let Ok(q) = d.get_dictionary_mut(*id) {
            if i > 0 {
                q.set("Prev", Object::Reference(lines[i - 1]));
            }
            if let Some(n) = lines.get(i + 1) {
                q.set("Next", Object::Reference(*n));
            }
        }
    }
    if let (Some(a), Some(z)) = (lines.first(), lines.last()) {
        d.objects
            .insert(top, Object::Dictionary(dict(&[("Type", name("Outlines")), ("First", Object::Reference(*a)), ("Last", Object::Reference(*z)), ("Count", Object::Integer(lines.len() as i64))])));
        root.set("Outlines", Object::Reference(top));
    }
    // What can be filled in.
    let forms: Vec<Dictionary> = roots.iter().filter_map(|r| part(d, r, b"AcroForm")).collect();
    if let Some(mut form) = forms.first().cloned() {
        let all: Vec<Object> = forms.iter().flat_map(|f| array(d, f, b"Fields")).collect();
        let mut res = part(d, &form, b"DR").unwrap_or_default();
        for f in forms.iter().skip(1) {
            let Some(more) = part(d, f, b"DR") else { continue };
            for (k, v) in more.iter() {
                let mut both = part(d, &res, k).unwrap_or_default();
                if let Some(q) = d.dereference(v).ok().and_then(|v| v.1.as_dict().ok()) {
                    q.iter().filter(|(k, _)| !both.has(k)).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>().into_iter().for_each(|(k, v)| both.set(k, v));
                    res.set(k.clone(), Object::Dictionary(both));
                }
            }
        }
        form.set("Fields", Object::Array(all));
        form.set("DR", Object::Dictionary(res));
        root.set("AcroForm", Object::Dictionary(form));
    }
    // What is on layers that were not to be seen stays that way.
    let layers: Vec<Dictionary> = roots.iter().filter_map(|r| part(d, r, b"OCProperties")).collect();
    if let Some(mut first) = layers.first().cloned() {
        let all: Vec<Object> = layers.iter().flat_map(|l| array(d, l, b"OCGs")).collect();
        let ways: Vec<Dictionary> = layers.iter().filter_map(|l| part(d, l, b"D")).collect();
        let mut way = ways.first().cloned().unwrap_or_default();
        for k in [&b"ON"[..], b"OFF", b"Order"] {
            let v: Vec<Object> = ways.iter().flat_map(|w| array(d, w, k)).collect();
            if !v.is_empty() {
                way.set(k, Object::Array(v));
            }
        }
        first.set("OCGs", Object::Array(all));
        first.set("D", Object::Dictionary(way));
        root.set("OCProperties", Object::Dictionary(first));
    }
}
/// All lines of a list of contents from this one on, with those below them.
fn below(d: &Document, from: Option<ObjectId>) -> Vec<ObjectId> {
    let (mut todo, mut seen, mut out) = (from.into_iter().collect::<Vec<_>>(), HashSet::new(), vec![]);
    while let Some(k) = todo.pop() {
        if !seen.insert(k) || out.len() > 50_000 {
            continue;
        }
        out.push(k);
        if let Ok(q) = d.get_dictionary(k) {
            todo.extend([&b"Next"[..], b"First"].iter().filter_map(|n| q.get(n).and_then(Object::as_reference).ok()));
        }
    }
    out
}
/// Is there text on this page already?
fn written(d: &Document, page: ObjectId) -> bool {
    let Ok(b) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.get_page_content(page))) else { return true };
    // A stamp or a page number is not the text of a scan.
    let shows = b.windows(3).filter(|w| w[1] == b'T' && matches!(w[2], b'j' | b'J') && !w[0].is_ascii_alphanumeric()).count();
    shows > 3
}
/// The words of a picture of a page, in their places.
fn laid(h: &Held, words: &[Word], px: (u32, u32)) -> String {
    let (w, hi) = h.size();
    let (kx, ky) = (w as f32 / px.0 as f32, hi as f32 / px.1 as f32);
    let mut s = String::new();
    for (i, x) in words.iter().enumerate() {
        // The space belongs to it, or words that are copied would stick together.
        let more = words.get(i + 1).filter(|n| n.line == x.line);
        let (text, wide) = match more {
            Some(n) if n.r.x > x.r.right() => (format!("{} ", x.text), n.r.x - x.r.x),
            _ => (x.text.clone(), x.r.w),
        };
        s += &hidden(rect(x.r.x * kx, x.r.y * ky, wide * kx, x.r.h * ky), &text);
    }
    if s.is_empty() {
        s
    } else {
        shown(h.matrix(), &s)
    }
}
/// Colours of three parts, however they are described.
fn three(d: &Document, v: &[Object]) -> bool {
    match v.first().and_then(|n| n.as_name().ok()) {
        Some(b"CalRGB") => true,
        Some(b"ICCBased") => matches!(v.get(1).and_then(|o| d.dereference(o).ok()), Some((_, Object::Stream(s))) if s.dict.get(b"N").and_then(Object::as_i64).is_ok_and(|n| n == 3)),
        _ => false,
    }
}
/// Pictures that have more dots than anybody sees.
fn lean(d: &mut Document, go_on: &dyn Fn(f32) -> bool) -> Sure<()> {
    const SIDE: u32 = 1650;
    let all: Vec<ObjectId> = d.objects.iter().filter(|(_, o)| matches!(o, Object::Stream(s) if s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Image"))).map(|x| *x.0).collect();
    for (i, id) in all.iter().enumerate() {
        if !go_on(0.9 * i as f32 / all.len() as f32) {
            return Err(Why::Stopped);
        }
        let Ok(Object::Stream(s)) = d.get_object(*id) else { continue };
        let plain = matches!(s.filters().as_deref(), Ok([b"DCTDecode"]));
        let space = s.dict.get(b"ColorSpace").ok().and_then(|o| d.dereference(o).ok()).map(|x| x.1.clone());
        // Colours of a printer or of a list of its own stay as they are.
        let grey = matches!(&space, Some(Object::Name(n)) if n == b"DeviceGray" || n == b"CalGray");
        let known = grey || matches!(&space, Some(Object::Name(n)) if n == b"DeviceRGB") || matches!(&space, Some(Object::Array(v)) if three(d, v));
        if !plain || !known || grey || s.dict.has(b"Decode") || s.content.len() < 60_000 {
            continue;
        }
        let Ok(p) = image::decode(&s.content, SIDE) else { continue };
        // Four colours, or another turn than the document says, are not for us.
        let n = |k: &[u8]| s.dict.get(k).and_then(Object::as_i64).unwrap_or(0) as f32;
        if (n(b"Width") / n(b"Height").max(1.0) - p.w as f32 / p.h as f32).abs() > 0.02 || s.content.windows(12).any(|w| w.starts_with(b"Adobe") && w[11] == 2) {
            continue;
        }
        let Ok(new) = image::jpeg_at(&p, 0.72) else { continue };
        if new.len() * 10 > s.content.len() * 9 {
            continue;
        }
        let mut q = s.dict.clone();
        q.set("Width", Object::Integer(p.w as i64));
        q.set("Height", Object::Integer(p.h as i64));
        q.set("ColorSpace", name("DeviceRGB"));
        q.set("Filter", name("DCTDecode"));
        q.remove(b"DecodeParms");
        d.objects.insert(*id, Object::Stream(Stream::new(q, new).with_compression(false)));
    }
    d.compress();
    Ok(())
}

// What can be filled in.

struct Box_ {
    /// The field with the value, and the place on a page that shows it.
    field: ObjectId,
    seen: ObjectId,
    about: Field,
}
fn boxes(d: &Document, root: &Dictionary, kids: &[ObjectId]) -> Vec<Box_> {
    let mut on: HashMap<ObjectId, usize> = HashMap::new();
    for (i, p) in kids.iter().enumerate() {
        if let Ok(q) = d.get_dictionary(*p) {
            array(d, q, b"Annots").iter().filter_map(|a| a.as_reference().ok()).for_each(|a| _ = on.insert(a, i));
        }
    }
    let Some(form) = part(d, root, b"AcroForm") else { return vec![] };
    #[derive(Clone, Default)]
    struct From {
        name: String,
        kind: Vec<u8>,
        flags: i64,
        value: Option<Object>,
        options: Vec<Object>,
        field: Option<ObjectId>,
    }
    let mut todo: Vec<(ObjectId, From, u32)> = array(d, &form, b"Fields").iter().rev().filter_map(|f| Some((f.as_reference().ok()?, From::default(), 0))).collect();
    let (mut out, mut seen) = (vec![], HashSet::new());
    while let Some((id, mut f, deep)) = todo.pop() {
        let Ok(q) = d.get_dictionary(id) else { continue };
        if !seen.insert(id) || deep > 30 || seen.len() > 20_000 {
            continue;
        }
        if let Ok(t) = q.get_deref(b"T", d).and_then(Object::as_str) {
            f.name = if f.name.is_empty() { text_of(t) } else { format!("{}.{}", f.name, text_of(t)) };
            f.field = Some(id);
        }
        if let Ok(k) = q.get_deref(b"FT", d).and_then(Object::as_name) {
            f.kind = k.to_vec();
        }
        if let Ok(n) = q.get_deref(b"Ff", d).and_then(Object::as_i64) {
            f.flags = n;
        }
        if let Ok(v) = q.get_deref(b"V", d) {
            f.value = Some(v.clone());
        }
        if q.has(b"Opt") {
            f.options = array(d, q, b"Opt");
        }
        let more: Vec<ObjectId> = array(d, q, b"Kids").iter().filter_map(|k| k.as_reference().ok()).collect();
        if !more.is_empty() {
            todo.extend(more.into_iter().rev().map(|k| (k, f.clone(), deep + 1)));
            continue;
        }
        let (Some(page), Some(r), Some(field)) = (on.get(&id), q.get(b"Rect").ok().and_then(|r| numbers(d, r)), f.field) else { continue };
        // Only to be read, hidden, or a button that does something.
        if f.flags & 1 != 0 || q.get(b"F").and_then(Object::as_i64).unwrap_or(0) & 2 != 0 {
            continue;
        }
        let word = |o: &Object| match d.dereference(o).ok()?.1 {
            Object::String(s, _) => Some(text_of(s)),
            Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
            Object::Array(v) => v.get(1).or(v.first()).and_then(|x| x.as_str().ok()).map(text_of),
            Object::Stream(s) => s.decompressed_content().ok().map(|b| text_of(&b)),
            _ => None,
        };
        let kind = match &f.kind[..] {
            b"Tx" => FieldKind::Text(f.flags & 1 << 12 != 0),
            b"Ch" => FieldKind::Choice(f.options.iter().filter_map(word).collect()),
            b"Btn" if f.flags & 1 << 16 == 0 => {
                let on = part(d, q, b"AP").and_then(|a| part(d, &a, b"N")).and_then(|n| n.iter().map(|x| x.0.clone()).find(|k| k != b"Off"));
                FieldKind::Tick(on.map_or("Yes".into(), |k| String::from_utf8_lossy(&k).into_owned()))
            }
            _ => continue,
        };
        let value = f.value.as_ref().and_then(word).unwrap_or_default();
        out.push(Box_ { field, seen: id, about: Field { name: f.name, page: *page, r: Held::of(d, kids[*page]).rect(r), kind, value } });
    }
    out
}
/// What can be filled in, page by page.
pub fn fields(path: &str, key: &str) -> Vec<Field> {
    let Ok(d) = load(path, key) else { return vec![] };
    let kids: Vec<ObjectId> = d.page_iter().collect();
    let Ok(root) = d.catalog() else { return vec![] };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| boxes(&d, root, &kids))).unwrap_or_default().into_iter().map(|b| b.about).collect()
}
/// How large the writing in a box is when nobody says.
pub fn letters(kind: &FieldKind, high: f32) -> f32 {
    if *kind == FieldKind::Text(true) {
        11.0f32.min(high * 0.7)
    } else {
        (high * 0.62).clamp(5.0, 13.0)
    }
}
fn fill(d: &mut Document, root: &Dictionary, values: &[(String, String)], kids: &[ObjectId]) {
    for b in boxes(d, root, kids) {
        let Some((_, v)) = values.iter().find(|v| v.0 == b.about.name) else { continue };
        let Ok(q) = d.get_dictionary(b.seen).cloned() else { continue };
        if let FieldKind::Tick(on) = &b.about.kind {
            let now = if v == on { on.as_str() } else { "Off" };
            if let Ok(f) = d.get_dictionary_mut(b.field) {
                f.set("V", name(if v.is_empty() { "Off" } else { v }));
            }
            if let Ok(w) = d.get_dictionary_mut(b.seen) {
                w.set("AS", name(now));
            }
            continue;
        }
        let r = q.get(b"Rect").ok().and_then(|r| numbers(d, r)).unwrap_or_default();
        let (w, h) = (r[2] - r[0], r[3] - r[1]);
        // Text that stands on its side with the page.
        let quarter = part(d, &q, b"MK").and_then(|m| m.get(b"R").and_then(Object::as_i64).ok()).unwrap_or(0).rem_euclid(360) / 90;
        let (tw, th) = if quarter % 2 == 1 { (h, w) } else { (w, h) };
        let size = letters(&b.about.kind, th as f32);
        let many = b.about.kind == FieldKind::Text(true);
        let mut s = String::from("/Tx BMC q ");
        if let Ok((steps, (_, high))) = outline::text(v, FONT, size, many.then_some(tw as f32 - 6.0)) {
            let y = if many { 3.0 } else { (th - high as f64) / 2.0 };
            let turn = match quarter {
                1 => format!("0 1 -1 0 {w:.3} 0 cm "),
                2 => format!("-1 0 0 -1 {w:.3} {h:.3} cm "),
                3 => format!("0 -1 1 0 0 {h:.3} cm "),
                _ => String::new(),
            };
            let _ = write!(s, "{turn}0 0 {tw:.3} {th:.3} re W n 1 0 0 -1 0 {th:.3} cm 0 0 0 rg {}f ", drawn(&steps, (3.0, y)));
        }
        s.push_str("Q EMC");
        let mut x = stream(s);
        x.dict.set("Type", name("XObject"));
        x.dict.set("Subtype", name("Form"));
        x.dict.set("BBox", Object::Array([0.0, 0.0, w, h].map(Object::Real).to_vec()));
        let look = d.add_object(x);
        if let Ok(f) = d.get_dictionary_mut(b.field) {
            f.set("V", to_text(v));
            f.remove(b"I");
        }
        if let Ok(q) = d.get_dictionary_mut(b.seen) {
            q.set("AP", Object::Dictionary(dict(&[("N", Object::Reference(look))])));
        }
    }
}

// A signature is drawn once and kept for this account only.

/// Lines in a box that is as wide as one, and how high it is for that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signature {
    pub lines: Vec<Vec<(f32, f32)>>,
    pub high: f32,
}
impl Signature {
    /// Out of what was drawn, wherever that was.
    pub fn of(lines: &[Vec<(f32, f32)>]) -> Option<Signature> {
        let all = || lines.iter().flatten();
        let (x0, x1) = (all().map(|p| p.0).fold(f32::MAX, f32::min), all().map(|p| p.0).fold(f32::MIN, f32::max));
        let (y0, y1) = (all().map(|p| p.1).fold(f32::MAX, f32::min), all().map(|p| p.1).fold(f32::MIN, f32::max));
        let w = x1 - x0;
        if w < 8.0 {
            return None;
        }
        Some(Signature { lines: lines.iter().map(|l| l.iter().map(|p| ((p.0 - x0) / w, (p.1 - y0) / w)).collect()).collect(), high: (y1 - y0) / w })
    }
    fn file() -> std::path::PathBuf {
        crate::util::data_dir().join("signature.bin")
    }
    pub fn have() -> bool {
        Self::file().is_file()
    }
    pub fn load() -> Option<Signature> {
        let b = crate::util::opened(&std::fs::read(Self::file()).ok()?)?;
        let n: Vec<f32> = b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        let (mut lines, mut i) = (vec![], 1);
        while let Some(k) = n.get(i).map(|k| *k as usize) {
            lines.push(n.get(i + 1..i + 1 + k * 2)?.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect());
            i += 1 + k * 2;
        }
        Some(Signature { lines, high: *n.first()? })
    }
    pub fn save(&self) -> bool {
        let mut v = vec![self.high];
        for l in &self.lines {
            v.push(l.len() as f32);
            v.extend(l.iter().flat_map(|p| [p.0, p.1]));
        }
        let b: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
        crate::util::sealed(&b).is_some_and(|b| std::fs::write(Self::file(), b).is_ok())
    }
    pub fn forget() {
        let _ = std::fs::remove_file(Self::file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Pixels;
    use std::path::PathBuf;

    struct Room(PathBuf);
    impl Room {
        fn new(n: &str) -> Room {
            unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            let p = std::env::temp_dir().join(format!("rancor-paper-{n}-{}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Room(p)
        }
        fn at(&self, n: &str) -> PathBuf {
            self.0.join(n)
        }
        /// Pages of 200 by 100 points, each with one square: the first at the left, the next ones further to the right.
        fn doc(&self, n: &str, pages: usize, field: bool) -> (String, String) {
            let mut d = Document::with_version("1.5");
            let tree = d.new_object_id();
            let mut kids = vec![];
            for i in 0..pages {
                let c = d.add_object(Stream::new(Dictionary::new(), format!("0 0 0 rg {} 40 20 20 re f", i * 40).into_bytes()));
                kids.push(Object::Reference(d.add_object(dict(&[("Type", name("Page")), ("Parent", Object::Reference(tree)), ("Contents", Object::Reference(c))]))));
            }
            let n4 = |v: [i64; 4]| Object::Array(v.map(Object::Integer).to_vec());
            let mut root = dict(&[("Type", name("Catalog")), ("Pages", Object::Reference(tree))]);
            if field {
                let f =
                    d.add_object(dict(&[("Type", name("Annot")), ("Subtype", name("Widget")), ("FT", name("Tx")), ("T", to_text("who")), ("Rect", n4([100, 10, 190, 34])), ("F", Object::Integer(4))]));
                d.get_dictionary_mut(kids[0].as_reference().unwrap()).unwrap().set("Annots", Object::Array(vec![Object::Reference(f)]));
                root.set("AcroForm", Object::Dictionary(dict(&[("Fields", Object::Array(vec![Object::Reference(f)]))])));
            }
            d.objects.insert(tree, Object::Dictionary(dict(&[("Type", name("Pages")), ("Count", Object::Integer(pages as i64)), ("Kids", Object::Array(kids)), ("MediaBox", n4([0, 0, 200, 100]))])));
            let root = d.add_object(root);
            d.trailer.set("Root", Object::Reference(root));
            let p = self.at(n);
            d.save(&p).unwrap();
            (p.to_string_lossy().into_owned(), String::new())
        }
        fn make(&self, b: &Book) -> String {
            let p = self.at("out.pdf");
            write(b, &p, &|_| true).unwrap();
            p.to_string_lossy().into_owned()
        }
    }
    impl Drop for Room {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn draw(p: &str, key: &str) -> Vec<Pixels> {
        let all: Vec<usize> = (0..pages(p, key).unwrap()).collect();
        let mut v = vec![];
        pdf::draw(p, key, &all, 400, &mut |_, p| {
            v.push(p);
            true
        })
        .unwrap();
        v
    }
    /// Is it dark there? In points of the page as it is seen, two dots each.
    fn dark(p: &Pixels, x: u32, y: u32) -> bool {
        p.bgra[((y * 2 * p.w + x * 2) * 4) as usize] < 100
    }
    fn any(p: &Pixels, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> bool {
        (y0..y1).any(|y| (x0..x1).any(|x| dark(p, x, y)))
    }

    #[test]
    fn pages_are_chosen_as_typed() {
        assert_eq!(chosen("1-3, 5", 9), Some(vec![0, 1, 2, 4]));
        assert_eq!(chosen("8-", 9), Some(vec![7, 8]));
        assert_eq!(chosen("3-1", 9), Some(vec![2, 1, 0]));
        assert_eq!(chosen("10", 9), None);
        assert_eq!(chosen("a", 9), None);
        assert_eq!(chosen("", 9), None);
    }
    #[test]
    fn pages_are_put_together() {
        let r = Room::new("join");
        let (a, b) = (r.doc("a.pdf", 2, false), r.doc("b.pdf", 3, false));
        let p = r.make(&Book { files: vec![a.clone(), b.clone()], ..Default::default() });
        assert_eq!(pages(&p, ""), Ok(5));
        let v = draw(&p, "");
        let first: Vec<bool> = v.iter().map(|p| dark(p, 10, 50)).collect();
        assert_eq!(first, [true, false, true, false, false]);
        // In another order, one of them twice, one turned to the right.
        let sheet = |file, page, turn| Sheet { file, page, turn };
        let p = r.make(&Book { files: vec![a, b], sheets: vec![sheet(1, 2, 0), sheet(0, 0, 0), sheet(0, 0, 1)], ..Default::default() });
        let v = draw(&p, "");
        assert_eq!(v.len(), 3);
        assert!(dark(&v[0], 90, 50) && dark(&v[1], 10, 50));
        assert!(v[2].h == 800 && v[2].w == 400);
        // Its left edge is at the top now.
        assert!(any(&v[2], (90, 10, 110, 30)) && !any(&v[2], (0, 100, 200, 400)));
        assert_eq!(write(&Book { files: vec![r.doc("c.pdf", 1, false)], sheets: vec![sheet(0, 4, 0)], ..Default::default() }, &r.at("no.pdf"), &|_| true), Err(Why::Damaged));
        assert_eq!(write(&Book { files: vec![r.doc("c.pdf", 1, false)], ..Default::default() }, &r.at("no.pdf"), &|_| false), Err(Why::Stopped));
        assert!(!r.at("no.pdf").exists() && !r.at("no.part").exists());
    }
    #[test]
    fn a_lock_holds() {
        let r = Room::new("lock");
        let b = Book { files: vec![r.doc("a.pdf", 1, false)], lock: Some("zażółć 1".into()), ..Default::default() };
        let p = r.make(&b);
        assert_eq!((pages(&p, ""), pages(&p, "no"), pages(&p, "zażółć 1")), (Err(Why::Locked), Err(Why::Locked), Ok(1)));
        assert!(dark(&draw(&p, "zażółć 1")[0], 10, 50));
        // And comes off again.
        let q = r.at("open.pdf");
        write(&Book { files: vec![(p, "zażółć 1".into())], ..Default::default() }, &q, &|_| true).unwrap();
        assert_eq!(pages(&q.to_string_lossy(), ""), Ok(1));
    }
    #[test]
    fn it_is_filled_in_and_signed() {
        let r = Room::new("fill");
        let a = r.doc("a.pdf", 2, true);
        let f = fields(&a.0, "");
        assert_eq!((f.len(), f[0].name.as_str(), f[0].page, &f[0].kind), (1, "who", 0, &FieldKind::Text(false)));
        assert!((f[0].r.x - 0.5).abs() < 0.01 && (f[0].r.y - 0.66).abs() < 0.01);
        let line = |y: f32| Mark::Lines { lines: vec![vec![(0.55, y), (0.75, y), (0.95, y)]], thick: 4.0, color: [0.0, 0.0, 0.0] };
        // The first page has a box where the signature goes.
        let mut b = Book { files: vec![a], fields: vec![("who".into(), "Łucja".into())], ..Default::default() };
        let p = r.make(&b);
        assert_eq!(fields(&p, "")[0].value, "Łucja");
        assert!(any(&draw(&p, "")[0], (102, 74, 135, 90)), "the name");
        b.marks = vec![(0, line(0.7)), (1, line(0.2))];
        let p = r.make(&b);
        assert!(fields(&p, "").is_empty(), "nobody writes under a signature");
        let v = draw(&p, "");
        assert!(any(&v[0], (102, 74, 135, 90)), "the name");
        assert!(dark(&v[0], 180, 70) && dark(&v[1], 180, 20) && !dark(&v[1], 180, 70));
    }
    #[test]
    fn writing_stands_upright_on_a_turned_page() {
        let r = Room::new("upright");
        let a = r.doc("a.pdf", 1, false);
        // The page lies on its side; the words begin a tenth from its right end and go down it, as its own file has it.
        let text = Mark::Text { at: (0.5, 0.95), size: 12.0, text: "MMMMMM".into(), color: [0.0; 3], turn: 1 };
        let b = Book { files: vec![a], sheets: vec![Sheet { turn: 1, ..Default::default() }], marks: vec![(0, text)], ..Default::default() };
        let v = draw(&r.make(&b), "");
        // Seen as it is held: 100 wide and 200 high.
        let p = &v[0];
        let at = |x: f32, y: f32| p.bgra[(((y * p.h as f32) as u32 * p.w + (x * p.w as f32) as u32) * 4) as usize] < 100;
        let any = |x0: f32, x1: f32, y0: f32, y1: f32| (0..40).any(|i| (0..80).any(|j| at(x0 + (x1 - x0) * j as f32 / 80.0, y0 + (y1 - y0) * i as f32 / 40.0)));
        assert!(any(0.06, 0.6, 0.5, 0.58), "to the right of where it begins");
        assert!(!any(0.06, 0.6, 0.62, 0.8) && !any(0.1, 0.9, 0.3, 0.48));
    }
    #[test]
    fn a_picture_is_a_page_too() {
        let r = Room::new("picture");
        let a = r.doc("a.pdf", 1, false);
        let png = r.at("b.png");
        image::save_png(&png, &Pixels { w: 300, h: 200, bgra: [10, 10, 10, 255].repeat(60_000) }).unwrap();
        let p = r.make(&Book { files: vec![a, (png.to_string_lossy().into_owned(), String::new())], ..Default::default() });
        let v = draw(&p, "");
        assert!(v.len() == 2 && v[1].bgra[((v[1].h / 2 * v[1].w + v[1].w / 2) * 4) as usize] < 60);
    }
    #[test]
    fn a_scan_can_be_searched() {
        let r = Room::new("scan");
        let (a, _) = r.doc("a.pdf", 1, false);
        // Writing that is only a shape, as in a scan.
        let mark = Mark::Text { at: (0.2, 0.05), size: 18.0, text: "Hello paper".into(), color: [0.0; 3], turn: 0 };
        let Ok(mut d) = load(&a, "") else { panic!() };
        let page = d.page_iter().next().unwrap();
        let shape = put(&Held::of(&d, page), &mark);
        let shape: String = shape.lines().map(|l| l.split("BT ").next().unwrap().to_string() + "\n").collect();
        let c = d.add_object(stream(shape));
        d.get_dictionary_mut(page).unwrap().set("Contents", Object::Reference(c));
        d.save(&a).unwrap();
        assert!(!written(&d, page));
        let p = r.make(&Book { files: vec![(a, String::new())], words: true, ..Default::default() });
        let d = load(&p, "").unwrap();
        let t = d.extract_text(&[1]).unwrap();
        assert!(t.contains("Hello") && t.contains("paper"), "{t:?}");
        assert!(any(&draw(&p, "")[0], (40, 5, 140, 30)));
    }
    #[test]
    fn a_signature_is_kept_locked() {
        let s = Signature::of(&[vec![(10.0, 10.0), (110.0, 60.0)], vec![(20.0, 20.0)]]).unwrap();
        assert!((s.high - 0.5).abs() < 0.001 && s.lines[0][1] == (1.0, 0.5));
        assert!(Signature::of(&[vec![(1.0, 1.0)]]).is_none());
        let b = crate::util::sealed(b"a signature").unwrap();
        assert!(!b.windows(4).any(|w| w == b"sign"));
        assert_eq!(crate::util::opened(&b).unwrap(), b"a signature");
    }
}

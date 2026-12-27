//! A board without an end: boxes, arrows, writing and pictures on it. It is kept in the open format of Excalidraw. What a
//! file says that nobody here knows stays in it, and what is not changed here is written back as it was.
use crate::marks::At;
use crate::order::Order as _;
use crate::snap::span;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Box,
    Diamond,
    Oval,
    Arrow,
    Line,
    Pen,
    Text,
    Image,
    Frame,
    /// It is kept, but not drawn.
    Other,
}
impl Kind {
    fn of(s: &str) -> Kind {
        match s {
            "rectangle" => Kind::Box,
            "diamond" => Kind::Diamond,
            "ellipse" => Kind::Oval,
            "arrow" => Kind::Arrow,
            "line" => Kind::Line,
            "freedraw" => Kind::Pen,
            "text" => Kind::Text,
            "image" => Kind::Image,
            "frame" | "magicframe" => Kind::Frame,
            _ => Kind::Other,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Kind::Box => "rectangle",
            Kind::Diamond => "diamond",
            Kind::Oval => "ellipse",
            Kind::Arrow => "arrow",
            Kind::Line => "line",
            Kind::Pen => "freedraw",
            Kind::Text | Kind::Other => "text",
            Kind::Image => "image",
            Kind::Frame => "frame",
        }
    }
    /// Made of points one after the other.
    pub fn path(self) -> bool {
        matches!(self, Kind::Arrow | Kind::Line | Kind::Pen)
    }
    /// Arrows can hold on to it, and writing can be in it.
    pub fn holds(self) -> bool {
        matches!(self, Kind::Box | Kind::Diamond | Kind::Oval)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    Solid,
    Lines,
    Cross,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dash {
    Whole,
    Dashed,
    Dotted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Font {
    Hand,
    Plain,
    Code,
}
/// How something new is to look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pen {
    pub ink: String,
    pub back: String,
    pub fill: Fill,
    pub wide: f32,
    pub dash: Dash,
    /// Zero: drawn with a ruler. One: by hand.
    pub rough: f32,
    pub round: bool,
    pub size: f32,
    pub font: Font,
}
pub const NONE: &str = "transparent";
impl Default for Pen {
    fn default() -> Pen {
        Pen { ink: "#1e1e1e".into(), back: NONE.into(), fill: Fill::Solid, wide: 2.0, dash: Dash::Whole, rough: 1.0, round: true, size: 20.0, font: Font::Hand }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// As the file has it.
    raw: Map<String, Value>,
    pub id: String,
    pub kind: Kind,
    /// Before it is turned.
    pub r: Rect,
    pub angle: f32,
    pub ink: String,
    pub back: String,
    pub fill: Fill,
    pub wide: f32,
    pub dash: Dash,
    pub rough: f32,
    pub round: bool,
    /// 0–1.
    pub alpha: f32,
    /// Where they are on the board.
    pub points: Vec<At>,
    /// As it is broken into lines, and as it was written.
    pub text: String,
    pub full: String,
    /// Its width was chosen, and the lines are broken to fit.
    pub narrow: bool,
    pub size: f32,
    pub font: Font,
    /// −1 left, 0 in the middle, 1 right.
    pub align: i8,
    pub lead: f32,
    /// What it is written in.
    pub within: Option<String>,
    /// What an arrow holds on to with its beginning and its end.
    pub ends: [Option<String>; 2],
    /// Has it a head there?
    pub tips: [Option<String>; 2],
    pub groups: Vec<String>,
    /// Which of the pictures of the file.
    pub file: Option<String>,
    /// The part of the picture that shows, as shares of it.
    pub part: Rect,
    pub locked: bool,
    /// An address, or a file of this computer as `file:///…`.
    pub link: Option<String>,
    pub seed: u32,
    gone: bool,
}
fn num(m: &Map<String, Value>, k: &str, or: f32) -> f32 {
    m.get(k).and_then(Value::as_f64).map_or(or, |v| v as f32)
}
fn word(m: &Map<String, Value>, k: &str) -> Option<String> {
    m.get(k)?.as_str().map(String::from)
}
fn put(m: &mut Map<String, Value>, k: &str, v: f32) {
    // A number that is the same as before stays as exact as it was.
    if !m.get(k).and_then(Value::as_f64).is_some_and(|o| o as f32 == v) {
        m.insert(k.into(), json!((v as f64 * 1000.0).round() / 1000.0));
    }
}
fn say(m: &mut Map<String, Value>, k: &str, v: &str) {
    if m.get(k).and_then(Value::as_str) != Some(v) {
        m.insert(k.into(), json!(v));
    }
}
fn around(v: &[At]) -> Rect {
    let low = |f: fn(&At) -> f32| v.iter().map(f).fold(f32::MAX, f32::min);
    let high = |f: fn(&At) -> f32| v.iter().map(f).fold(f32::MIN, f32::max);
    if v.is_empty() {
        return Rect::default();
    }
    span((low(|p| p.0), low(|p| p.1)), (high(|p| p.0), high(|p| p.1)))
}
pub fn turned(p: At, c: At, angle: f32) -> At {
    let (s, k) = angle.sin_cos();
    let (x, y) = (p.0 - c.0, p.1 - c.1);
    (c.0 + x * k - y * s, c.1 + x * s + y * k)
}

impl Thing {
    fn of(raw: Map<String, Value>) -> Option<Thing> {
        let kind = Kind::of(raw.get("type")?.as_str()?);
        let (x, y) = (num(&raw, "x", 0.0), num(&raw, "y", 0.0));
        let points: Vec<At> = if kind.path() {
            let v = raw.get("points").and_then(Value::as_array).into_iter().flatten();
            v.filter_map(|p| Some((p.get(0)?.as_f64()? as f32 + x, p.get(1)?.as_f64()? as f32 + y))).collect()
        } else {
            vec![]
        };
        let r = if kind.path() { around(&points) } else { rect(x, y, num(&raw, "width", 0.0), num(&raw, "height", 0.0)) };
        let end = |k: &str| raw.get(k).and_then(|b| b.get("elementId")).and_then(Value::as_str).map(String::from);
        Some(Thing {
            id: word(&raw, "id")?,
            kind,
            r,
            angle: num(&raw, "angle", 0.0),
            ink: word(&raw, "strokeColor").unwrap_or("#1e1e1e".into()),
            back: word(&raw, "backgroundColor").unwrap_or(NONE.into()),
            fill: match raw.get("fillStyle").and_then(Value::as_str) {
                Some("solid") => Fill::Solid,
                Some("cross-hatch") => Fill::Cross,
                _ => Fill::Lines,
            },
            wide: num(&raw, "strokeWidth", 2.0),
            dash: match raw.get("strokeStyle").and_then(Value::as_str) {
                Some("dashed") => Dash::Dashed,
                Some("dotted") => Dash::Dotted,
                _ => Dash::Whole,
            },
            rough: num(&raw, "roughness", 1.0),
            round: raw.get("roundness").is_some_and(|v| !v.is_null()),
            alpha: num(&raw, "opacity", 100.0) / 100.0,
            points,
            text: word(&raw, "text").unwrap_or_default(),
            full: word(&raw, "originalText").or(word(&raw, "text")).unwrap_or_default(),
            narrow: raw.get("autoResize").and_then(Value::as_bool) == Some(false),
            size: num(&raw, "fontSize", 20.0),
            font: match num(&raw, "fontFamily", 5.0) as i32 {
                1 | 5 => Font::Hand,
                3 | 8 => Font::Code,
                _ => Font::Plain,
            },
            align: match raw.get("textAlign").and_then(Value::as_str) {
                Some("center") => 0,
                Some("right") => 1,
                _ => -1,
            },
            lead: num(&raw, "lineHeight", 1.25),
            within: word(&raw, "containerId"),
            ends: [end("startBinding"), end("endBinding")],
            tips: [word(&raw, "startArrowhead"), word(&raw, "endArrowhead")],
            groups: raw.get("groupIds").and_then(Value::as_array).into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect(),
            file: word(&raw, "fileId"),
            part: match raw.get("crop").and_then(Value::as_object) {
                Some(c) => {
                    let (w, h) = (num(c, "naturalWidth", 1.0).max(1.0), num(c, "naturalHeight", 1.0).max(1.0));
                    rect(num(c, "x", 0.0) / w, num(c, "y", 0.0) / h, num(c, "width", w) / w, num(c, "height", h) / h)
                }
                None => rect(0.0, 0.0, 1.0, 1.0),
            },
            locked: raw.get("locked").and_then(Value::as_bool).unwrap_or(false),
            link: word(&raw, "link").filter(|l| !l.is_empty()),
            seed: num(&raw, "seed", 1.0) as u32,
            gone: raw.get("isDeleted").and_then(Value::as_bool).unwrap_or(false),
            raw,
        })
    }
    /// Something new. Where it is and what is in it comes afterwards.
    pub fn new(kind: Kind, r: Rect, p: &Pen, n: &mut Random) -> Thing {
        let raw = json!({
            "id": n.id(), "type": kind.name(), "x": r.x, "y": r.y, "width": r.w, "height": r.h, "angle": 0, "strokeColor": p.ink, "backgroundColor": p.back,
            "fillStyle": "solid", "strokeWidth": p.wide, "strokeStyle": "solid", "roughness": p.rough, "opacity": 100, "groupIds": [], "frameId": null,
            "roundness": null, "seed": n.next() as u32 >> 1, "version": 1, "versionNonce": n.next() as u32 >> 1, "isDeleted": false, "boundElements": null,
            "updated": now(), "link": null, "locked": false
        });
        let Value::Object(mut raw) = raw else { unreachable!() };
        match kind {
            Kind::Arrow | Kind::Line => {
                raw.insert("points".into(), json!([[0, 0]]));
                raw.insert("lastCommittedPoint".into(), Value::Null);
                raw.insert("startBinding".into(), Value::Null);
                raw.insert("endBinding".into(), Value::Null);
                raw.insert("startArrowhead".into(), Value::Null);
                raw.insert("endArrowhead".into(), if kind == Kind::Arrow { json!("arrow") } else { Value::Null });
                if kind == Kind::Arrow {
                    raw.insert("elbowed".into(), json!(false));
                }
            }
            Kind::Pen => {
                raw.insert("points".into(), json!([[0, 0]]));
                raw.insert("pressures".into(), json!([]));
                raw.insert("simulatePressure".into(), json!(true));
                raw.insert("lastCommittedPoint".into(), Value::Null);
            }
            Kind::Text => {
                for (k, v) in [
                    ("text", json!("")),
                    ("originalText", json!("")),
                    ("fontSize", json!(p.size)),
                    ("fontFamily", json!(5)),
                    ("textAlign", json!("left")),
                    ("verticalAlign", json!("top")),
                    ("containerId", Value::Null),
                    ("autoResize", json!(true)),
                    ("lineHeight", json!(1.25)),
                ] {
                    raw.insert(k.into(), v);
                }
            }
            Kind::Image => {
                raw.insert("status".into(), json!("saved"));
                raw.insert("scale".into(), json!([1, 1]));
                raw.insert("fileId".into(), Value::Null);
                raw.insert("crop".into(), Value::Null);
            }
            _ => {}
        }
        let mut t = Thing::of(raw).unwrap();
        t.wear(p);
        t.store();
        t
    }
    /// Look like that.
    pub fn wear(&mut self, p: &Pen) {
        (self.ink, self.back, self.fill, self.wide, self.dash, self.rough) = (p.ink.clone(), p.back.clone(), p.fill, p.wide, p.dash, p.rough);
        self.round = p.round && self.kind != Kind::Oval && self.kind != Kind::Text && self.kind != Kind::Pen;
        if self.kind == Kind::Text {
            (self.size, self.font, self.back) = (p.size, p.font, NONE.into());
        }
        if self.kind == Kind::Pen {
            self.back = NONE.into();
        }
    }
    /// What it looks like.
    pub fn pen(&self) -> Pen {
        Pen { ink: self.ink.clone(), back: self.back.clone(), fill: self.fill, wide: self.wide, dash: self.dash, rough: self.rough, round: self.round, size: self.size, font: self.font }
    }
    /// Write what has changed into what the file says about it.
    fn store(&mut self) {
        let m = &mut self.raw;
        if self.kind.path() {
            let a = self.points.first().copied().unwrap_or((self.r.x, self.r.y));
            self.r = around(&self.points);
            put(m, "x", a.0);
            put(m, "y", a.1);
            put(m, "width", self.r.w);
            put(m, "height", self.r.h);
            let near = |v: f32| (v as f64 * 100.0).round() / 100.0;
            let new: Vec<Value> = self.points.iter().map(|p| json!([near(p.0 - a.0), near(p.1 - a.1)])).collect();
            let old = m.get("points").and_then(Value::as_array);
            let close = |a: &Value, b: &Value| (0..2).all(|i| a.get(i).and_then(Value::as_f64).zip(b.get(i).and_then(Value::as_f64)).is_some_and(|(a, b)| (a - b).abs() < 0.02));
            // Only moved: the way itself stays as exact as it was.
            if !old.is_some_and(|o| o.len() == new.len() && o.iter().zip(&new).all(|(a, b)| close(a, b))) {
                m.insert("points".into(), Value::Array(new));
                if m.get("pressures").and_then(Value::as_array).is_some_and(|p| !p.is_empty() && p.len() != self.points.len()) {
                    m.insert("pressures".into(), json!([]));
                }
            }
        } else {
            put(m, "x", self.r.x);
            put(m, "y", self.r.y);
            put(m, "width", self.r.w);
            put(m, "height", self.r.h);
        }
        put(m, "angle", self.angle);
        say(m, "strokeColor", &self.ink);
        say(m, "backgroundColor", &self.back);
        let fill = match self.fill {
            Fill::Solid => "solid",
            Fill::Lines => "hachure",
            Fill::Cross => "cross-hatch",
        };
        // "zigzag" and the like are drawn as lines here, and stay what they are.
        if self.fill != Fill::Lines || matches!(m.get("fillStyle").and_then(Value::as_str), Some("solid" | "cross-hatch") | None) {
            say(m, "fillStyle", fill);
        }
        put(m, "strokeWidth", self.wide);
        say(m, "strokeStyle", ["solid", "dashed", "dotted"][self.dash as usize]);
        put(m, "roughness", self.rough);
        put(m, "opacity", (self.alpha * 100.0).round());
        if m.get("roundness").is_some_and(|v| !v.is_null()) != self.round {
            let how = if self.kind == Kind::Box { 3 } else { 2 };
            m.insert("roundness".into(), if self.round { json!({ "type": how }) } else { Value::Null });
        }
        if self.kind == Kind::Text {
            say(m, "text", &self.text);
            if m.get("originalText").is_some() || self.full != self.text {
                say(m, "originalText", &self.full);
            }
            if self.narrow != (m.get("autoResize").and_then(Value::as_bool) == Some(false)) {
                m.insert("autoResize".into(), json!(!self.narrow));
            }
            put(m, "fontSize", self.size);
            let old = m.get("fontFamily").and_then(Value::as_i64).unwrap_or(0);
            let is = match old {
                1 | 5 => Some(Font::Hand),
                3 | 8 => Some(Font::Code),
                0 => None,
                _ => Some(Font::Plain),
            };
            if is != Some(self.font) {
                let (n, lead) = match self.font {
                    Font::Hand => (5, 1.25),
                    Font::Plain => (2, 1.15),
                    Font::Code => (3, 1.2),
                };
                m.insert("fontFamily".into(), json!(n));
                self.lead = lead;
            }
            put(m, "lineHeight", self.lead);
            say(m, "textAlign", ["left", "center", "right"][(self.align + 1) as usize]);
            if self.within.is_some() {
                say(m, "verticalAlign", "middle");
            }
            m.insert("containerId".into(), self.within.as_ref().map_or(Value::Null, |w| json!(w)));
        }
        if self.kind.path() && self.kind != Kind::Pen {
            for (i, k) in ["startBinding", "endBinding"].into_iter().enumerate() {
                let old = m.get(k).and_then(|b| b.get("elementId")).and_then(Value::as_str);
                if old != self.ends[i].as_deref() {
                    m.insert(k.into(), self.ends[i].as_ref().map_or(Value::Null, |e| json!({ "elementId": e, "focus": 0, "gap": GAP })));
                }
            }
            for (i, k) in ["startArrowhead", "endArrowhead"].into_iter().enumerate() {
                if m.get(k).and_then(Value::as_str) != self.tips[i].as_deref() {
                    m.insert(k.into(), self.tips[i].as_ref().map_or(Value::Null, |t| json!(t)));
                }
            }
        }
        if self.kind == Kind::Image {
            m.insert("fileId".into(), self.file.as_ref().map_or(Value::Null, |f| json!(f)));
        }
        let groups = json!(self.groups);
        if m.get("groupIds") != Some(&groups) {
            m.insert("groupIds".into(), groups);
        }
        if m.get("locked").and_then(Value::as_bool) != Some(self.locked) {
            m.insert("locked".into(), json!(self.locked));
        }
        if self.link.is_some() && m.get("link").and_then(Value::as_str) != self.link.as_deref() {
            m.insert("link".into(), json!(self.link));
        }
        let v = m.get("version").and_then(Value::as_i64).unwrap_or(0) + 1;
        m.insert("version".into(), json!(v));
        m.insert("versionNonce".into(), json!((v as u64).wrapping_mul(0x9e37_79b9).wrapping_add(self.seed as u64) & 0x7fff_ffff));
        m.insert("updated".into(), json!(now()));
    }
    /// What a frame is called.
    pub fn name(&self) -> &str {
        self.raw.get("name").and_then(Value::as_str).unwrap_or("")
    }
    pub fn center(&self) -> At {
        (self.r.cx(), self.r.cy())
    }
    /// Everything it covers, as it is turned.
    pub fn bounds(&self) -> Rect {
        let pad = self.wide * 1.5 + 2.0 + if self.kind == Kind::Arrow { 14.0 } else { 0.0 };
        let r = self.r.inset(-pad, -pad);
        if self.angle == 0.0 {
            return r;
        }
        around(&corners(r).map(|p| turned(p, (r.cx(), r.cy()), self.angle)))
    }
    /// Its outline as straight pieces, closed, before it is turned.
    pub fn outline(&self) -> Vec<At> {
        let r = self.r;
        match self.kind {
            Kind::Oval => (0..48).map(|i| (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| (r.cx() + c * r.w / 2.0, r.cy() + s * r.h / 2.0)).collect(),
            Kind::Diamond => {
                let v = [(r.cx(), r.y), (r.right(), r.cy()), (r.cx(), r.bottom()), (r.x, r.cy())];
                if !self.round {
                    return v.into();
                }
                softened(&v, 0.12)
            }
            _ if self.kind.path() => self.points.clone(),
            _ => {
                let q = self.corner();
                if q < 0.5 {
                    return corners(r).into();
                }
                let mut out = vec![];
                for (cx, cy, from) in [(r.right() - q, r.y + q, -0.25), (r.right() - q, r.bottom() - q, 0.0), (r.x + q, r.bottom() - q, 0.25), (r.x + q, r.y + q, 0.5)] {
                    out.extend((0..=6).map(|i| ((from + i as f32 / 24.0) * std::f32::consts::TAU).sin_cos()).map(|(s, c)| (cx + c * q, cy + s * q)));
                }
                out
            }
        }
    }
    /// How round its corners are.
    pub fn corner(&self) -> f32 {
        if self.round && self.kind == Kind::Box {
            (self.r.w.abs().min(self.r.h.abs()) * 0.25).min(32.0)
        } else {
            0.0
        }
    }
    fn closed(&self) -> bool {
        !self.kind.path() || self.kind == Kind::Line && self.points.len() > 2 && self.points.first().zip(self.points.last()).is_some_and(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 1.0)
    }
    pub fn filled(&self) -> bool {
        self.back != NONE && self.closed()
    }
    /// Is this point on it? `full`: what is inside counts as well.
    fn hit(&self, p: At, reach: f32, full: bool) -> bool {
        if !self.bounds().inset(-reach, -reach).contains(p.0, p.1) {
            return false;
        }
        let p = turned(p, self.center(), -self.angle);
        if matches!(self.kind, Kind::Text | Kind::Image) {
            return self.r.inset(-reach, -reach).contains(p.0, p.1);
        }
        let mut v = if self.kind == Kind::Frame { corners(self.r).into() } else { self.outline() };
        if (full || self.filled()) && self.closed() && self.kind != Kind::Frame && inside(&v, p) {
            return true;
        }
        if self.closed() && !self.kind.path() {
            v.push(v[0]);
        }
        let reach = reach + self.wide / 2.0;
        v.windows(2).any(|w| near(p, w[0], w[1]) <= reach) || v.len() == 1 && (v[0].0 - p.0).hypot(v[0].1 - p.1) <= reach
    }
    /// Where a line from its middle to `to` leaves it, a little outside.
    pub fn edge(&self, to: At) -> At {
        let c = self.center();
        let q = turned(to, c, -self.angle);
        let (dx, dy) = (q.0 - c.0, q.1 - c.1);
        let len = dx.hypot(dy).max(0.001);
        let (a, b) = (self.r.w.abs().max(1.0) / 2.0, self.r.h.abs().max(1.0) / 2.0);
        let k = match self.kind {
            Kind::Oval => 1.0 / ((dx / a).powi(2) + (dy / b).powi(2)).sqrt(),
            Kind::Diamond => 1.0 / ((dx / a).abs() + (dy / b).abs()),
            _ => (a / dx.abs().max(1e-6)).min(b / dy.abs().max(1e-6)),
        };
        let far = k * len + GAP;
        turned((c.0 + dx / len * far, c.1 + dy / len * far), c, self.angle)
    }
    /// Lines as they are drawn: with a ruler, or by hand, the same way every time.
    pub fn strokes(&self) -> Vec<Vec<At>> {
        let closed = self.closed() && !self.kind.path();
        let mut v = self.outline();
        if self.round && matches!(self.kind, Kind::Arrow | Kind::Line) && v.len() > 2 {
            v = curved(&v);
        }
        if closed {
            v.push(v[0]);
        }
        let mut out = vec![];
        if self.rough < 0.5 || self.kind == Kind::Pen || v.len() < 2 {
            out.push(v);
        } else {
            let mut n = Random(self.seed as u64 | 1);
            for _ in 0..2 {
                out.append(&mut by_hand(&v, self.rough, self.kind == Kind::Oval || self.corner() > 0.5, &mut n));
            }
        }
        // Two lines on each other would fill each other's gaps.
        let once = || out.iter().take(out.len().div_ceil(2));
        match self.dash {
            Dash::Whole => out,
            Dash::Dashed => once().flat_map(|l| dashed(l, 8.0 + self.wide, 6.0 + self.wide)).collect(),
            Dash::Dotted => once().flat_map(|l| dashed(l, 0.5, 4.0 + self.wide * 1.5)).collect(),
        }
    }
    /// The heads of an arrow: lines, and whether they close to something filled.
    pub fn heads(&self) -> Vec<(Vec<At>, bool)> {
        let n = self.points.len();
        if n < 2 {
            return vec![];
        }
        let head = |i: usize, tip: At, from: At| -> Option<(Vec<At>, bool)> {
            let name = self.tips[i].as_deref()?;
            let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
            let len = dx.hypot(dy);
            if len < 1.0 {
                return None;
            }
            let long = (14.0 + self.wide * 3.0).min(len * 0.6);
            let a = dy.atan2(dx);
            let side = |d: f32| (tip.0 - long * (a + d).cos(), tip.1 - long * (a + d).sin());
            Some(match name {
                "bar" => {
                    let (s, c) = a.sin_cos();
                    (vec![(tip.0 - s * long * 0.4, tip.1 + c * long * 0.4), (tip.0 + s * long * 0.4, tip.1 - c * long * 0.4)], false)
                }
                "dot" | "circle" | "circle_outline" => {
                    let q = long * 0.32;
                    let c = (tip.0 - q * a.cos(), tip.1 - q * a.sin());
                    ((0..16).map(|i| (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos()).map(|(s, k)| (c.0 + k * q, c.1 + s * q)).collect(), true)
                }
                "diamond" | "diamond_outline" => {
                    let end = (tip.0 - long * a.cos(), tip.1 - long * a.sin());
                    let mid = |k: f32| ((tip.0 + end.0) / 2.0 - a.sin() * k, (tip.1 + end.1) / 2.0 + a.cos() * k);
                    (vec![tip, mid(long * 0.3), end, mid(-long * 0.3)], true)
                }
                "triangle" | "triangle_outline" => (vec![side(0.42), tip, side(-0.42)], true),
                _ => (vec![side(0.38), tip, side(-0.38)], false),
            })
        };
        [head(0, self.points[0], self.points[1]), head(1, self.points[n - 1], self.points[n - 2])].into_iter().flatten().collect()
    }
    /// The lines that fill it, where it is filled with lines.
    pub fn hatch(&self) -> Vec<(At, At)> {
        if !self.filled() || self.fill == Fill::Solid {
            return vec![];
        }
        let v = self.outline();
        let gap = (self.wide * 4.0).max(6.0);
        let mut out = hatched(&v, -0.715, gap);
        if self.fill == Fill::Cross {
            out.extend(hatched(&v, 0.855, gap));
        }
        out
    }
}
/// How far from a shape an arrow ends.
const GAP: f32 = 6.0;

fn corners(r: Rect) -> [At; 4] {
    [(r.x, r.y), (r.right(), r.y), (r.right(), r.bottom()), (r.x, r.bottom())]
}
fn softened(v: &[At], by: f32) -> Vec<At> {
    let n = v.len();
    let mix = |a: At, b: At, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut out = vec![];
    for i in 0..n {
        let (p, c, q) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
        let (a, b) = (mix(c, p, by), mix(c, q, by));
        out.extend((0..=4).map(|k| k as f32 / 4.0).map(|t| mix(mix(a, c, t), mix(c, b, t), t)));
    }
    out
}
/// A soft line through all of these points.
fn curved(v: &[At]) -> Vec<At> {
    let n = v.len();
    let mut out = vec![v[0]];
    for i in 0..n - 1 {
        let (a, b, c, d) = (v[i.saturating_sub(1)], v[i], v[i + 1], v[(i + 2).min(n - 1)]);
        for k in 1..=10 {
            let t = k as f32 / 10.0;
            let one = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            out.push((one(a.0, b.0, c.0, d.0), one(a.1, b.1, c.1, d.1)));
        }
    }
    out
}
fn near((x, y): At, a: At, b: At) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx * dx + dy * dy;
    let t = if n > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / n).clamp(0.0, 1.0) } else { 0.0 };
    (x - a.0 - dx * t).hypot(y - a.1 - dy * t)
}
fn inside(v: &[At], (x, y): At) -> bool {
    let n = v.len();
    let mut on = false;
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            on = !on;
        }
    }
    on
}
/// What somebody meant to draw: a straight line, a box, an oval or a diamond. Nothing: it is none of these.
pub fn meant(v: &[At]) -> Option<(Kind, Vec<At>)> {
    let r = around(v);
    let (a, b) = (*v.first()?, *v.last()?);
    let far = r.w.hypot(r.h);
    if v.len() < 6 || far < 1.0 {
        return None;
    }
    let chord = (b.0 - a.0).hypot(b.1 - a.1);
    if chord > far * 0.9 && v.iter().all(|p| near(*p, a, b) < chord * 0.06) {
        // Nearly level or upright is meant to be.
        let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        let b = match (dx, dy) {
            _ if dy < dx * 0.07 => (b.0, a.1),
            _ if dx < dy * 0.07 => (a.0, b.1),
            _ => b,
        };
        return Some((Kind::Line, vec![a, b]));
    }
    // The ends have to meet, more or less, and it has to have an inside.
    if chord > far * 0.22 || r.w.min(r.h) < far * 0.12 {
        return None;
    }
    let area = v.iter().zip(v.iter().cycle().skip(1)).map(|(p, q)| p.0 * q.1 - q.0 * p.1).sum::<f32>().abs() / 2.0 / (r.w * r.h);
    let (cx, cy) = (r.cx(), r.cy());
    let off = |q: [At; 4]| v.iter().map(|p| (0..4).map(|i| near(*p, q[i], q[(i + 1) % 4])).fold(f32::MAX, f32::min)).sum::<f32>() / v.len() as f32;
    let boxed = off(corners(r));
    let diamond = off([(cx, r.y), (r.right(), cy), (cx, r.bottom()), (r.x, cy)]);
    let oval = v.iter().map(|p| ((p.0 - cx) / (r.w / 2.0)).hypot((p.1 - cy) / (r.h / 2.0))).map(|k| (k - 1.0).abs() * r.w.min(r.h) / 2.0).sum::<f32>() / v.len() as f32;
    let all = [(Kind::Box, boxed, 0.92), (Kind::Diamond, diamond, 0.5), (Kind::Oval, oval, 0.785)];
    let best = all.into_iter().filter(|(_, _, full)| (area - full).abs() < 0.16).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (best.1 < far * 0.045).then(|| (best.0, vec![(r.x, r.y), (r.right(), r.bottom())]))
}
/// The address of a file of this computer.
pub fn link_to(path: &str) -> String {
    let mut s = String::from("file:///");
    for b in path.replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:()".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}
#[derive(Debug, PartialEq)]
pub enum Goal {
    Web(String),
    /// On a drive of this computer.
    Place(String),
}
/// Where a link leads. Boards come from other people too, so everything but pages and files of this computer leads nowhere.
pub fn goal(link: &str) -> Option<Goal> {
    let l = link.trim();
    let low = l.to_ascii_lowercase();
    if l.chars().any(|c| c.is_control()) {
        return None;
    }
    if low.starts_with("https://") || low.starts_with("http://") {
        return Some(Goal::Web(l.into()));
    }
    let rest = low.starts_with("file:///").then(|| &l[8..])?;
    let mut out = vec![];
    let mut i = rest.bytes();
    while let Some(b) = i.next() {
        out.push(if b == b'%' { u8::from_str_radix(std::str::from_utf8(&[i.next()?, i.next()?]).ok()?, 16).ok()? } else { b });
    }
    let p = String::from_utf8(out).ok()?.replace('/', "\\");
    let b = p.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !p[2..].contains(':') && !p.chars().any(|c| c.is_control());
    drive.then_some(Goal::Place(p))
}
/// How the card of an address is called.
pub fn called(web: &str) -> String {
    let s = web.split_once("://").map_or(web, |s| s.1);
    let s = s.split(['?', '#']).next().unwrap_or(s).trim_end_matches('/');
    let s = s.strip_prefix("www.").unwrap_or(s);
    if s.chars().count() > 48 {
        s.chars().take(47).chain(['…']).collect()
    } else {
        s.into()
    }
}
/// A little off, as a hand is. Corners stay corners, and lines overshoot them by a hair.
fn by_hand(v: &[At], rough: f32, soft: bool, n: &mut Random) -> Vec<Vec<At>> {
    let mut off = |by: f32| (n.part() * 2.0 - 1.0) * by;
    if soft {
        // One long line that wanders a little.
        let whole: f32 = v.windows(2).map(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1)).sum();
        let by = rough * (whole / 300.0).clamp(0.5, 1.4);
        let mut wander = (off(by), off(by));
        let out = v
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i % 5 == 0 {
                    wander = (wander.0 * 0.4 + off(by), wander.1 * 0.4 + off(by));
                }
                (p.0 + wander.0, p.1 + wander.1)
            })
            .collect();
        return vec![out];
    }
    let mut out = vec![];
    // Long lines of many small pieces are drawn in one go.
    let many = v.len() > 12;
    let mut line = vec![];
    for w in v.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (a.0 - b.0).hypot(a.1 - b.1);
        let by = rough * (len / 120.0).clamp(0.25, 1.6);
        if many {
            line.push((a.0 + off(by), a.1 + off(by)));
            continue;
        }
        let bow = off(by * 1.4);
        let (ux, uy) = if len > 0.0 { ((b.0 - a.0) / len, (b.1 - a.1) / len) } else { (0.0, 0.0) };
        let at = |t: f32, side: f32| (a.0 + (b.0 - a.0) * t - uy * side, a.1 + (b.1 - a.1) * t + ux * side);
        let (p, q) = (at(0.0, off(by * 0.7)), at(1.0, off(by * 0.7)));
        out.push(vec![p, at(0.3, bow), at(0.7, bow + off(by * 0.4)), q]);
    }
    if many {
        line.extend(v.last());
        out.push(line);
    }
    out
}
fn dashed(v: &[At], on: f32, off: f32) -> Vec<Vec<At>> {
    let (mut out, mut now) = (vec![], vec![v[0]]);
    let (mut left, mut drawing) = (on, true);
    for w in v.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut len = (a.0 - b.0).hypot(a.1 - b.1);
        while len > left {
            let t = left / len;
            a = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            len -= left;
            if drawing {
                now.push(a);
                out.push(std::mem::take(&mut now));
            } else {
                now = vec![a];
            }
            (drawing, left) = (!drawing, if drawing { off } else { on });
            if out.len() > 4000 {
                return out;
            }
        }
        left -= len;
        if drawing {
            now.push(b);
        }
    }
    if drawing && now.len() > 1 {
        out.push(now);
    }
    out
}
fn hatched(v: &[At], angle: f32, gap: f32) -> Vec<(At, At)> {
    let c = (0.0, 0.0);
    let flat: Vec<At> = v.iter().map(|p| turned(*p, c, -angle)).collect();
    let r = around(&flat);
    let gap = gap.max(r.h / 600.0);
    let (mut out, mut y) = (vec![], r.y + gap / 2.0);
    while y < r.bottom() {
        let mut xs: Vec<f32> = (0..flat.len())
            .filter_map(|i| {
                let (a, b) = (flat[i], flat[(i + 1) % flat.len()]);
                ((a.1 > y) != (b.1 > y)).then(|| (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0)
            })
            .collect();
        xs.order_by(f32::total_cmp);
        out.extend(xs.as_chunks::<2>().0.iter().map(|p| (turned((p[0], y), c, angle), turned((p[1], y), c, angle))));
        y += gap;
    }
    out
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
/// Numbers nobody could guess at once; good enough for names.
#[derive(Clone, Debug)]
pub struct Random(u64);
impl Default for Random {
    fn default() -> Random {
        use std::hash::{BuildHasher, Hasher};
        Random(std::collections::hash_map::RandomState::new().build_hasher().finish() | 1)
    }
}
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn part(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn id(&mut self) -> String {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
        (0..21).map(|_| ABC[self.next() as usize & 63] as char).collect()
    }
}

fn names(ids: &[String]) -> HashSet<&str> {
    ids.iter().map(String::as_str).collect()
}
/// How a colour looks on dark paper: light where it was dark, and still itself. The way Excalidraw does it.
pub fn on_dark([r, g, b]: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|v| 0.93 - 0.86 * v);
    [-0.574 * r + 1.43 * g + 0.144 * b, 0.426 * r + 0.43 * g + 0.144 * b, 0.426 * r + 1.43 * g - 0.856 * b].map(|v| v.clamp(0.0, 1.0))
}

pub type State = Vec<Rc<Thing>>;
pub struct Board {
    /// What the file says besides the things and the pictures.
    top: Map<String, Value>,
    pub things: State,
    /// Pictures, by their names, as the file has them.
    pub files: Map<String, Value>,
    past: Vec<State>,
    future: Vec<State>,
    pub random: Random,
    /// Goes up with every change.
    pub turn: u64,
}
impl Default for Board {
    fn default() -> Board {
        let Value::Object(top) = json!({ "type": "excalidraw", "version": 2, "source": "https://github.com/Bloom-Corp/rancor", "appState": { "gridSize": 20, "gridStep": 5, "gridModeEnabled": false, "viewBackgroundColor": "#ffffff" } })
        else {
            unreachable!()
        };
        Board { top, things: vec![], files: Map::new(), past: vec![], future: vec![], random: Random::default(), turn: 0 }
    }
}
impl Board {
    /// `None`: this is no board.
    pub fn read(s: &str) -> Option<Board> {
        let Value::Object(mut top) = serde_json::from_str(s).ok()? else { return None };
        if !top.get("type").and_then(Value::as_str).is_some_and(|t| t.starts_with("excalidraw")) {
            return None;
        }
        let Some(Value::Array(v)) = top.remove("elements") else { return None };
        let files = match top.remove("files") {
            Some(Value::Object(f)) => f,
            _ => Map::new(),
        };
        let things = v.into_iter().filter_map(|e| if let Value::Object(m) = e { Thing::of(m).map(Rc::new) } else { None }).collect();
        Some(Board { top, things, files, ..Default::default() })
    }
    pub fn write(&self) -> String {
        let mut m = self.top.clone();
        m.insert("elements".into(), Value::Array(self.things.iter().map(|t| Value::Object(t.raw.clone())).collect()));
        // Only the pictures that are still there.
        let used: HashSet<&str> = self.things.iter().filter_map(|t| t.file.as_deref()).collect();
        m.insert("files".into(), Value::Object(self.files.iter().filter(|(k, _)| used.contains(k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()));
        serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default()
    }
    /// The colour of the paper, as the file says.
    pub fn paper(&self) -> String {
        self.top.get("appState").and_then(|a| a.get("viewBackgroundColor")).and_then(Value::as_str).unwrap_or("#ffffff").into()
    }
    pub fn seen(&self) -> impl Iterator<Item = &Rc<Thing>> {
        self.things.iter().filter(|t| !t.gone)
    }
    pub fn find(&self, id: &str) -> Option<&Rc<Thing>> {
        self.things.iter().find(|t| t.id == id && !t.gone)
    }
    /// Whatever comes next can be taken back.
    pub fn note(&mut self) {
        self.past.push(self.things.clone());
        if self.past.len() > 300 {
            self.past.remove(0);
        }
        self.future.clear();
        self.turn += 1;
    }
    /// Take the last note back if nothing has come of it.
    pub fn settle(&mut self) {
        let same = |a: &State, b: &State| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Rc::ptr_eq(a, b));
        if self.past.last().is_some_and(|p| same(p, &self.things)) {
            self.past.pop();
        }
    }
    /// The last two steps are one from now on.
    pub fn join(&mut self) {
        if self.past.len() > 1 {
            self.past.pop();
        }
    }
    pub fn can(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }
    pub fn undo(&mut self) -> bool {
        let Some(p) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.things, p));
        self.turn += 1;
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(p) = self.future.pop() else { return false };
        self.past.push(std::mem::replace(&mut self.things, p));
        self.turn += 1;
        true
    }
    /// Change some, and whatever hangs on them.
    pub fn change(&mut self, ids: &[String], mut f: impl FnMut(&mut Thing)) {
        let ids = names(ids);
        for t in self.things.iter_mut().filter(|t| ids.contains(t.id.as_str())) {
            let t = Rc::make_mut(t);
            f(t);
            t.store();
        }
        self.turn += 1;
    }
    /// The writing in something.
    pub fn label(&self, id: &str) -> Option<&Rc<Thing>> {
        self.things.iter().find(|t| !t.gone && t.within.as_deref() == Some(id))
    }
    /// Arrows that hold on to one of these.
    pub fn held(&self, ids: &[String]) -> Vec<String> {
        let ids = names(ids);
        self.seen().filter(|t| t.ends.iter().flatten().any(|e| ids.contains(e.as_str()))).map(|t| t.id.clone()).collect()
    }
    /// All that belongs together with these: groups, and what is written in something.
    pub fn whole(&self, ids: &[String]) -> Vec<String> {
        let ids = names(ids);
        let there: HashSet<&str> = self.seen().map(|t| t.id.as_str()).collect();
        let groups: HashSet<&String> = self.seen().filter(|t| ids.contains(t.id.as_str())).filter_map(|t| t.groups.last()).collect();
        let first: HashSet<&String> = self
            .seen()
            .filter(|t| ids.contains(t.id.as_str()) || t.groups.last().is_some_and(|g| groups.contains(g)))
            .map(|t| t.within.as_ref().filter(|w| there.contains(w.as_str())).unwrap_or(&t.id))
            .collect();
        self.seen().filter(|t| first.contains(&t.id)).map(|t| t.id.clone()).collect()
    }
    /// With their writing.
    pub fn with_labels(&self, ids: &[String]) -> Vec<String> {
        let ids = names(ids);
        self.seen().filter(|t| ids.contains(t.id.as_str()) || t.within.as_ref().is_some_and(|w| ids.contains(w.as_str()))).map(|t| t.id.clone()).collect()
    }
    pub fn around(&self, ids: &[String]) -> Option<Rect> {
        let ids = names(ids);
        let v: Vec<At> = self.seen().filter(|t| ids.contains(t.id.as_str())).flat_map(|t| if t.angle == 0.0 { corners(t.r) } else { corners(t.r).map(|p| turned(p, t.center(), t.angle)) }).collect();
        (!v.is_empty()).then(|| around(&v))
    }
    pub fn all(&self) -> Vec<String> {
        self.seen().filter(|t| !t.locked && t.kind != Kind::Other && t.within.is_none()).map(|t| t.id.clone()).collect()
    }
    /// The uppermost at this place. Writing in something stands for that.
    pub fn hit(&self, p: At, reach: f32) -> Option<String> {
        let on = |t: &&Rc<Thing>| !t.gone && !t.locked && t.kind != Kind::Other && (t.hit(p, reach, false) || t.kind.holds() && t.hit(p, reach, true) && self.label(&t.id).is_some());
        let t = self.things.iter().rev().find(on)?;
        Some(t.within.clone().filter(|w| self.find(w).is_some()).unwrap_or(t.id.clone()))
    }
    /// Something an arrow could hold on to there.
    pub fn grip(&self, p: At, reach: f32, not: &str) -> Option<String> {
        let can = |t: &&Rc<Thing>| !t.gone && t.id != not && (t.kind.holds() || t.kind == Kind::Image || t.kind == Kind::Text && t.within.is_none());
        self.things.iter().rev().filter(can).filter(|t| t.hit(p, reach, true)).min_by(|a, b| (a.r.w * a.r.h).total_cmp(&(b.r.w * b.r.h))).map(|t| t.id.clone())
    }
    /// All that lie wholly in there.
    pub fn within(&self, r: Rect) -> Vec<String> {
        let inside = |t: &&Rc<Thing>| {
            let b = if t.angle == 0.0 { t.r } else { t.bounds() };
            !t.locked && t.kind != Kind::Other && t.within.is_none() && b.x >= r.x && b.y >= r.y && b.right() <= r.right() && b.bottom() <= r.bottom()
        };
        let v: Vec<String> = self.seen().filter(inside).map(|t| t.id.clone()).collect();
        self.whole(&v)
    }
    pub fn shift(&mut self, ids: &[String], d: At) {
        let all = self.with_labels(ids);
        self.change(&all, |t| {
            t.r = t.r.offset(d.0, d.1);
            t.points.iter_mut().for_each(|p| *p = (p.0 + d.0, p.1 + d.1));
        });
        self.follow(ids, Some(d));
    }
    /// Arrows go where the things go that they hold on to. `d`: those were only moved, by so much.
    fn follow(&mut self, ids: &[String], d: Option<At>) {
        let arrows: Vec<String> = self.held(ids).into_iter().filter(|a| !ids.contains(a) || d.is_none()).collect();
        for a in arrows {
            self.route(&a, ids, d);
        }
    }
    fn route(&mut self, id: &str, moved: &[String], d: Option<At>) {
        let Some(t) = self.find(id).cloned() else { return };
        let n = t.points.len();
        if n < 2 {
            return;
        }
        let mut v = t.points.clone();
        let straight = |k: &str| t.raw.get(k).and_then(|b| b.get("focus")).and_then(Value::as_f64).is_some_and(|f| f.abs() < 0.001);
        for (i, k) in ["startBinding", "endBinding"].into_iter().enumerate() {
            let Some(s) = t.ends[i].as_ref().and_then(|e| self.find(e)) else { continue };
            let at = if i == 0 { 0 } else { n - 1 };
            if !straight(k) {
                // Somebody chose the very place: it goes along.
                if let Some(d) = d.filter(|_| moved.contains(&s.id)) {
                    v[at] = (v[at].0 + d.0, v[at].1 + d.1);
                }
                continue;
            }
            let other = t.ends[1 - i].as_ref().filter(|_| n == 2).and_then(|e| self.find(e)).map(|o| o.center());
            let to = other.unwrap_or(v[if i == 0 { 1 } else { n - 2 }]);
            v[at] = s.edge(to);
        }
        if t.raw.get("elbowed").and_then(Value::as_bool) == Some(true) && n > 2 {
            // Around corners again, in the simplest way.
            let (a, b) = (v[0], v[n - 1]);
            v = if (b.0 - a.0).abs() > (b.1 - a.1).abs() { vec![a, ((a.0 + b.0) / 2.0, a.1), ((a.0 + b.0) / 2.0, b.1), b] } else { vec![a, (a.0, (a.1 + b.1) / 2.0), (b.0, (a.1 + b.1) / 2.0), b] };
        }
        if v != t.points {
            self.change(&[id.to_string()], |t| t.points = v.clone());
        }
    }
    /// An end of an arrow holds on to that now, or to nothing.
    pub fn attach(&mut self, id: &str, end: usize, to: Option<String>) {
        let Some(t) = self.find(id) else { return };
        let old = t.ends[end].clone();
        if old == to {
            return self.route(id, &[], None);
        }
        let other = t.ends[1 - end].clone();
        self.change(&[id.to_string()], |t| t.ends[end] = to.clone());
        if let Some(o) = old.filter(|o| Some(o) != other.as_ref()) {
            self.bind(&o, id, "arrow", false);
        }
        if let Some(n) = &to {
            self.bind(n, id, "arrow", true);
        }
        self.route(id, &[], None);
    }
    /// A thing knows what holds on to it.
    fn bind(&mut self, to: &str, id: &str, kind: &str, on: bool) {
        self.change(&[to.to_string()], |t| {
            let mut v: Vec<Value> = t.raw.get("boundElements").and_then(Value::as_array).cloned().unwrap_or_default();
            v.retain(|b| b.get("id").and_then(Value::as_str) != Some(id));
            if on {
                v.push(json!({ "id": id, "type": kind }));
            }
            t.raw.insert("boundElements".into(), Value::Array(v));
        });
    }
    pub fn add(&mut self, t: Thing) -> String {
        let id = t.id.clone();
        let within = t.within.clone();
        self.things.push(Rc::new(t));
        if let Some(w) = within {
            self.bind(&w, &id, "text", true);
        }
        self.turn += 1;
        id
    }
    pub fn remove(&mut self, ids: &[String]) {
        let all = self.with_labels(ids);
        for a in self.held(&all).into_iter().filter(|a| !all.contains(a)) {
            self.change(&[a], |t| t.ends.iter_mut().for_each(|e| *e = e.take().filter(|e| !all.contains(e))));
        }
        let mut loose: Vec<(String, String)> = vec![];
        for t in self.seen().filter(|t| all.contains(&t.id)) {
            loose.extend(t.ends.iter().flatten().chain(&t.within).filter(|e| !all.contains(e)).map(|e| (e.clone(), t.id.clone())));
        }
        for (of, id) in loose {
            self.bind(&of, &id, "", false);
        }
        self.things.retain(|t| !all.contains(&t.id));
        self.turn += 1;
    }
    /// What was in `from` is in `to` now, everything in proportion. What is written in something keeps its size.
    pub fn stretch(&mut self, ids: &[String], from: Rect, to: Rect) {
        let (kx, ky) = (to.w / from.w.max(0.01), to.h / from.h.max(0.01));
        let go = |p: At| (to.x + (p.0 - from.x) * kx, to.y + (p.1 - from.y) * ky);
        self.change(ids, |t| {
            let (a, b) = (go((t.r.x, t.r.y)), go((t.r.right(), t.r.bottom())));
            t.r = span(a, b);
            t.points.iter_mut().for_each(|p| *p = go(*p));
            if t.kind == Kind::Text {
                t.size = (t.size * ky.abs().max(0.01)).clamp(4.0, 800.0);
            }
        });
        let held: Vec<String> = ids.to_vec();
        for id in ids {
            self.center_label(id);
        }
        self.follow(&held, None);
    }
    /// What is written there now: as it was typed, as it is broken into lines, and how large that is.
    pub fn set_text(&mut self, id: &str, full: &str, text: &str, (w, h): At) {
        self.change(&[id.to_string()], |t| {
            (t.full, t.text) = (full.into(), text.into());
            let free = t.r.w - w;
            let x = match t.align {
                _ if t.narrow => 0.0,
                0 => free / 2.0,
                1 => free,
                _ => 0.0,
            };
            t.r = if t.within.is_some() { rect(t.r.cx() - w / 2.0, t.r.cy() - h / 2.0, w, h) } else { rect(t.r.x + x, t.r.y, if t.narrow { t.r.w } else { w }, h) };
        });
        if let Some(w) = self.find(id).and_then(|t| t.within.clone()) {
            self.center_label(&w);
        }
    }
    /// How wide the lines written in something can be.
    pub fn room(&self, id: &str) -> f32 {
        let Some(t) = self.find(id) else { return 100.0 };
        let k = match t.kind {
            Kind::Diamond => 0.5,
            Kind::Oval => std::f32::consts::FRAC_1_SQRT_2,
            _ => 1.0,
        };
        (t.r.w * k - 10.0).max(20.0)
    }
    /// And how high all of them together, without the shape growing.
    pub fn height(&self, id: &str) -> f32 {
        let Some(t) = self.find(id) else { return 0.0 };
        self.room(id) / (t.r.w - 10.0).max(20.0) * t.r.h - 10.0
    }
    /// Writing in something stands in its middle.
    pub fn center_label(&mut self, id: &str) {
        let (Some(c), Some(l)) = (self.find(id).map(|t| (t.center(), t.angle)), self.label(id).map(|l| l.id.clone())) else { return };
        self.change(&[l], |t| (t.r, t.angle) = (rect(c.0 .0 - t.r.w / 2.0, c.0 .1 - t.r.h / 2.0, t.r.w, t.r.h), c.1));
    }
    /// To the very top, or to the very bottom.
    pub fn raise(&mut self, ids: &[String], up: bool) {
        let all = self.with_labels(ids);
        let (mut mine, rest): (State, State) = self.things.drain(..).partition(|t| all.contains(&t.id));
        // Where they are in the list of whoever else opens it is worked out anew there.
        mine.iter_mut().for_each(|t| _ = Rc::make_mut(t).raw.remove("index"));
        self.things = if up { rest.into_iter().chain(mine).collect() } else { mine.into_iter().chain(rest).collect() };
        self.turn += 1;
    }
    /// They are one from now on, or not any more.
    pub fn group(&mut self, ids: &[String], on: bool) {
        let all = self.with_labels(ids);
        let g = self.random.id();
        self.change(&all, |t| {
            if on {
                t.groups.push(g.clone());
            } else {
                t.groups.pop();
            }
        });
    }
    pub fn grouped(&self, ids: &[String]) -> bool {
        ids.len() > 1 && self.seen().filter(|t| ids.contains(&t.id)).all(|t| !t.groups.is_empty())
    }
    /// The same once more, `d` further on. Answers which they are.
    pub fn double(&mut self, ids: &[String], d: At) -> Vec<String> {
        let all = self.with_labels(ids);
        let v: Vec<Thing> = self.seen().filter(|t| all.contains(&t.id)).map(|t| (**t).clone()).collect();
        self.take_in(v, d)
    }
    /// New ones get names of their own, and hold on to each other as before.
    fn take_in(&mut self, v: Vec<Thing>, d: At) -> Vec<String> {
        let mut names: HashMap<String, String> = HashMap::new();
        for t in &v {
            names.insert(t.id.clone(), self.random.id());
            for g in &t.groups {
                names.entry(g.clone()).or_insert_with(|| self.random.id());
            }
        }
        let mut out = vec![];
        for mut t in v {
            t.id = names[&t.id].clone();
            t.raw.insert("id".into(), json!(t.id));
            t.raw.remove("index");
            t.raw.insert("frameId".into(), Value::Null);
            t.groups.iter_mut().for_each(|g| *g = names[g].clone());
            t.within = t.within.and_then(|w| names.get(&w).cloned());
            t.ends.iter_mut().for_each(|e| *e = e.take().and_then(|e| names.get(&e).cloned()));
            for k in ["startBinding", "endBinding"] {
                let new = t.raw.get(k).and_then(|b| b.get("elementId")).and_then(Value::as_str).and_then(|e| names.get(e)).cloned();
                match (t.raw.get_mut(k), new) {
                    (Some(Value::Object(b)), Some(n)) => _ = b.insert("elementId".into(), json!(n)),
                    (Some(b), None) => *b = Value::Null,
                    _ => {}
                }
            }
            if let Some(Value::Array(b)) = t.raw.get_mut("boundElements") {
                b.retain(|b| b.get("id").and_then(Value::as_str).is_some_and(|i| names.contains_key(i)));
                b.iter_mut().for_each(|b| {
                    let new = b.get("id").and_then(Value::as_str).and_then(|i| names.get(i)).cloned();
                    b["id"] = json!(new);
                });
            }
            t.r = t.r.offset(d.0, d.1);
            t.points.iter_mut().for_each(|p| *p = (p.0 + d.0, p.1 + d.1));
            t.seed = self.random.next() as u32 >> 1;
            t.raw.insert("seed".into(), json!(t.seed));
            t.store();
            if t.within.is_none() {
                out.push(t.id.clone());
            }
            self.things.push(Rc::new(t));
        }
        self.turn += 1;
        out
    }
    /// For the clipboard, in words that Excalidraw understands as well.
    pub fn copy(&self, ids: &[String]) -> String {
        let all = self.with_labels(ids);
        let v: Vec<&Rc<Thing>> = self.seen().filter(|t| all.contains(&t.id)).collect();
        let files: Map<String, Value> = v.iter().filter_map(|t| t.file.as_ref()).filter_map(|f| Some((f.clone(), self.files.get(f)?.clone()))).collect();
        json!({ "type": "excalidraw/clipboard", "elements": v.iter().map(|t| Value::Object(t.raw.clone())).collect::<Vec<_>>(), "files": files }).to_string()
    }
    /// Put down what was copied, with its middle there. Nothing: it is no part of a board.
    pub fn paste(&mut self, s: &str, at: At) -> Option<Vec<String>> {
        if !s.trim_start().starts_with('{') {
            return None;
        }
        let b = Board::read(s)?;
        let v: Vec<Thing> = b.seen().map(|t| (**t).clone()).collect();
        let r = b.around(&v.iter().map(|t| t.id.clone()).collect::<Vec<_>>())?;
        self.files.extend(b.files.clone());
        Some(self.take_in(v, (at.0 - r.cx(), at.1 - r.cy())))
    }
    /// A picture from elsewhere. `kind`: "image/png" and the like. The bytes come as Base64.
    pub fn picture(&mut self, kind: &str, base64: &str, r: Rect) -> String {
        let name = self.random.id();
        self.files.insert(name.clone(), json!({ "mimeType": kind, "id": name, "dataURL": format!("data:{kind};base64,{base64}"), "created": now(), "lastRetrieved": now() }));
        let mut t = Thing::new(Kind::Image, r, &Pen { ink: NONE.into(), rough: 0.0, round: false, ..Default::default() }, &mut self.random);
        t.file = Some(name);
        t.store();
        self.add(t)
    }
    /// The bytes of a picture, still as Base64, and what kind it is.
    pub fn bytes(&self, file: &str) -> Option<(&str, &str)> {
        let url = self.files.get(file)?.get("dataURL")?.as_str()?;
        let (head, b) = url.strip_prefix("data:")?.split_once(',')?;
        head.contains("base64").then(|| (head.split(';').next().unwrap_or(""), b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &str = include_str!("board.excalidraw");
    fn same(a: &str, b: &str) {
        assert_eq!(serde_json::from_str::<Value>(a).unwrap(), serde_json::from_str::<Value>(b).unwrap());
    }
    #[test]
    fn a_file_comes_back_as_it_was() {
        let b = Board::read(FILE).unwrap();
        assert!(b.things.len() >= 10);
        same(&b.write(), FILE);
        assert!(Board::read("{}").is_none() && Board::read("hello").is_none());
    }
    #[test]
    fn only_what_is_moved_changes() {
        let mut b = Board::read(FILE).unwrap();
        b.note();
        b.shift(&["box".into()], (100.0, 0.0));
        let (old, new): (Value, Value) = (serde_json::from_str(FILE).unwrap(), serde_json::from_str(&b.write()).unwrap());
        let mut changed = vec![];
        for (a, c) in old["elements"].as_array().unwrap().iter().zip(new["elements"].as_array().unwrap()) {
            if a != c {
                changed.push(a["id"].as_str().unwrap());
                // What nobody here knows is still there.
                assert_eq!(a["customData"], c["customData"]);
            }
        }
        assert_eq!(changed, ["box", "label", "arrow"]);
        let a = b.find("arrow").unwrap();
        // It still begins at the right side of the box, which is at 200 to 300 now.
        assert!((a.points[0].0 - 306.0).abs() < 1.0, "{:?}", a.points);
        b.undo();
        same(&b.write(), FILE);
        b.redo();
        assert_eq!(b.find("box").unwrap().r.x, 200.0);
    }
    #[test]
    fn an_arrow_holds_on() {
        let mut b = Board::default();
        let p = Pen::default();
        let mut one = |x: f32, y: f32| {
            let t = Thing::new(Kind::Box, rect(x, y, 100.0, 60.0), &p, &mut b.random);
            b.add(t)
        };
        let (l, r) = (one(0.0, 0.0), one(300.0, 0.0));
        let mut t = Thing::new(Kind::Arrow, Rect::default(), &p, &mut b.random);
        t.points = vec![(50.0, 30.0), (350.0, 30.0)];
        t.store();
        let a = b.add(t);
        b.attach(&a, 0, Some(l.clone()));
        b.attach(&a, 1, Some(r.clone()));
        assert_eq!(b.find(&a).unwrap().points, [(106.0, 30.0), (294.0, 30.0)]);
        b.shift(std::slice::from_ref(&r), (0.0, 300.0));
        let v = b.find(&a).unwrap().points.clone();
        assert!(v[1].1 > 290.0 && v[0].1 > 60.0, "{v:?}");
        // The copy of all three holds on to the copies.
        let new = b.double(&[l.clone(), r.clone(), a.clone()], (1000.0, 0.0));
        let c = b.find(new.last().unwrap()).unwrap().clone();
        assert_eq!(c.ends[0].as_ref(), Some(&new[0]));
        b.remove(&[r]);
        assert_eq!(b.find(&a).unwrap().ends, [Some(l), None]);
        same(&Board::read(&b.write()).unwrap().write(), &b.write());
    }
    #[test]
    fn copied_and_put_down_elsewhere() {
        let b = Board::read(FILE).unwrap();
        let s = b.copy(&["box".into(), "picture".into()]);
        let mut n = Board::default();
        let ids = n.paste(&s, (0.0, 0.0)).unwrap();
        assert_eq!((ids.len(), n.things.len(), n.files.len()), (2, 3, 1));
        assert!(n.label(&ids[0]).is_some() && n.find("box").is_none());
        assert!(n.paste("just words", (0.0, 0.0)).is_none());
        assert_eq!(n.bytes(n.files.keys().next().unwrap()).unwrap().0, "image/png");
    }
    #[test]
    fn what_is_under_the_pointer() {
        let b = Board::read(FILE).unwrap();
        // Inside a box that has writing in it, on the line of an empty one, but not inside that.
        assert_eq!(b.hit((150.0, 130.0), 4.0).as_deref(), Some("box"));
        assert_eq!(b.hit((100.0, 400.0), 4.0).as_deref(), Some("oval"));
        assert_eq!(b.hit((200.0, 440.0), 4.0), None);
        assert_eq!(b.within(rect(80.0, 80.0, 150.0, 120.0)), ["box"]);
        let r = b.around(&["box".into()]).unwrap();
        assert_eq!(r, rect(100.0, 100.0, 100.0, 60.0));
    }
    #[test]
    fn drawn_by_hand_the_same_every_time() {
        let b = Board::read(FILE).unwrap();
        for t in b.seen() {
            assert_eq!(t.strokes(), t.strokes());
            let r = t.bounds().inset(-4.0, -4.0);
            if !matches!(t.kind, Kind::Text | Kind::Image | Kind::Frame) && t.angle == 0.0 {
                assert!(t.strokes().iter().flatten().all(|p| r.contains(p.0, p.1)), "{}", t.id);
            }
        }
        let lines = b.find("oval").unwrap().hatch();
        assert!(lines.is_empty());
        let lines = b.find("diamond").unwrap().hatch();
        assert!(lines.len() > 5);
    }
    #[test]
    fn a_rough_drawing_is_understood() {
        // Along these corners, with a hand that is not steady, and not quite to the end.
        let along = |q: &[At], shake: f32| -> Vec<At> {
            let mut n = Random::default();
            let mut v = vec![];
            for w in q.windows(2) {
                for i in 0..20 {
                    let k = i as f32 / 20.0;
                    v.push((w[0].0 + (w[1].0 - w[0].0) * k + (n.part() - 0.5) * shake, w[0].1 + (w[1].1 - w[0].1) * k + (n.part() - 0.5) * shake));
                }
            }
            v
        };
        let kind = |v: &[At]| meant(v).map(|m| m.0);
        assert_eq!(kind(&along(&[(0.0, 0.0), (200.0, 6.0), (196.0, 120.0), (4.0, 118.0), (0.0, 0.0)], 6.0)), Some(Kind::Box));
        assert_eq!(kind(&along(&[(100.0, 0.0), (200.0, 60.0), (100.0, 120.0), (0.0, 60.0), (100.0, 0.0)], 6.0)), Some(Kind::Diamond));
        let round: Vec<At> = (0..60).map(|i| i as f32 / 60.0 * 6.1).map(|a| (a.cos() * 100.0 + (a * 7.0).sin() * 3.0, a.sin() * 60.0)).collect();
        assert_eq!(kind(&round), Some(Kind::Oval));
        let (k, p) = meant(&along(&[(0.0, 0.0), (200.0, 6.0)], 3.0)).unwrap();
        assert!(k == Kind::Line && p[0].1 == p[1].1);
        // A word, a wave and an angle stay what they are.
        let wave: Vec<At> = (0..80).map(|i| i as f32).map(|i| (i * 3.0, (i * 0.4).sin() * 20.0)).collect();
        assert_eq!(kind(&wave), None);
        assert_eq!(kind(&along(&[(0.0, 0.0), (100.0, 100.0), (200.0, 0.0)], 3.0)), None);
        assert_eq!(kind(&along(&[(0.0, 0.0), (100.0, 80.0), (100.0, 0.0), (0.0, 80.0), (0.0, 0.0)], 3.0)), None);
        assert_eq!(kind(&[(0.0, 0.0); 9]), None);
    }
    #[test]
    fn links_lead_to_pages_and_own_files_only() {
        let p = r"C:\Users\Ola\Zażółć 100% #1.pdf";
        assert_eq!(goal(&link_to(p)), Some(Goal::Place(p.into())));
        assert_eq!(goal("https://example.com/a"), Some(Goal::Web("https://example.com/a".into())));
        for l in ["file://server/share/a.exe", "file:////server/share/a", "file:///C:/a.txt:hidden", "javascript:alert(1)", "ms-settings:", "C:\\a.txt", "file:///%", "file:///%zz", "search-ms:x", ""]
        {
            assert_eq!(goal(l), None, "{l}");
        }
        assert_eq!(called("https://www.example.com/plan/?a=1#b"), "example.com/plan");
        let mut b = Board::default();
        let mut t = Thing::new(Kind::Box, rect(0.0, 0.0, 10.0, 10.0), &Pen::default(), &mut b.random);
        t.link = Some("https://example.com".into());
        let id = b.add(t);
        b.change(&[id], |_| {});
        assert_eq!(Board::read(&b.write()).unwrap().seen().next().unwrap().link.as_deref(), Some("https://example.com"));
    }
    #[test]
    fn five_thousand_are_quick() {
        let mut b = Board::default();
        let p = Pen::default();
        for i in 0..5000 {
            let t = Thing::new(Kind::Box, rect((i % 100) as f32 * 150.0, (i / 100) as f32 * 120.0, 100.0, 60.0), &p, &mut b.random);
            b.add(t);
        }
        let id = b.things[2500].id.clone();
        let since = std::time::Instant::now();
        for _ in 0..50 {
            b.note();
            b.shift(std::slice::from_ref(&id), (1.0, 0.0));
            b.hit((400.0, 300.0), 4.0);
        }
        let each = since.elapsed() / 50;
        // This is the slow way of building it; what people get is ten times as quick.
        assert!(each.as_millis() < 60, "{each:?}");
        let all = b.all();
        let since = std::time::Instant::now();
        b.shift(&all, (5.0, 5.0));
        assert!(since.elapsed().as_millis() < 2500, "{:?}", since.elapsed());
    }
}

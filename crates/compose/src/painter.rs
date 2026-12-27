//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use rancor_shapes::color::Color;
use rancor_shapes::{rect, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

const ICONS: &str = "Segoe Fluent Icons";
/// As a weight: in colour, also those that are plain letters in other typefaces.
pub const EMOJI: u16 = 1;
const MONO: PCWSTR = w!("Cascadia Mono");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

/// How some of the bytes of a text differ from the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub at: std::ops::Range<usize>,
    pub weight: Option<u16>,
    pub italic: bool,
    pub gone: bool,
    /// The typeface of programmers.
    pub mono: bool,
    pub size: Option<f32>,
    pub color: Option<Color>,
    /// A round field behind it.
    pub field: Option<Color>,
}

/// Text over several lines, `w` wide.
pub struct Block<'a> {
    pub text: &'a str,
    pub size: f32,
    pub weight: u16,
    pub w: f32,
    pub runs: &'a [Run],
    /// How far the lines are from each other; 1 is usual.
    pub lead: f32,
}
/// Where everything in it is. Places in the text are counted in characters.
pub struct Laid<'a> {
    text: std::borrow::Cow<'a, str>,
    on: IDWriteTextLayout,
    runs: &'a [Run],
    at: Vec<DWRITE_TEXT_RANGE>,
}
impl Laid<'_> {
    fn half(&self, at: usize) -> u32 {
        self.text.chars().take(at).map(|c| c.len_utf16() as u32).sum()
    }
    pub fn height(&self) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { self.on.GetMetrics(&mut m) };
        m.height
    }
    pub fn size(&self) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { self.on.GetMetrics(&mut m) };
        (m.widthIncludingTrailingWhitespace, m.height)
    }
    /// The text with an end of line wherever a line ends here.
    pub fn broken(&self) -> String {
        let mut m = vec![DWRITE_LINE_METRICS::default(); 16];
        let mut n = 0;
        unsafe {
            if self.on.GetLineMetrics(Some(&mut m), &mut n).is_err() {
                m.resize(n as usize, Default::default());
                let _ = self.on.GetLineMetrics(Some(&mut m), &mut n);
            }
        }
        let (mut out, mut all) = (String::new(), self.text.chars());
        for (i, m) in m.iter().take(n as usize).enumerate() {
            let (mut left, mut line) = (m.length as usize, String::new());
            while left > 0 {
                let Some(c) = all.next() else { break };
                left = left.saturating_sub(c.len_utf16());
                line.push(c);
            }
            if i > 0 {
                out.push('\n');
            }
            out.push_str(if m.newlineLength > 0 {
                line.trim_end_matches(['\n', '\r'])
            } else if i + 1 < n as usize {
                line.trim_end()
            } else {
                &line
            });
        }
        out
    }
    /// The place before this character, as high as its line.
    pub fn caret(&self, at: usize) -> Rect {
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { self.on.HitTestTextPosition(self.half(at), false, &mut x, &mut y, &mut m) };
        rect(x, m.top, 0.0, m.height)
    }
    /// What to colour when these are selected. The end of a line shows as a little more.
    pub fn marks(&self, from: usize, to: usize) -> Vec<Rect> {
        let (a, b) = (self.half(from), self.half(to));
        let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
        let mut n = 0;
        unsafe {
            if self.on.HitTestTextRange(a, b - a, 0.0, 0.0, Some(&mut m), &mut n).is_err() && n > 8 {
                m.resize(n as usize, Default::default());
                let _ = self.on.HitTestTextRange(a, b - a, 0.0, 0.0, Some(&mut m), &mut n);
            }
        }
        m.iter().take(n as usize).map(|m| rect(m.left, m.top, m.width.max(5.0), m.height)).collect()
    }
    /// Which character is nearest to a point.
    pub fn near(&self, x: f32, y: f32) -> usize {
        let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        if unsafe { self.on.HitTestPoint(x, y, &mut trail, &mut inside, &mut m) }.is_err() {
            return 0;
        }
        let to = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
        let mut n = 0;
        let at = self
            .text
            .chars()
            .take_while(|c| {
                n += c.len_utf16();
                n <= to
            })
            .count();
        // Beyond the end of a line is not the beginning of the next one.
        if at > 0 && self.caret(at).y > m.top + m.height * 0.5 {
            at - 1
        } else {
            at
        }
    }
}

type Key = (u32, u16, Align, bool, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    family: RefCell<(HSTRING, HSTRING)>,
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
}

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16), (f32, f32)>;

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                dwrite,
                tabular,
                widths: Default::default(),
                formats: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
            })
        }
    }
    /// Empty name: the system's own typeface.
    pub fn set_family(&self, name: &str) {
        let sys = name.is_empty() || !self.has_family(name);
        *self.family.borrow_mut() = if sys { ("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into()) } else { (name.into(), name.into()) };
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
    }
    pub fn family(&self) -> String {
        self.family.borrow().0.to_string()
    }
    pub fn has_family(&self, name: &str) -> bool {
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    pub(crate) fn fonts(&self) -> Result<IDWriteFontCollection> {
        unsafe {
            let mut c = None;
            self.dwrite.GetSystemFontCollection(&mut c, false)?;
            c.ok_or_else(Error::empty)
        }
    }
    /// The names of all typefaces whose letters are equally wide.
    pub fn even_families(&self) -> Vec<String> {
        let mut v = vec![];
        let Ok(all) = self.fonts() else { return v };
        unsafe {
            for i in 0..all.GetFontFamilyCount() {
                let name = || -> Result<Option<String>> {
                    let f = all.GetFontFamily(i)?;
                    let one: IDWriteFont1 = f.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?.cast()?;
                    if !one.IsMonospacedFont().as_bool() || one.IsSymbolFont().as_bool() || !one.HasCharacter('a' as u32)?.as_bool() {
                        return Ok(None);
                    }
                    let n = f.GetFamilyNames()?;
                    let mut s = vec![0u16; n.GetStringLength(0)? as usize + 1];
                    n.GetString(0, &mut s)?;
                    s.pop();
                    Ok(Some(String::from_utf16_lossy(&s)))
                };
                v.extend(name().ok().flatten());
            }
        }
        v.sort();
        v
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap, icon);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let name = if icon {
                HSTRING::from(ICONS)
            } else if weight == EMOJI {
                HSTRING::from("Segoe UI Emoji")
            } else if size >= 18.0 {
                fam.1.clone()
            } else {
                fam.0.clone()
            };
            let weight = if weight == EMOJI { 400 } else { weight as i32 };
            let f = self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), false)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight);
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
    /// Text whose parts differ, broken into lines of `w` or left on one.
    fn rich(&self, text: &str, size: f32, weight: u16, w: Option<f32>, runs: &[Run]) -> Result<(IDWriteTextLayout, Vec<DWRITE_TEXT_RANGE>)> {
        let l = self.layout(text, size, weight, w)?;
        // From bytes to the halves of characters that Windows counts in.
        let (mut byte, mut half) = (0, 0u32);
        let mut to = |b: usize| {
            if b < byte {
                (byte, half) = (0, 0);
            }
            half += text.get(byte..b).map_or(0, |t| t.encode_utf16().count() as u32);
            byte = b;
            half
        };
        let mut at = vec![];
        for r in runs {
            let from = to(r.at.start);
            let g = DWRITE_TEXT_RANGE { startPosition: from, length: to(r.at.end) - from };
            at.push(g);
            unsafe {
                if let Some(w) = r.weight {
                    l.SetFontWeight(DWRITE_FONT_WEIGHT(w as i32), g)?;
                }
                if r.italic {
                    l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, g)?;
                }
                if r.gone {
                    l.SetStrikethrough(true, g)?;
                }
                if let Some(s) = r.size {
                    l.SetFontSize(s, g)?;
                }
                if r.mono {
                    l.SetFontFamilyName(MONO, g)?;
                    l.SetFontSize(size * 0.93, g)?;
                }
            }
        }
        Ok((l, at))
    }
    pub fn rich_size(&self, text: &str, size: f32, weight: u16, w: Option<f32>, runs: &[Run]) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.rich(text, size, weight, w, runs).and_then(|l| unsafe { l.0.GetMetrics(&mut m) }) {
            Ok(()) => (m.widthIncludingTrailingWhitespace, m.height),
            Err(_) => (0.0, 0.0),
        }
    }
    pub fn lay<'a>(&self, b: &Block<'a>) -> Option<Laid<'a>> {
        let (on, at) = self.rich(b.text, b.size, b.weight, Some(b.w), b.runs).ok()?;
        if b.lead != 1.0 {
            let more = DWRITE_LINE_SPACING { method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL, height: b.lead, baseline: (b.lead + 1.0) / 2.0, ..Default::default() };
            let _ = on.cast::<IDWriteTextLayout3>().and_then(|l| unsafe { l.SetLineSpacing(&more) });
        }
        Some(Laid { text: b.text.into(), on, runs: b.runs, at })
    }
    /// Text of one typeface with lines that are `lead` apart, wherever their letters reach to. It keeps the text itself.
    pub fn page(&self, text: &str, family: &str, size: f32, lead: f32, w: Option<f32>, align: Align) -> Option<Laid<'static>> {
        unsafe {
            let size = size.clamp(1.0, 2000.0);
            // Letters written by hand are very thin by nature.
            let weight = if family == "Ink Free" { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let f = self.dwrite.CreateTextFormat(&HSTRING::from(family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("")).ok()?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })
            .ok()?;
            f.SetWordWrapping(if w.is_some() { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK } else { DWRITE_WORD_WRAPPING_NO_WRAP }).ok()?;
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lead, lead / 2.0 + size * 0.33).ok()?;
            let utf: Vec<u16> = text.encode_utf16().collect();
            let on = self.dwrite.CreateTextLayout(&utf, &f, w.unwrap_or(1.0), 1.0).ok()?;
            if w.is_none() {
                // The lines stand to each other as they should only within the width of the longest.
                let mut m = DWRITE_TEXT_METRICS::default();
                on.GetMetrics(&mut m).ok()?;
                on.SetMaxWidth(m.widthIncludingTrailingWhitespace.max(1.0)).ok()?;
            }
            Some(Laid { text: text.to_string().into(), on, runs: &[], at: vec![] })
        }
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            if l.HitTestPoint(x, 1.0, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<Option<(u64, ID2D1Bitmap1)>>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(None) })
    }
    /// Let go of the copy made for painting; the next painting makes a new one.
    pub fn rest(&self) {
        self.gpu.replace(None);
    }
}

/// Something that was written, for those who have it read to them.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub r: Rect,
    pub text: String,
    /// It is large and bold, so it stands above what comes next.
    pub head: bool,
}
/// A sign of the icon font: it says something only to those who see it.
pub fn is_sign(c: char) -> bool {
    ('\u{E000}'..='\u{F8FF}').contains(&c)
}
thread_local! {
    static EAR: RefCell<Option<Vec<Heard>>> = const { RefCell::new(None) };
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

/// Lines that are kept, to be painted again and again.
pub struct Trace(ID2D1PathGeometry1);
impl Trace {
    /// `soft`: smooth through the points instead of straight from one to the next.
    pub fn new(gfx: &Gfx, lines: &[Vec<(f32, f32)>], closed: bool, soft: bool) -> Option<Trace> {
        unsafe {
            let g = gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            s.SetFillMode(D2D1_FILL_MODE_WINDING);
            for l in lines.iter().filter(|l| !l.is_empty()) {
                s.BeginFigure(v2(l[0].0, l[0].1), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                if soft && l.len() > 2 {
                    for w in l[1..].windows(2) {
                        let to = v2((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
                        s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(w[0].0, w[0].1), point2: to });
                    }
                    s.AddLine(v2(l[l.len() - 1].0, l[l.len() - 1].1));
                } else {
                    // A single point is a dot.
                    let rest: Vec<Vector2> = if l.len() == 1 { vec![v2(l[0].0 + 0.01, l[0].1)] } else { l[1..].iter().map(|p| v2(p.0, p.1)).collect() };
                    s.AddLines(&rest);
                }
                s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            }
            s.Close().ok()?;
            Some(Trace(g))
        }
    }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![] }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// The nearest corner of a whole pixel.
    pub fn whole(&self, x: f32, y: f32) -> (f32, f32) {
        let one = |v: f32, base: f32| ((v * self.scale + base).round() - base) / self.scale;
        (one(x, self.base.M31), one(y, self.base.M32))
    }
    /// The part of the area that can be seen.
    pub fn seen(&self) -> Rect {
        self.seen
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    /// Letters of a face by their numbers, standing on the line at `at`.
    pub(crate) fn glyphs(&self, face: &IDWriteFontFace, size: f32, ids: &[u16], wide: &[f32], at: (f32, f32), col: Color) {
        let Some(b) = self.brush(col).filter(|_| !ids.is_empty()) else { return };
        let run = DWRITE_GLYPH_RUN {
            fontFace: std::mem::ManuallyDrop::new(Some(face.clone())),
            fontEmSize: size,
            glyphCount: ids.len() as u32,
            glyphIndices: ids.as_ptr(),
            glyphAdvances: wide.as_ptr(),
            ..Default::default()
        };
        unsafe {
            self.dc.cast::<ID2D1RenderTarget>().unwrap().DrawGlyphRun(v2(at.0, at.1), &run, &b, DWRITE_MEASURING_MODE_NATURAL);
            drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    /// An outline lit from the upper left, or from straight above.
    pub fn stroke_gradient(&self, a: Rect, radius: f32, width: f32, stops: &[(f32, Color)], slanted: bool) {
        let a = a.inset(width / 2.0, width / 2.0);
        if a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.gradient(stops, (a.x, a.y), (if slanted { a.right() } else { a.x }, a.bottom())) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    /// A straight line with round ends.
    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawLine(v2(from.0, from.1), v2(to.0, to.1), &b, width, &self.gfx.shared.round) }
        }
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    /// The outline of an ellipse, the line inside the box.
    pub fn oval(&self, a: Rect, width: f32, col: Color) {
        let a = a.inset(width / 2.0, width / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(a.cx(), a.cy()), radiusX: (a.w / 2.0).max(0.0), radiusY: (a.h / 2.0).max(0.0) }, &b, width, None) }
        }
    }
    /// A line drawn by hand: smooth through all of these points.
    pub fn pen(&self, points: &[(f32, f32)], width: f32, col: Color) {
        match points {
            [] => return,
            [(x, y)] => return self.circle(*x, *y, width / 2.0, col),
            _ => {}
        }
        let mid = |a: (f32, f32), b: (f32, f32)| v2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let g = self.path(|s| unsafe {
            let last = points[points.len() - 1];
            s.BeginFigure(v2(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            for w in points.windows(2).skip(1) {
                s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(w[0].0, w[0].1), point2: mid(w[0], w[1]) });
            }
            s.AddLine(v2(last.0, last.1));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// Lines that were made before, all in one go: where they cross, they are not darker.
    pub fn trace(&self, t: &Trace, width: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawGeometry(&t.0, &b, width, &self.gfx.shared.round) }
        }
    }
    /// What such lines enclose.
    pub fn inside(&self, t: &Trace, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillGeometry(&t.0, &b, None) }
        }
    }
    /// A part of an image, given as shares of it, in just this place.
    pub fn image_part(&self, b: &Bitmap, a: Rect, part: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let (w, h) = (b.w as f32, b.h as f32);
        let from = r(rect(part.x * w, part.y * h, part.w * w, part.h * h));
        unsafe { self.dc.DrawBitmap(&img, Some(&r(a)), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&from), None) }
    }
    /// A shape with straight sides and round corners, `radius` before and after each of them. Filled from the top down, and
    /// with an outline if `edge` has a width.
    pub fn shape(&self, corners: &[(f32, f32)], radius: f32, stops: &[(f32, Color)], edge: (f32, Color)) {
        let n = corners.len();
        if n < 3 {
            return;
        }
        let near = |i: usize, to: usize| {
            let (a, b) = (corners[i % n], corners[to % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(0.01);
            let k = radius.min(len / 2.0) / len;
            v2(a.0 + dx * k, a.1 + dy * k)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(near(0, 1), D2D1_FIGURE_BEGIN_FILLED);
            for i in 1..=n {
                s.AddLine(near(i, i + n - 1));
                s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(corners[i % n].0, corners[i % n].1), point2: near(i, i + 1) });
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        let Some(g) = g else { return };
        let ys = || corners.iter().map(|c| c.1);
        let (top, low) = (ys().fold(f32::MAX, f32::min), ys().fold(f32::MIN, f32::max));
        if let Some(b) = self.gradient(stops, (0.0, top), (0.0, low)) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
        if let Some(b) = self.brush(edge.1).filter(|_| edge.0 > 0.0) {
            unsafe { self.dc.DrawGeometry(&g, &b, edge.0, None) }
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// Paint, and note everything that is written, also what is out of sight. The places are as this painter counts them.
    pub fn hear(&mut self, on: bool, draw: impl FnOnce(&mut Painter)) -> Vec<Heard> {
        if !on {
            draw(self);
            return vec![];
        }
        let was = EAR.replace(Some(vec![]));
        draw(self);
        let mut v = EAR.replace(was).unwrap_or_default();
        let (x, y) = (self.base.M31 / self.scale, self.base.M32 / self.scale);
        v.iter_mut().for_each(|h| h.r = h.r.offset(-x, -y));
        v
    }
    fn note(&self, s: &str, r: Rect, size: f32, weight: u16) {
        EAR.with_borrow_mut(|e| {
            let Some(v) = e else { return };
            let text = s.trim();
            if text.chars().any(|c| c.is_alphanumeric() || is_sign(c)) {
                v.push(Heard { r: r.offset(self.base.M31 / self.scale, self.base.M32 / self.scale), text: text.into(), head: size >= 16.0 && weight >= 600 });
            }
        });
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        self.note(s, a, t.size, t.weight);
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, false) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    /// Text whose parts differ, from the top left corner of `a`; `wrap` of the style counts.
    pub fn rich(&self, s: &str, a: Rect, t: TextStyle, runs: &[Run]) {
        self.note(s, a, t.size, t.weight);
        if s.is_empty() || !self.sees(a) {
            return;
        }
        let (Some(b), Ok((l, at))) = (self.brush(t.color), self.gfx.shared.rich(s, t.size, t.weight, t.wrap.then_some(a.w), runs)) else { return };
        unsafe {
            if !t.wrap {
                let _ = l.SetMaxHeight(a.h);
            }
            for (r, g) in runs.iter().zip(at) {
                if let Some(b) = r.color.and_then(|c| self.brush(c)) {
                    let _ = l.SetDrawingEffect(&b, g);
                }
                if let Some(f) = r.field {
                    let mut m = [DWRITE_HIT_TEST_METRICS::default(); 16];
                    let mut n = 0;
                    if l.HitTestTextRange(g.startPosition, g.length, a.x, a.y, Some(&mut m), &mut n).is_ok() {
                        for m in &m[..n as usize] {
                            self.fill(rect(m.left - 3.0, m.top + 1.0, m.width + 6.0, m.height - 1.0), 4.0, f);
                        }
                    }
                }
            }
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
    /// Text that knows where everything in it is.
    pub fn laid(&self, l: &Laid, x: f32, y: f32, col: Color) {
        let Some(b) = self.brush(col) else { return };
        unsafe {
            for (r, g) in l.runs.iter().zip(&l.at) {
                if let Some(b) = r.color.and_then(|c| self.brush(c)) {
                    let _ = l.on.SetDrawingEffect(&b, *g);
                }
            }
            self.dc.DrawTextLayout(v2(x, y), &l.on, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
    /// A drawing in SVG, as big as `a`.
    pub fn svg(&self, bytes: &[u8], a: Rect) -> Result<()> {
        unsafe {
            let dc: ID2D1DeviceContext5 = self.dc.cast()?;
            let s = windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes)).ok_or(Error::empty())?;
            let d = dc.CreateSvgDocument(&s, D2D_SIZE_F { width: a.w, height: a.h })?;
            // It knows only the corner of the paper.
            let mut here = Matrix3x2::default();
            dc.GetTransform(&mut here);
            dc.SetTransform(&(Matrix3x2::translation(a.x, a.y) * here));
            dc.DrawSvgDocument(&d);
            dc.SetTransform(&here);
            Ok(())
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// A glyph from the system icon font, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        self.note(glyph.encode_utf8(&mut [0; 4]), a, 0.0, 0);
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, true) else { return };
            let mut buf = [0u16; 2];
            let grow = a.inset(-size, -size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.generation();
        if let Some((g, x)) = b.gpu.borrow().as_ref() {
            if *g == gen {
                return Some(x.clone());
            }
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra.as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        *b.gpu.borrow_mut() = Some((gen, made.clone()));
        Some(made)
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let to = r(a.center(b.w as f32 * k, b.h as f32 * k));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// What can be seen of the area.
    pub fn view(&self) -> Rect {
        self.seen
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        let base = Matrix3x2 { M31: self.base.M31 + r.x * self.scale, M32: self.base.M32 + r.y * self.scale, ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, self.scale, (r.w, r.h));
        // Things may stick out of `r`, so only the outer limits count.
        p.seen = self.seen.offset(-r.x, -r.y);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    /// Draw as if the paper had been turned clockwise around this point.
    pub fn turned(&self, angle: f32, (x, y): (f32, f32), draw: impl FnOnce(&Painter)) {
        let (s, c) = angle.sin_cos();
        let turn = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: x - x * c + y * s, M32: y - x * s - y * c };
        unsafe { self.dc.SetTransform(&(turn * self.base)) }
        draw(self);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub(crate) fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        let b = Bitmap { w, h, bgra: bgra.to_vec(), gpu: RefCell::new(None) };
        if let Some(img) = self.upload(&b) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}

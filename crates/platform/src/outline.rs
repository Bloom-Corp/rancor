//! Writing as lines and curves: what is put on the page of a document looks the same everywhere, in every script, without
//! a font having to go along.
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::DirectWrite::*;

/// A step of a line. Places from the upper left corner, downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Go(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Close,
}
type Path = Rc<RefCell<Vec<Step>>>;

#[implement(ID2D1SimplifiedGeometrySink)]
struct Pen {
    path: Path,
    at: (f32, f32),
}
impl ID2D1SimplifiedGeometrySink_Impl for Pen_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, p: &windows_numerics::Vector2, _: D2D1_FIGURE_BEGIN) {
        self.path.borrow_mut().push(Step::Go(p.X + self.at.0, p.Y + self.at.1));
    }
    fn AddLines(&self, p: *const windows_numerics::Vector2, n: u32) {
        let v = unsafe { std::slice::from_raw_parts(p, n as usize) };
        self.path.borrow_mut().extend(v.iter().map(|p| Step::Line(p.X + self.at.0, p.Y + self.at.1)));
    }
    fn AddBeziers(&self, p: *const D2D1_BEZIER_SEGMENT, n: u32) {
        let v = unsafe { std::slice::from_raw_parts(p, n as usize) };
        let (x, y) = self.at;
        self.path.borrow_mut().extend(v.iter().map(|b| Step::Curve([b.point1.X + x, b.point1.Y + y, b.point2.X + x, b.point2.Y + y, b.point3.X + x, b.point3.Y + y])));
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        self.path.borrow_mut().push(Step::Close);
    }
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}
/// Gets the letters of a text in their places.
#[implement(IDWriteTextRenderer)]
struct Hand(Path);
impl IDWritePixelSnapping_Impl for Hand_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, t: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe { *t = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}
impl IDWriteTextRenderer_Impl for Hand_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const core::ffi::c_void,
        x: f32,
        y: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            let r = &*run;
            let Some(face) = r.fontFace.as_ref() else { return Ok(()) };
            let pen: ID2D1SimplifiedGeometrySink = Pen { path: self.0.clone(), at: (x, y) }.into();
            let some = |p: *const f32| (!p.is_null()).then_some(p);
            let off = (!r.glyphOffsets.is_null()).then_some(r.glyphOffsets);
            face.GetGlyphRunOutline(r.fontEmSize, r.glyphIndices, some(r.glyphAdvances), off, r.glyphCount, r.isSideways.as_bool(), r.bidiLevel % 2 == 1, &pen)
        }
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}

/// A text as lines, and how wide and high it is. `wide`: it goes on in the next line there.
pub fn text(t: &str, font: &str, size: f32, wide: Option<f32>) -> Result<(Vec<Step>, (f32, f32))> {
    unsafe {
        let w: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let f = w.CreateTextFormat(&HSTRING::from(font), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        let utf: Vec<u16> = t.encode_utf16().collect();
        let l = w.CreateTextLayout(&utf, &f, wide.unwrap_or(1e5), 1e5)?;
        let path: Path = Default::default();
        let hand: IDWriteTextRenderer = Hand(path.clone()).into();
        l.Draw(None, &hand, 0.0, 0.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m)?;
        drop(hand);
        let v = path.borrow().clone();
        Ok((v, (m.widthIncludingTrailingWhitespace, m.height)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letters_are_lines() {
        let (v, (w, h)) = text("Zażółć", "Segoe UI", 20.0, None).unwrap();
        assert!(v.len() > 60 && w > 40.0 && w < 90.0 && h > 20.0 && h < 40.0, "{} {w} {h}", v.len());
        let inside = |x: f32, y: f32| x >= -2.0 && x <= w + 2.0 && y >= 0.0 && y <= h;
        assert!(v.iter().all(|s| match s {
            Step::Go(x, y) | Step::Line(x, y) => inside(*x, *y),
            Step::Curve(c) => inside(c[4], c[5]),
            Step::Close => true,
        }));
        assert!(text("one two three four", "Segoe UI", 20.0, Some(60.0)).unwrap().1 .1 > h * 2.0);
    }
}

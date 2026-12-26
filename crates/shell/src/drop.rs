//! Files and text dragged onto the bar from other programs.
use crate::win::{push, Ev};
use rancor_platform::clipboard;
use rancor_platform::util::hwnd;
use std::cell::Cell;
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::*;

thread_local! {
    static HELD: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
    static WORDS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
/// The text that is dragged over a window that takes everything.
pub fn held_text() -> Option<String> {
    WORDS.with_borrow(|w| w.clone())
}
/// The files that are dragged over one of our windows.
pub fn held() -> Vec<String> {
    HELD.with_borrow(|h| h.clone())
}

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Ours as well: what comes out of the clipboard or the dock.
    ours: bool,
    /// Whether there is anything we can keep in what is being dragged.
    good: Cell<bool>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut m) = d.GetData(&format(CF_HDROP)) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::dropped(HDROP(m.u.hGlobal.0)) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
/// The names of files that are in no folder yet: a picture on a page, something in a mail.
fn promised(d: &IDataObject) -> Vec<String> {
    unsafe {
        let names = FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) as u16, ..format(CF_HDROP) };
        let Ok(mut m) = d.GetData(&names) else { return vec![] };
        let mut v = vec![];
        if m.tymed == TYMED_HGLOBAL.0 as u32 {
            let size = GlobalSize(m.u.hGlobal);
            let g = GlobalLock(m.u.hGlobal) as *const FILEGROUPDESCRIPTORW;
            if !g.is_null() {
                let n = std::ptr::addr_of!((*g).cItems).read_unaligned() as usize;
                let first = std::ptr::addr_of!((*g).fgd) as *const FILEDESCRIPTORW;
                // No more than there is room for, whatever it says.
                for i in 0..n.min(size.saturating_sub(4) / size_of::<FILEDESCRIPTORW>()).min(64) {
                    let f = first.add(i).read_unaligned();
                    let name = f.cFileName;
                    v.push(rancor_platform::util::text(&name));
                }
                let _ = GlobalUnlock(m.u.hGlobal);
            }
        }
        ReleaseStgMedium(&mut m);
        v
    }
}
/// Now they get a place: the folder for downloads.
fn fetch(d: &IDataObject) -> Vec<String> {
    use rancor_core::listing::{extension, free_name};
    let Some(dir) = rancor_platform::folder::known(rancor_platform::folder::Known::Downloads).map(std::path::PathBuf::from) else { return vec![] };
    let mut out = vec![];
    for (i, name) in promised(d).into_iter().enumerate() {
        // A name, and never a way to somewhere else.
        let name: String = name.rsplit(['\\', '/']).next().unwrap_or("").chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
        if name.trim_matches(['.', ' ']).is_empty() {
            continue;
        }
        let Some(bytes) = contents(d, i as i32) else { continue };
        let ext = extension(&name);
        let to = dir.join(free_name(&rancor_platform::util::file_stem(&name), &ext, |n| dir.join(n).exists()));
        if std::fs::write(&to, bytes).is_ok() {
            // As a browser would mark it: Windows asks before it starts something from elsewhere.
            let _ = std::fs::write(format!("{}:Zone.Identifier", to.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
            out.push(to.to_string_lossy().into_owned());
        }
    }
    out
}
/// More than this is no picture on a page.
const MOST: usize = 256 << 20;
fn contents(d: &IDataObject, n: i32) -> Option<Vec<u8>> {
    unsafe {
        let how = (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0) as u32;
        let mut m = d.GetData(&FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_FILECONTENTS) as u16, lindex: n, tymed: how, ..format(CF_HDROP) }).ok()?;
        let mut out = None;
        if m.tymed == TYMED_HGLOBAL.0 as u32 {
            let size = GlobalSize(m.u.hGlobal);
            let p = GlobalLock(m.u.hGlobal) as *const u8;
            if !p.is_null() && size <= MOST {
                out = Some(std::slice::from_raw_parts(p, size).to_vec());
            }
            let _ = GlobalUnlock(m.u.hGlobal);
        } else if m.tymed == TYMED_ISTREAM.0 as u32 {
            if let Some(s) = m.u.pstm.as_ref() {
                let _ = s.Seek(0, STREAM_SEEK_SET, None);
                let (mut all, mut buf) = (vec![], vec![0u8; 65536]);
                loop {
                    let mut got = 0;
                    let r = s.Read(buf.as_mut_ptr() as _, buf.len() as u32, Some(&mut got));
                    if r.is_err() || got == 0 || all.len() > MOST {
                        out = (r.is_ok() && all.len() <= MOST && !all.is_empty()).then_some(all);
                        break;
                    }
                    all.extend_from_slice(&buf[..got as usize]);
                }
            }
        }
        ReleaseStgMedium(&mut m);
        out
    }
}
fn text(d: &IDataObject) -> Option<String> {
    unsafe {
        let mut m = d.GetData(&format(CF_UNICODETEXT)).ok()?;
        let s = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::text_in(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        s
    }
}

impl Target {
    fn over(&self, pt: &POINTL) -> (i32, i32) {
        let mut p = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(hwnd(self.win), &mut p);
        }
        (p.x, p.y)
    }
    fn effect(&self) -> DROPEFFECT {
        if self.good.get() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let has = |f| d.as_ref().is_some_and(|d| d.QueryGetData(&format(f)).is_ok());
            let mut held = d.as_ref().map(files).unwrap_or_default();
            if let (true, true, Some(d)) = (held.is_empty(), self.ours, d.as_ref()) {
                held = promised(d);
            }
            let ok = (self.ours || !crate::take::OURS.load(Relaxed)) && (has(CF_HDROP) || has(CF_UNICODETEXT) || !held.is_empty());
            self.good.set(ok);
            WORDS.set(d.as_ref().filter(|_| self.ours && held.is_empty()).and_then(text));
            HELD.set(if ok { held } else { vec![] });
            *out = self.effect();
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some(self.over(pt))));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.effect();
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some(self.over(pt))));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe { *out = self.effect() };
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, self.effect());
                }
            }
            let mut f = files(d);
            if f.is_empty() && self.ours {
                f = fetch(d);
            }
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drag(self.win, Some(self.over(pt))));
            push(Ev::Drop(self.win, f, t, keys.contains(MK_CONTROL)));
        }
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    accept_as(win, false)
}
/// The same for what comes from ourselves, and for files that still have to be fetched.
pub fn accept_all(win: isize) {
    accept_as(win, true)
}
fn accept_as(win: isize, ours: bool) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, ours, good: Cell::new(false), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

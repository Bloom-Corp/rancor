//! Asks Windows what is marked in the program in front, and what can be clicked there, the way screen readers do it.
//! Nothing is copied and nothing of ours runs in the other program. It works on a thread of its own, which sleeps until
//! somebody asks.
#![allow(non_upper_case_globals)]
use crate::util::{self, cursor, hwnd};
use crate::{keys, look, wins, Post};
use rancor_core::letters::{self, Marked};
use rancor_core::{rect, Rect};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// More than this nobody marks with the mouse.
const LONGEST: i32 = 400_000;
/// So long a program may take to say what was marked, before nobody wants to know any more.
const PATIENCE: Duration = Duration::from_millis(1100);
/// More letters than that on one window help nobody.
const MOST: i32 = 1200;

/// Text that was marked with the mouse.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub text: String,
    /// Where it is on the desktop, if the program says so.
    pub around: Option<Rect>,
    pub by: Marked,
    pub window: isize,
    /// The program it is in.
    pub exe: String,
}
/// Something that can be clicked, on the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub n: usize,
    pub at: Rect,
}
/// What can be clicked in a window, and how long it took to find out.
pub struct Spots {
    pub window: isize,
    pub all: Vec<Spot>,
    pub ms: u32,
}

enum Ask {
    Text(Marked, Vec<String>, Post<Chosen>),
    Spots(isize, Post<Spots>),
    Press(usize, bool),
}
static ASK: Mutex<Option<Sender<Ask>>> = Mutex::new(None);
fn ask(a: Ask) {
    let mut to = ASK.lock().unwrap();
    let a = match &*to {
        Some(t) => match t.send(a) {
            Ok(()) => return,
            Err(e) => e.0,
        },
        None => a,
    };
    let (tx, rx) = channel();
    let _ = tx.send(a);
    *to = Some(tx);
    util::thread("reader", move || {
        if let Ok(mut r) = Reader::new() {
            r.serve(rx);
        }
    });
}
/// The mouse has marked something: what? Says nothing if it was no text, if it is a password, or if the program is one of
/// these.
pub fn marked(m: Marked, off: Vec<String>, post: Post<Chosen>) {
    ask(Ask::Text(m, off, post));
}
pub fn spots(h: isize, post: Post<Spots>) {
    ask(Ask::Spots(h, post));
}
/// Do what a click on it would do.
pub fn press(n: usize, right: bool) {
    ask(Ask::Press(n, right));
}
/// The thread is not wanted any more.
pub fn rest() {
    *ASK.lock().unwrap() = None;
}

struct Reader {
    uia: IUIAutomation,
    clickable: IUIAutomationCondition,
    what: IUIAutomationCacheRequest,
    found: Vec<IUIAutomationElement>,
    /// What was marked last: a click on something else does not bring it again.
    last: Option<(isize, String, Option<Rect>)>,
}

impl Reader {
    fn new() -> Result<Reader> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(u) = uia.cast::<IUIAutomation2>() {
                let _ = u.SetConnectionTimeout(700);
                let _ = u.SetTransactionTimeout(2500);
                let _ = u.SetAutoSetFocus(false);
            }
            let kinds = [
                UIA_ButtonControlTypeId,
                UIA_HyperlinkControlTypeId,
                UIA_EditControlTypeId,
                UIA_CheckBoxControlTypeId,
                UIA_RadioButtonControlTypeId,
                UIA_ComboBoxControlTypeId,
                UIA_ListItemControlTypeId,
                UIA_MenuItemControlTypeId,
                UIA_TabItemControlTypeId,
                UIA_TreeItemControlTypeId,
                UIA_DataItemControlTypeId,
                UIA_SplitButtonControlTypeId,
                UIA_SpinnerControlTypeId,
                UIA_SliderControlTypeId,
                UIA_HeaderItemControlTypeId,
            ];
            let mut kind: Option<IUIAutomationCondition> = None;
            for k in kinds {
                let one = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &k.0.into())?;
                kind = Some(match kind {
                    Some(all) => uia.CreateOrCondition(&all, &one)?,
                    None => one,
                });
            }
            let is = |p, b: bool| uia.CreatePropertyCondition(p, &b.into());
            // What is none of these but says that it can be pressed.
            let odd = uia.CreateAndCondition(&is(UIA_IsKeyboardFocusablePropertyId, true)?, &is(UIA_IsInvokePatternAvailablePropertyId, true)?)?;
            let any = uia.CreateOrCondition(&kind.ok_or(E_FAIL)?, &odd)?;
            let there = uia.CreateAndCondition(&is(UIA_IsOffscreenPropertyId, false)?, &is(UIA_IsEnabledPropertyId, true)?)?;
            let clickable = uia.CreateAndCondition(&any, &there)?;
            let what = uia.CreateCacheRequest()?;
            what.AddProperty(UIA_BoundingRectanglePropertyId)?;
            what.AddProperty(UIA_ControlTypePropertyId)?;
            what.SetTreeFilter(&uia.ControlViewCondition()?)?;
            Ok(Reader { uia, clickable, what, found: vec![], last: None })
        }
    }
    fn serve(&mut self, rx: Receiver<Ask>) {
        let mut next = rx.recv().ok();
        while let Some(a) = next.take() {
            match a {
                Ask::Text(m, off, post) => {
                    // Programs mark it when they come to it, and a third click may mark more.
                    let wait = if m.again { unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() as u64 }.min(500) } else { 60 };
                    let end = Instant::now() + PATIENCE + Duration::from_millis(wait);
                    next = rx.recv_timeout(Duration::from_millis(wait)).ok();
                    while next.is_none() && Instant::now() < end {
                        match self.text(m, &off) {
                            Said::Text(c) => {
                                post(c);
                                break;
                            }
                            Said::Nothing => break,
                            // A browser begins to look at its pages when somebody asks for the first time.
                            Said::Wait => next = rx.recv_timeout(Duration::from_millis(140)).ok(),
                        }
                    }
                    if next.is_some() {
                        continue;
                    }
                }
                Ask::Spots(h, post) => {
                    let began = Instant::now();
                    let mut all = self.spots(h);
                    for _ in 0..7 {
                        if all.1 || !look::browser(h) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(140));
                        all = self.spots(h);
                    }
                    post(Spots { window: h, all: all.0, ms: began.elapsed().as_millis() as u32 });
                }
                Ask::Press(n, right) => self.press(n, right),
            }
            next = rx.recv().ok();
        }
    }

    fn text(&mut self, by: Marked, off: &[String]) -> Said {
        let h = wins::foreground();
        let pid = wins::pid(hwnd(h));
        if h == 0 || pid == std::process::id() || wins::hung(h) {
            return Said::Nothing;
        }
        let exe = util::process_path(pid).unwrap_or_default();
        let name = |p: &str| util::file_stem(p).to_lowercase();
        if off.iter().any(|o| name(o) == name(&exe)) {
            return Said::Nothing;
        }
        let point = POINT { x: by.from.0, y: by.from.1 };
        let starts = unsafe { [self.uia.GetFocusedElement(), self.uia.ElementFromPoint(point)] };
        let mut any = false;
        for e in starts.into_iter().flatten() {
            match self.holder(e) {
                Holder::Secret => return Said::Nothing,
                Holder::None => {}
                Holder::Has(p) => {
                    any = true;
                    let Some((text, around)) = read(&p) else { continue };
                    let text = letters::words(&text);
                    // It may have been marked long ago somewhere else in it.
                    if text.is_empty() || around.is_some_and(|r| !letters::close(&r, by.from, by.to)) {
                        continue;
                    }
                    let now = (h, text.clone(), around);
                    if self.last.as_ref() == Some(&now) && !by.again {
                        return Said::Nothing;
                    }
                    self.last = Some(now);
                    return Said::Text(Chosen { text, around, by, window: h, exe });
                }
            }
        }
        self.last = None;
        if any || !look::browser(h) {
            Said::Nothing
        } else {
            Said::Wait
        }
    }
    /// The thing itself or the one it is in: whichever has text that can be marked.
    fn holder(&self, e: IUIAutomationElement) -> Holder {
        unsafe {
            let Ok(up) = self.uia.ControlViewWalker() else { return Holder::None };
            let mut e = e;
            for _ in 0..9 {
                if e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
                    return Holder::Secret;
                }
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    return Holder::Has(p);
                }
                match up.GetParentElement(&e) {
                    Ok(p) => e = p,
                    Err(_) => break,
                }
            }
            Holder::None
        }
    }

    /// What can be clicked, and whether there is a page in it already.
    fn spots(&mut self, h: isize) -> (Vec<Spot>, bool) {
        self.found.clear();
        let mut rects = vec![];
        let mut page = false;
        // What came up last lies on top: a menu that is open is all that can be clicked.
        let popups = look::belonging(h);
        for w in popups.iter().copied().chain([h]) {
            let within = frame(w);
            unsafe {
                let Ok(e) = self.uia.ElementFromHandle(hwnd(w)) else { continue };
                let Ok(all) = e.FindAllBuildCache(TreeScope_Descendants, &self.clickable, &self.what) else { continue };
                let n = all.Length().unwrap_or(0).min(MOST);
                let from = rects.len();
                for i in 0..n {
                    let Ok(e) = all.GetElement(i) else { continue };
                    let Ok(r) = e.CachedBoundingRectangle() else { continue };
                    page |= e.CachedControlType().is_ok_and(|k| k == UIA_HyperlinkControlTypeId);
                    rects.push(rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32));
                    self.found.push(e);
                }
                let keep = letters::thin(&rects[from..], within);
                let mut mine: Vec<(Rect, IUIAutomationElement)> = keep.iter().map(|i| (rects[from + i], self.found[from + i].clone())).collect();
                // Not what lies under a menu.
                if w == h {
                    let over: Vec<Rect> = popups.iter().map(|p| frame(*p)).collect();
                    mine.retain(|(r, _)| !over.iter().any(|o| o.contains(r.cx(), r.cy())));
                }
                rects.truncate(from);
                self.found.truncate(from);
                for (r, e) in mine {
                    rects.push(r);
                    self.found.push(e);
                }
            }
        }
        let page = page || self.found.len() > 24;
        (rects.into_iter().enumerate().map(|(n, at)| Spot { n, at }).collect(), page)
    }
    fn press(&self, n: usize, right: bool) {
        let Some(e) = self.found.get(n) else { return };
        unsafe {
            let kind = e.CachedControlType().unwrap_or_default();
            // For these there is a way that does exactly the same and leaves the pointer alone.
            if !right && matches!(kind, UIA_ButtonControlTypeId | UIA_HyperlinkControlTypeId | UIA_MenuItemControlTypeId) {
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                    if look::patient(p, |p| p.Invoke()).is_ok() {
                        return;
                    }
                }
            }
            let mut p = POINT::default();
            let at = if e.GetClickablePoint(&mut p).is_ok_and(|b| b.as_bool()) {
                (p.x, p.y)
            } else {
                let Ok(r) = e.CurrentBoundingRectangle() else { return };
                ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
            };
            let back = cursor();
            keys::click(at.0, at.1, right, 1);
            // The pointer stays where the menu comes up.
            if !right {
                std::thread::sleep(Duration::from_millis(60));
                util::point(back);
            }
        }
    }
}
enum Said {
    Text(Chosen),
    Nothing,
    Wait,
}
enum Holder {
    Secret,
    None,
    Has(IUIAutomationTextPattern),
}
fn frame(h: isize) -> Rect {
    wins::seen(h).unwrap_or_else(|| {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(hwnd(h), &mut r) };
        rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
    })
}
/// What is marked there, and the box around it.
fn read(p: &IUIAutomationTextPattern) -> Option<(String, Option<Rect>)> {
    unsafe {
        let all = p.GetSelection().ok()?;
        let (mut text, mut around) = (String::new(), None::<Rect>);
        for i in 0..all.Length().ok()?.min(500) {
            let Ok(r) = all.GetElement(i) else { continue };
            let Ok(t) = r.GetText(LONGEST) else { continue };
            if t.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&t.to_string());
            for b in r.GetBoundingRectangles().map(|a| boxes(a)).unwrap_or_default() {
                around = Some(around.map_or(b, |a| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
                }));
            }
        }
        (!text.trim().is_empty()).then_some((text, around))
    }
}
unsafe fn boxes(a: *mut SAFEARRAY) -> Vec<Rect> {
    unsafe {
        if a.is_null() {
            return vec![];
        }
        let mut out = vec![];
        let mut p = std::ptr::null_mut();
        if let (Ok(top), Ok(())) = (SafeArrayGetUBound(a, 1), SafeArrayAccessData(a, &mut p)) {
            let v = std::slice::from_raw_parts(p as *const f64, (top + 1).max(0) as usize);
            out = v.chunks_exact(4).map(|c| rect(c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32)).filter(|r| r.w > 0.0 && r.h > 0.0).collect();
            let _ = SafeArrayUnaccessData(a);
        }
        let _ = SafeArrayDestroy(a);
        out
    }
}

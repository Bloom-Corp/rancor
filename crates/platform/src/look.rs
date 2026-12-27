//! What is in the window of another program, and pressing things there: the way screen readers do it. Nothing of ours runs in the
//! other program, the pointer stays where it is, and the window need not be in front.
#![allow(non_upper_case_globals)]
use crate::util::hwnd;
use crate::wins;
use rancor_core::hands::{self, Node, Role, FOCUS, MORE, OFF, ON, OPEN, SECRET, SHUT};
use rancor_core::order::Order as _;
use std::collections::HashMap;
use std::sync::mpsc::channel;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things in one window that are looked at. A page in a browser can have more than anybody wants to read.
const MOST: usize = 6000;

/// Elements may be used from any thread that is like ours.
struct Loose<T>(T);
unsafe impl<T> Send for Loose<T> {}

struct Seen {
    el: IUIAutomationElement,
    window: isize,
    role: Role,
    name: String,
    marks: u8,
}
/// Remembers what was seen, so that everything keeps its number for as long as it is there.
pub struct Eyes {
    uia: IUIAutomation,
    what: IUIAutomationCacheRequest,
    ids: HashMap<(isize, Vec<i32>), u32>,
    seen: HashMap<u32, Seen>,
    next: u32,
}
type Said<T> = std::result::Result<T, String>;
fn why(e: Error) -> String {
    match e.code().0 as u32 {
        0x80040201 => "that is no longer there. Look again".into(),
        0x80040200 => "it is switched off".into(),
        0x80131505 | 0x80040155 => "the program does not answer".into(),
        0x80070005 => "the program belongs to an administrator, so it is out of reach".into(),
        _ => e.message().to_string(),
    }
}

impl Eyes {
    /// Wants a thread from `util::thread`, and stays there.
    pub fn new() -> Result<Eyes> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(u) = uia.cast::<IUIAutomation2>() {
                let _ = u.SetConnectionTimeout(2000);
                let _ = u.SetTransactionTimeout(6000);
                // Pressing something must not pull the window to the front.
                let _ = u.SetAutoSetFocus(false);
            }
            let what = uia.CreateCacheRequest()?;
            for p in [
                UIA_RuntimeIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_HelpTextPropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
                UIA_RangeValueValuePropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_ExpandCollapseExpandCollapseStatePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_IsTogglePatternAvailablePropertyId,
                UIA_IsSelectionItemPatternAvailablePropertyId,
                UIA_IsExpandCollapsePatternAvailablePropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_IsRangeValuePatternAvailablePropertyId,
                UIA_IsTextPatternAvailablePropertyId,
                UIA_IsScrollPatternAvailablePropertyId,
            ] {
                what.AddProperty(p)?;
            }
            what.SetTreeScope(TreeScope_Subtree)?;
            what.SetTreeFilter(&uia.ControlViewCondition()?)?;
            what.SetAutomationElementMode(AutomationElementMode_Full)?;
            Ok(Eyes { uia, what, ids: HashMap::new(), seen: HashMap::new(), next: 1 })
        }
    }

    /// Everything in that window and in the menus and questions that belong to it, already tidy.
    pub fn look(&mut self, h: isize) -> Said<Vec<Node>> {
        if wins::hung(h) {
            return Err("the program does not answer just now".into());
        }
        let mut out = vec![];
        self.window(h, h, 0, &mut out)?;
        // Its name is known.
        if out.first().is_some_and(|n| n.role == Role::Group) {
            out[0].name.clear();
        }
        // Programs with a browser inside only begin to say what is there once somebody asks.
        if out.len() < 12 && browser(h) {
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(150));
                out.clear();
                self.window(h, h, 0, &mut out)?;
                if out.len() >= 12 {
                    break;
                }
            }
        }
        for p in belonging(h) {
            let at = out.len();
            if self.window(p, h, 0, &mut out).is_ok() && out.len() > at {
                out[at].role = if out[at].role == Role::Menu { Role::Menu } else { Role::Dialog };
                out[at..].iter_mut().skip(1).for_each(|n| n.depth = n.depth.max(1));
            }
        }
        // Forget what is gone, or this grows for as long as an agent works.
        if self.seen.len() > 20_000 {
            let now: std::collections::HashSet<u32> = out.iter().map(|n| n.n).collect();
            self.seen.retain(|n, _| now.contains(n));
            self.ids.retain(|_, n| now.contains(n));
        }
        Ok(hands::tidy(&out))
    }
    fn window(&mut self, h: isize, of: isize, depth: u16, out: &mut Vec<Node>) -> Said<()> {
        unsafe {
            let e = self.uia.ElementFromHandleBuildCache(hwnd(h), &self.what).map_err(why)?;
            self.walk(&e, of, depth, false, out);
        }
        Ok(())
    }
    unsafe fn walk(&mut self, e: &IUIAutomationElement, of: isize, depth: u16, page: bool, out: &mut Vec<Node>) {
        unsafe {
            if out.len() >= MOST || depth > 120 {
                return;
            }
            let yes = |p: UIA_PROPERTY_ID| e.GetCachedPropertyValue(p).ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false);
            let num = |p: UIA_PROPERTY_ID| e.GetCachedPropertyValue(p).ok().and_then(|v| i32::try_from(&v).ok());
            let kind = e.CachedControlType().unwrap_or_default();
            let role = role(kind);
            // A page can be read to its end. Elsewhere, what cannot be seen is a menu that is shut, or a leaf behind another.
            let page = page || kind == UIA_DocumentControlTypeId;
            if role == Role::Skip || (!page && depth > 0 && e.CachedIsOffscreen().is_ok_and(|b| b.as_bool())) {
                return;
            }
            let mut n = Node { depth, role, name: e.CachedName().unwrap_or_default().to_string(), ..Default::default() };
            let (invoke, toggle, select, expand, value, range, text, scroll) = (
                yes(UIA_IsInvokePatternAvailablePropertyId),
                yes(UIA_IsTogglePatternAvailablePropertyId),
                yes(UIA_IsSelectionItemPatternAvailablePropertyId),
                yes(UIA_IsExpandCollapsePatternAvailablePropertyId),
                yes(UIA_IsValuePatternAvailablePropertyId),
                yes(UIA_IsRangeValuePatternAvailablePropertyId),
                yes(UIA_IsTextPatternAvailablePropertyId),
                yes(UIA_IsScrollPatternAvailablePropertyId),
            );
            if e.CachedIsPassword().is_ok_and(|b| b.as_bool()) {
                n.marks |= SECRET;
            }
            if !e.CachedIsEnabled().is_ok_and(|b| b.as_bool()) {
                n.marks |= OFF;
            }
            if e.CachedHasKeyboardFocus().is_ok_and(|b| b.as_bool()) {
                n.marks |= FOCUS;
            }
            if toggle && num(UIA_ToggleToggleStatePropertyId) == Some(ToggleState_On.0) || select && yes(UIA_SelectionItemIsSelectedPropertyId) {
                n.marks |= ON;
            }
            if expand {
                match num(UIA_ExpandCollapseExpandCollapseStatePropertyId).filter(|_| role != Role::Group).map(ExpandCollapseState) {
                    Some(ExpandCollapseState_Expanded | ExpandCollapseState_PartiallyExpanded) => n.marks |= OPEN,
                    Some(ExpandCollapseState_Collapsed) => n.marks |= SHUT,
                    _ => {}
                }
            }
            let editable = matches!(role, Role::Field | Role::Page | Role::Combo)
                || value && !yes(UIA_ValueIsReadOnlyPropertyId) && !matches!(role, Role::Item | Role::Branch | Role::Row | Role::Link | Role::Group);
            if value && n.marks & SECRET == 0 && (matches!(role, Role::Field | Role::Combo | Role::Text | Role::Progress | Role::Slider) || role == Role::Page && !yes(UIA_ValueIsReadOnlyPropertyId)) {
                if let Ok(v) = e.GetCachedPropertyValue(UIA_ValueValuePropertyId).and_then(|v| BSTR::try_from(&v)) {
                    let v = String::from_utf16_lossy(&v[..v.len().min(1200)]);
                    if v.chars().count() > 240 {
                        n.marks |= MORE;
                    }
                    n.value = hands::trim(&v, 240);
                }
            }
            if n.value.is_empty() && range && matches!(role, Role::Slider | Role::Progress) {
                if let Ok(v) = e.GetCachedPropertyValue(UIA_RangeValueValuePropertyId).and_then(|v| f64::try_from(&v)) {
                    n.value = format!("{}", (v * 100.0).round() / 100.0);
                }
            }
            if text && !value && n.marks & SECRET == 0 && matches!(role, Role::Field | Role::Page) {
                // An editor says what is in it only when asked for it; a page of a browser has its words below it.
                let bare = e.GetCachedChildren().is_err();
                if let Some(t) = Some(e).filter(|_| bare).and_then(|e| e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?.DocumentRange().ok()?.GetText(1200).ok()) {
                    n.value = hands::trim(&t.to_string(), 240);
                    if t.len() > 240 {
                        n.marks |= MORE;
                    }
                } else {
                    n.marks |= MORE;
                }
            }
            // What only says something, such as the columns of a list of files.
            if role == Role::Field && value && yes(UIA_ValueIsReadOnlyPropertyId) && n.marks & (FOCUS | SECRET | MORE) == 0 && !n.value.is_empty() && !n.value.contains('\n') {
                n.role = Role::Text;
                n.name = std::mem::take(&mut n.value);
                n.marks = 0;
                out.push(n);
                return;
            }
            let expand = expand && role != Role::Group;
            // A box that can be "pressed" is nearly always a box.
            let acts = if role == Role::Group { invoke || toggle } else { invoke || toggle || select || expand }
                || (editable && (value || text))
                || range && role == Role::Slider
                || scroll && role != Role::Group;
            if acts && n.name.trim().is_empty() && !role.holds() {
                // Better than nothing: what it is for, or what its makers call it.
                let of = |b: Result<BSTR>| b.map(|b| b.to_string()).unwrap_or_default();
                n.name = of(e.CachedHelpText());
                if n.name.is_empty() && role != Role::Field {
                    let id = of(e.CachedAutomationId());
                    if id.len() < 40 && id.chars().any(|c| c.is_alphabetic()) {
                        n.name = id;
                    }
                }
            }
            if acts {
                n.n = self.number(e, of, role, &n.name, n.marks);
            }
            out.push(n);
            if let Ok(all) = e.GetCachedChildren() {
                for i in 0..all.Length().unwrap_or(0) {
                    if let Ok(c) = all.GetElement(i) {
                        self.walk(&c, of, depth + 1, page, out);
                    }
                }
            }
        }
    }
    unsafe fn number(&mut self, e: &IUIAutomationElement, window: isize, role: Role, name: &str, marks: u8) -> u32 {
        let id = unsafe { runtime_id(e) };
        let n = match self.ids.get(&(window, id.clone())) {
            Some(n) if !id.is_empty() => *n,
            _ => {
                let n = self.next;
                self.next += 1;
                if !id.is_empty() {
                    self.ids.insert((window, id), n);
                }
                n
            }
        };
        self.seen.insert(n, Seen { el: e.clone(), window, role, name: name.into(), marks });
        n
    }

    /// The window a thing is in, what is written on it, and what is known about it.
    pub fn known(&self, n: u32) -> Option<(isize, Role, &str, u8)> {
        self.seen.get(&n).map(|s| (s.window, s.role, s.name.as_str(), s.marks))
    }
    /// What is written on it at this moment.
    pub fn name(&self, n: u32) -> Option<String> {
        unsafe { self.at(n).ok()?.CurrentName() }.ok().map(|s| hands::trim(&s.to_string(), 160))
    }
    fn at(&self, n: u32) -> Said<IUIAutomationElement> {
        self.seen.get(&n).map(|s| s.el.clone()).ok_or_else(|| format!("there is no #{n}. Look at the window first"))
    }

    /// Press it, tick it, choose it or open it: whatever it is made for. `Err(None)`: only a real click would do.
    pub fn press(&self, n: u32) -> std::result::Result<(), Option<String>> {
        let e = self.at(n).map_err(Some)?;
        unsafe {
            if !e.CurrentIsEnabled().map_err(|x| Some(why(x)))?.as_bool() {
                return Err(Some("it is switched off".into()));
            }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                return patient(p, |p| p.Invoke()).map_err(Some);
            }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                return patient(p, |p| p.Toggle()).map_err(Some);
            }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
                return patient(p, |p| p.Select()).map_err(Some);
            }
            if self.unfold(n, None).is_ok() {
                return Ok(());
            }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) {
                if p.CurrentDefaultAction().is_ok_and(|a| !a.is_empty()) {
                    return patient(p, |p| p.DoDefaultAction()).map_err(Some);
                }
            }
        }
        Err(None)
    }
    /// Open or shut it; `None`: the other way round.
    pub fn unfold(&self, n: u32, open: Option<bool>) -> Said<()> {
        unsafe {
            let p: IUIAutomationExpandCollapsePattern = self.at(n)?.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).map_err(|_| "it cannot be opened".to_string())?;
            let now = p.CurrentExpandCollapseState().map_err(why)?;
            if now == ExpandCollapseState_LeafNode {
                return Err("there is nothing in it".into());
            }
            let open = open.unwrap_or(now != ExpandCollapseState_Expanded);
            patient(p, move |p| if open { p.Expand() } else { p.Collapse() })
        }
    }
    /// Put this in the field instead of what is there. `Err(None)`: only real keys would do.
    pub fn write(&self, n: u32, text: &str) -> std::result::Result<(), Option<String>> {
        let e = self.at(n).map_err(Some)?;
        unsafe {
            if e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
                return Err(Some("passwords are for the user to type".into()));
            }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId) {
                let v: f64 = text.trim().trim_end_matches('%').parse().map_err(|_| Some("this one wants a number".into()))?;
                return patient(p, move |p| p.SetValue(v)).map_err(Some);
            }
            let p = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).map_err(|_| None)?;
            if p.CurrentIsReadOnly().is_ok_and(|b| b.as_bool()) {
                return Err(None);
            }
            let t = BSTR::from(text);
            patient(p.clone(), move |p| p.SetValue(&t)).map_err(Some)?;
            // Some fields nod and stay as they are.
            let there = p.CurrentValue().map(|v| v.to_string()).unwrap_or_default();
            let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            if !bare(&there).contains(&bare(text)) && !bare(text).contains(&bare(&there)) || (there.is_empty() && !text.is_empty()) {
                return Err(None);
            }
            Ok(())
        }
    }
    /// All the text in it, or in the first thing of the window that has some.
    pub fn text(&mut self, h: isize, n: Option<u32>) -> Said<String> {
        unsafe {
            let of = |e: &IUIAutomationElement| -> Option<String> {
                if e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
                    return None;
                }
                if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    if let Ok(t) = p.DocumentRange().and_then(|r| r.GetText(2_000_000)) {
                        return Some(t.to_string());
                    }
                }
                e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?.CurrentValue().ok().map(|v| v.to_string())
            };
            if let Some(n) = n {
                return of(&self.at(n)?).ok_or_else(|| "there is no text to read in it".into());
            }
            let all = self.look(h)?;
            let mut v: Vec<(&Node, String)> =
                all.iter().filter(|x| x.n > 0 && x.marks & SECRET == 0 && matches!(x.role, Role::Field | Role::Page)).filter_map(|x| Some((x, of(&self.at(x.n).ok()?)?))).collect();
            v.order_key(|(x, t)| (x.role != Role::Page, std::cmp::Reverse(t.len())));
            if let Some((_, t)) = v.into_iter().find(|(_, t)| !t.trim().is_empty()) {
                return Ok(t);
            }
            Ok(all.iter().filter(|x| x.role == Role::Text).map(|x| x.name.as_str()).collect::<Vec<_>>().join("\n"))
        }
    }
    /// Bring it into view, or turn a page in it.
    pub fn scroll(&self, h: isize, n: Option<u32>, how: &str) -> Said<()> {
        unsafe {
            let e = match n {
                Some(n) => self.at(n)?,
                None => self.uia.ElementFromHandle(hwnd(h)).map_err(why)?,
            };
            if how.is_empty() {
                let p: IUIAutomationScrollItemPattern = e.GetCurrentPatternAs(UIA_ScrollItemPatternId).map_err(|_| "it cannot be brought into view".to_string())?;
                return patient(p, |p| p.ScrollIntoView());
            }
            let p = match e.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) {
                Ok(p) => p,
                Err(_) => {
                    let has = self.uia.CreatePropertyCondition(UIA_ScrollVerticallyScrollablePropertyId, &true.into()).map_err(why)?;
                    let e = e.FindFirst(TreeScope_Subtree, &has).map_err(|_| "nothing here can be scrolled".to_string())?;
                    e.GetCurrentPatternAs(UIA_ScrollPatternId).map_err(|_| "nothing here can be scrolled".to_string())?
                }
            };
            let to = match how {
                "up" => ScrollAmount_LargeDecrement,
                "down" => ScrollAmount_LargeIncrement,
                "top" => return patient(p, |p| p.SetScrollPercent(-1.0, 0.0)),
                "bottom" => return patient(p, |p| p.SetScrollPercent(-1.0, 100.0)),
                _ => return Err("scroll up, down, top or bottom".into()),
            };
            patient(p, move |p| p.Scroll(ScrollAmount_NoAmount, to))
        }
    }
    /// Where a click would hit it, on the desktop.
    pub fn place(&self, n: u32) -> Said<(i32, i32)> {
        unsafe {
            let e = self.at(n)?;
            let mut p = POINT::default();
            if e.GetClickablePoint(&mut p).is_ok_and(|b| b.as_bool()) {
                return Ok((p.x, p.y));
            }
            let r = e.CurrentBoundingRectangle().map_err(why)?;
            if r.right <= r.left || r.bottom <= r.top {
                return Err("it is not to be seen on the screen".into());
            }
            Ok(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
        }
    }
    /// Give it the keyboard.
    pub fn focus(&self, n: u32) -> Said<()> {
        unsafe { self.at(n)?.SetFocus().map_err(why) }
    }
    /// What is written on the thing that has the keyboard just now.
    pub fn focused(&self) -> String {
        unsafe { self.uia.GetFocusedElement().and_then(|e| e.CurrentName()) }.map(|s| hands::trim(&s.to_string(), 160)).unwrap_or_default()
    }
    /// What is written at that point of the desktop: on the thing itself and on the one it lies on.
    pub fn under(&self, x: i32, y: i32) -> Vec<String> {
        unsafe {
            let Ok(e) = self.uia.ElementFromPoint(POINT { x, y }) else { return vec![] };
            let up = self.uia.ControlViewWalker().and_then(|w| w.GetParentElement(&e));
            [Some(e), up.ok()].into_iter().flatten().filter_map(|e| e.CurrentName().ok()).map(|s| hands::trim(&s.to_string(), 160)).collect()
        }
    }
    /// Is the keyboard in a field for a password just now?
    pub fn secret(&self) -> bool {
        unsafe { self.uia.GetFocusedElement().and_then(|e| e.CurrentIsPassword()).is_ok_and(|b| b.as_bool()) }
    }
}

/// Some buttons only answer when the question they have asked is over. Nobody waits for that.
pub(crate) fn patient<T: Clone + 'static>(p: T, f: impl FnOnce(T) -> Result<()> + 'static) -> Said<()> {
    let (tx, rx) = channel();
    let job = Loose((p, f));
    crate::util::thread("press", move || {
        let job = job;
        let Loose((p, f)) = job;
        let _ = tx.send(f(p).map_err(why));
    });
    rx.recv_timeout(Duration::from_millis(2500)).unwrap_or(Ok(()))
}

unsafe fn runtime_id(e: &IUIAutomationElement) -> Vec<i32> {
    unsafe {
        let Ok(a) = e.GetRuntimeId() else { return vec![] };
        let mut out = vec![];
        let mut p = std::ptr::null_mut();
        if let (Ok(top), Ok(())) = (SafeArrayGetUBound(a, 1), SafeArrayAccessData(a, &mut p)) {
            out = std::slice::from_raw_parts(p as *const i32, (top + 1).max(0) as usize).to_vec();
            let _ = SafeArrayUnaccessData(a);
        }
        let _ = SafeArrayDestroy(a);
        out
    }
}

fn role(k: UIA_CONTROLTYPE_ID) -> Role {
    match k {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => Role::Button,
        UIA_CheckBoxControlTypeId => Role::Check,
        UIA_RadioButtonControlTypeId => Role::Radio,
        UIA_EditControlTypeId | UIA_SpinnerControlTypeId => Role::Field,
        UIA_ComboBoxControlTypeId => Role::Combo,
        UIA_ListControlTypeId => Role::List,
        UIA_ListItemControlTypeId => Role::Item,
        UIA_MenuControlTypeId | UIA_MenuBarControlTypeId => Role::Menu,
        UIA_MenuItemControlTypeId => Role::MenuItem,
        UIA_TabControlTypeId => Role::Tabs,
        UIA_TabItemControlTypeId => Role::Tab,
        UIA_TreeControlTypeId => Role::Tree,
        UIA_TreeItemControlTypeId => Role::Branch,
        UIA_DataGridControlTypeId | UIA_TableControlTypeId => Role::Table,
        UIA_DataItemControlTypeId => Role::Row,
        UIA_HeaderItemControlTypeId => Role::Head,
        UIA_HyperlinkControlTypeId => Role::Link,
        UIA_ImageControlTypeId => Role::Image,
        UIA_TextControlTypeId => Role::Text,
        UIA_DocumentControlTypeId => Role::Page,
        UIA_SliderControlTypeId => Role::Slider,
        UIA_ProgressBarControlTypeId => Role::Progress,
        UIA_ScrollBarControlTypeId | UIA_ThumbControlTypeId | UIA_TitleBarControlTypeId | UIA_SeparatorControlTypeId | UIA_ToolTipControlTypeId => Role::Skip,
        _ => Role::Group,
    }
}

/// Is a browser drawing this window?
pub(crate) fn browser(h: isize) -> bool {
    matches!(wins::class(hwnd(h)).as_str(), "Chrome_WidgetWin_1" | "Chrome_WidgetWin_0" | "MozillaWindowClass")
}
/// Menus, lists that drop down, and questions: windows of their own that belong to this one.
pub(crate) fn belonging(h: isize) -> Vec<isize> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        let me = hwnd(h);
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(me, Some(&mut pid));
        all.retain(|w| {
            if *w == me || !IsWindowVisible(*w).as_bool() || wins::cloaked(*w) {
                return false;
            }
            let class = wins::class(*w);
            if class.starts_with("tooltips_class") || class == "IME" || class == "MSCTFIME UI" {
                return false;
            }
            let mut r = RECT::default();
            if GetWindowRect(*w, &mut r).is_err() || r.right - r.left < 16 || r.bottom - r.top < 16 {
                return false;
            }
            let mut other = 0;
            let t = GetWindowThreadProcessId(*w, Some(&mut other));
            let owned = GetWindow(*w, GW_OWNER).is_ok_and(|o| o == me || GetAncestor(o, GA_ROOTOWNER) == me);
            owned || (other == pid && t == thread && !wins::ordinary(*w) && (class == "#32768" || class.contains("Popup") || class.contains("DropDown")))
        });
    }
    all.into_iter().map(crate::util::id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_that_is_not_there() {
        let (tx, rx) = channel();
        crate::util::thread("look", move || {
            let mut e = Eyes::new().unwrap();
            let _ = tx.send((e.look(0x7fff_1234).is_err(), e.press(5), e.known(5).is_none()));
        });
        let (gone, pressed, unknown) = rx.recv().unwrap();
        assert!(gone && unknown);
        assert!(pressed.unwrap_err().unwrap().contains("#5"));
    }
}

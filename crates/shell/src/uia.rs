//! What screen readers and other tools see: every screen is a small tree of groups with buttons,
//! switches, sliders and fields in them.
//!
//! The answers come from a copy of what is shown, made after every repaint, so a question never
//! has to wait for the program or look into it halfway through a change.
// The names of the constants come from Windows.
#![allow(non_upper_case_globals)]
use crate::app::App;
use crate::overlay::Slot;
use crate::state::{Act, Field, What};
use crate::surface::Place;
use crate::ui::Role;
use crate::win::{self, Ev};
use rancor_compose::painter::Heard;
use rancor_core::config::{Island, Piece};
use rancor_core::{rect, Rect};
use rancor_platform::util::{hwnd, id as handle};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, GetWindowTextW};

/// What somebody wants from a place.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Somebody has begun to listen: what is written has to be painted once more, to be noted.
    Look,
    /// Choose it in a list, without opening it.
    Pick,
    Press,
    Focus,
    Value(f32),
    Text(String),
}

#[derive(Clone)]
struct Node {
    id: usize,
    /// The group it is in; 0 for groups.
    parent: usize,
    name: String,
    /// None: a group, or in one just words.
    role: Option<Role>,
    /// Large words above others.
    head: bool,
    /// In pixels of the window.
    r: Rect,
    value: f32,
    text: Option<String>,
    secret: bool,
    hidden: bool,
}

#[derive(Default)]
struct Snap {
    nodes: Vec<Node>,
    focus: usize,
    /// A window of Files or a small program, which gets its wishes another way.
    room: bool,
}
impl Snap {
    fn node(&self, id: usize) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    fn kids(&self, id: usize) -> impl DoubleEndedIterator<Item = &Node> {
        self.nodes.iter().filter(move |n| n.parent == id)
    }
}

/// Something in a window of Files or of a small program. Places are its pixels.
pub struct Thing {
    pub r: Rect,
    pub name: String,
    pub role: Role,
    pub value: f32,
    /// What is typed in a field.
    pub text: Option<String>,
    pub secret: bool,
    pub hidden: bool,
}
impl Thing {
    pub fn new(r: Rect, name: impl Into<String>, role: Role) -> Thing {
        Thing { r, name: name.into(), role, value: 0.0, text: None, secret: false, hidden: false }
    }
}
/// A part of such a window: what can be used in it, and what is written there and whether that is in sight.
#[derive(Default)]
pub struct Group {
    pub name: String,
    pub r: Rect,
    pub things: Vec<Thing>,
    /// The number of the first of them, when only the part of a long list around what is in sight is here.
    pub first: usize,
    pub heard: Vec<(Heard, bool)>,
}

thread_local! {
    static HEARD: Cell<bool> = const { Cell::new(false) };
    static SNAPS: RefCell<HashMap<isize, Rc<Snap>>> = RefCell::default();
    /// What was chosen in a list last time, so that a change is said once.
    static CHOSEN: RefCell<String> = RefCell::default();
}
/// Whether somebody has this read to them, so that what is written has to be noted.
pub fn heard() -> bool {
    HEARD.get()
}
fn snap(win: isize) -> Rc<Snap> {
    SNAPS.with_borrow(|s| s.get(&win).cloned().unwrap_or_default())
}

/// Words among the places of a group, where the eye would meet them. What a place is called already is not said twice.
fn mix(places: &mut Vec<Node>, words: Vec<(usize, Rect, &Heard, bool)>, parent: usize) {
    let count = places.len();
    let mut out: Vec<(usize, Node)> = vec![];
    for (id, r, h, hidden) in words {
        if h.text.chars().all(rancor_compose::painter::is_sign) {
            continue;
        }
        let said = places[..count].iter().any(|n| {
            n.name.contains(&h.text) || n.text.as_deref() == Some(&h.text) || n.role.is_some() && !matches!(n.role, Some(Role::Field)) && n.r.contains(r.cx(), r.cy()) && n.r.w < r.w * 6.0 + 60.0
        });
        if said || out.last().is_some_and(|l| l.1.name == h.text && l.1.r == r) {
            continue;
        }
        let at = places.iter().position(|n| n.r.y > r.cy() || n.r.bottom() > r.y && n.r.y < r.bottom() && n.r.x > r.x).unwrap_or(count);
        out.push((at, Node { id, parent, name: h.text.clone(), role: None, head: h.head, r, value: 0.0, text: None, secret: false, hidden }));
    }
    // A field without a name of its own is called what stands above it or before it.
    for n in places.iter_mut().filter(|n| n.role == Some(Role::Field)) {
        let mut near = out.iter().filter(|(_, w)| {
            let above = w.r.bottom() <= n.r.y + 4.0 && n.r.y - w.r.bottom() < n.r.h * 0.6 && (w.r.x - n.r.x).abs() < n.r.h;
            let before = w.r.cy() > n.r.y && w.r.cy() < n.r.bottom() && w.r.x < n.r.x;
            above || before
        });
        if let Some((_, w)) = near.next_back() {
            n.name = format!("{}, {}", w.name, n.name);
        }
    }
    out.sort_by_key(|o| o.0);
    for (i, n) in out.into_iter().rev() {
        places.insert(i, n);
    }
}

/// Has somebody asked what is in this window?
pub fn known(win: isize) -> bool {
    heard() && SNAPS.with_borrow(|s| s.contains_key(&win))
}
/// What a window of Files or of a small program shows now. `focus`: which group and which thing in it.
pub fn show(win: isize, groups: Vec<Group>, focus: Option<(usize, usize)>) {
    let mut out = Snap { room: true, ..Default::default() };
    for (g, group) in groups.into_iter().enumerate() {
        let id = (g + 1) << 20 | GROUP;
        let mut v = vec![];
        // A button that sits on something larger is said together with it: which app does "Get" get?
        let on = |t: &Thing| {
            let holds = |o: &&Thing| o.r.w * o.r.h > t.r.w * t.r.h * 1.5 && o.r.contains(t.r.cx(), t.r.cy()) && !matches!(o.role, Role::Field | Role::Slider) && !t.name.contains(&o.name);
            group.things.iter().filter(holds).min_by(|a, b| (a.r.w * a.r.h).total_cmp(&(b.r.w * b.r.h))).map(|o| o.name.clone())
        };
        // What is written on a button belongs to it, except what is on another button that lies there.
        let written = |t: &Thing| {
            let inner = |x: f32, y: f32| group.things.iter().any(|o| o.r.w * o.r.h * 1.5 < t.r.w * t.r.h && o.r.contains(x, y) && t.r.contains(o.r.cx(), o.r.cy()));
            let new = |h: &&(Heard, bool)| {
                let (x, y) = (h.0.r.cx(), h.0.r.cy());
                let first = h.0.text.split_whitespace().next().unwrap_or("");
                first.chars().any(char::is_alphanumeric) && !t.name.contains(first) && t.r.contains(x, y) && !inner(x, y)
            };
            group.heard.iter().filter(new).take(5).fold(t.name.clone(), |n, h| if n.is_empty() { h.0.text.clone() } else { format!("{n}, {}", h.0.text) })
        };
        let names: Vec<String> = group.things.iter().map(|t| if t.role == Role::Button { written(t) } else { t.name.clone() }).collect();
        let on: Vec<Option<String>> = group.things.iter().map(|t| if matches!(t.role, Role::Item(_) | Role::Field) { None } else { on(t) }).collect();
        for (((n, t), on), name) in group.things.into_iter().enumerate().zip(on).zip(names) {
            if t.hidden && t.name.is_empty() {
                // A line between two parts of a menu.
                continue;
            }
            let n = (group.first + n) & 0x3ffff;
            let t = Thing { name: on.map_or(name.clone(), |o| format!("{o}, {name}")), ..t };
            v.push(Node { id: (g + 1) << 20 | n, parent: id, name: t.name, role: Some(t.role), head: false, r: t.r, value: t.value, text: t.text, secret: t.secret, hidden: t.hidden });
        }
        mix(&mut v, group.heard.iter().enumerate().map(|(n, (h, seen))| ((g + 1) << 20 | WORDS | n, h.r, h, !seen)).collect(), id);
        if !v.is_empty() {
            let all = |v: &[Node]| v.iter().map(|n| n.r).reduce(|a, b| rect(a.x.min(b.x), a.y.min(b.y), a.right().max(b.right()) - a.x.min(b.x), a.bottom().max(b.bottom()) - a.y.min(b.y)));
            let r = if group.r.w > 0.0 { group.r } else { all(&v).unwrap_or_default() };
            out.nodes.push(Node { id, parent: 0, name: group.name, role: None, head: false, r, value: 0.0, text: None, secret: false, hidden: false });
            out.nodes.append(&mut v);
        }
    }
    out.focus = focus.map_or(0, |(g, n)| (g + 1) << 20 | n);
    let was = SNAPS.with_borrow_mut(|s| s.insert(win, Rc::new(out)));
    let now = snap(win);
    if !listening() {
        return;
    }
    let names = |s: &Snap| s.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    let it = |id| -> IRawElementProviderSimple { Item { win, id }.into() };
    unsafe {
        if was.as_ref().is_none_or(|w| names(w) != names(&now)) {
            let root: IRawElementProviderSimple = Root { win }.into();
            let _ = UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
        }
        let said = |s: &Snap| s.node(s.focus).map(|n| (n.id, n.name.clone()));
        if now.focus != 0 && was.is_none_or(|w| said(&w) != said(&now)) {
            let _ = UiaRaiseAutomationEvent(&it(now.focus), UIA_AutomationFocusChangedEventId);
        }
    }
}
/// Which thing of a window this is: its group, its number there, its place, and whether it is one of a list.
pub fn thing(win: isize, id: usize) -> Option<(usize, usize, Rect, bool)> {
    let s = snap(win);
    let n = s.node(id).filter(|n| n.role.is_some())?;
    Some(((id >> 20) - 1, id & 0x3ffff, n.r, matches!(n.role, Some(Role::Item(_)))))
}

// Numbers for places: the surface, whether it is the scrolled part, and which one in it.
const GROUP: usize = 0xfffff;
const WORDS: usize = 3 << 18;
fn surface_no(s: Slot) -> usize {
    match s {
        Slot::Menu => 1,
        Slot::Sheet => 2,
        Slot::Pop => 3,
        Slot::Sub => 4,
        Slot::Low(Piece::AddOn(n)) => 1000 + n.number(),
        Slot::Low(p) => 100 + Piece::ALL.iter().position(|x| *x == p).unwrap_or(0),
        Slot::Bar(i) => 5 + Island::ALL.iter().position(|x| *x == i).unwrap_or(0),
    }
}
fn encode(s: Slot, p: Place) -> usize {
    let (part, n) = match p {
        Place::Chrome(n) => (0, n),
        Place::Body(n) => (1, n),
        Place::Rail(n) => (2, n),
    };
    surface_no(s) << 20 | part << 18 | (n & 0x3ffff)
}
pub fn decode(id: usize) -> Option<(Slot, Place)> {
    let slot = match id >> 20 {
        1 => Slot::Menu,
        2 => Slot::Sheet,
        3 => Slot::Pop,
        4 => Slot::Sub,
        n @ 1000.. => Slot::Low(Piece::AddOn(rancor_core::addon::Name::from_number(n - 1000)?)),
        n @ 100.. => Slot::Low(*Piece::ALL.get(n - 100)?),
        n => Slot::Bar(*Island::ALL.get(n.checked_sub(5)?)?),
    };
    let n = id & 0x3ffff;
    Some((
        slot,
        match id >> 18 & 3 {
            0 => Place::Chrome(n),
            1 => Place::Body(n),
            2 => Place::Rail(n),
            _ => return None,
        },
    ))
}

/// Copy what is shown now.
pub fn publish(a: &App) {
    let lows = a.screens.iter().filter_map(|s| Some((s, s.low.as_ref()?.input, true)));
    let all = a.screens.iter().map(|s| (s, s.input, false)).chain(lows).map(|(s, win, low)| {
        let mut out = Snap::default();
        let slots: Vec<Slot> = match &s.low {
            Some(l) if low => l.all.iter().map(|b| Slot::Low(b.0)).collect(),
            _ => [Slot::Sub, Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().chain(s.bar.iter().map(|b| Slot::Bar(b.0))).collect(),
        };
        for slot in slots {
            let Some(f) = s.surface(slot).filter(|_| !matches!(slot, Slot::Bar(i) if !s.side.shows(i))) else { continue };
            let group = surface_no(slot) << 20 | GROUP;
            let px = |r: Rect| crate::surface::px(r, s.scale);
            let node = Node { id: group, parent: 0, name: crate::views::title(&a.st, &f.what), role: None, head: false, r: px(f.rect), value: 0.0, text: None, secret: false, hidden: false };
            out.nodes.push(node);
            let mut v = vec![];
            for p in f.page.order() {
                let (Some(spot), Some(r)) = (f.page.spot(p), f.page.place(p)) else { continue };
                let field = match spot.act {
                    Act::Field(x) => Some(x),
                    _ => None,
                };
                let id = encode(slot, p);
                if field.is_some() && field == a.st.field {
                    out.focus = id;
                }
                let hidden = !f.page.in_view(p, r);
                v.push(Node {
                    id,
                    parent: group,
                    name: if spot.detail.is_empty() { spot.label.clone() } else { format!("{}, {}", spot.label, spot.detail) },
                    role: Some(spot.role),
                    head: false,
                    r: px(r.offset(f.rect.x, f.rect.y)),
                    value: spot.value,
                    text: field.map(|x| if x == Field::WifiPassword { String::new() } else { a.st.draft(x).to_string() }),
                    secret: field == Some(Field::WifiPassword),
                    hidden,
                });
            }
            let words = f.page.heard().enumerate().map(|(n, (p, r, h))| (surface_no(slot) << 20 | WORDS | n, px(r.offset(f.rect.x, f.rect.y)), h, !f.page.in_view(p, r)));
            mix(&mut v, words.collect(), group);
            out.nodes.append(&mut v);
        }
        if let Some((_, slot, p)) = a.focus.filter(|f| f.0 == win) {
            out.focus = encode(slot, p);
        }
        (win, Rc::new(out))
    });
    let all: HashMap<_, _> = all.collect();
    SNAPS.set(all);
    // The keyboard stays in the field while the arrows move through a list: say what is chosen.
    let chosen = match a.panel() {
        Some(What::Start) => a.st.results.get(a.st.selected).map(|h| format!("{}, {}", h.title, h.kind)),
        Some(What::Clips) => a.st.clips.get(a.st.selected).and_then(|id| a.st.stash.get(*id)).map(crate::views::clips::title),
        Some(What::Emoji) => a.st.emoji.list.get(a.st.selected).map(|i| rancor_core::emoji::all()[*i as usize].name().to_string()),
        Some(What::Activity) => a.st.activity.chosen.as_ref().and_then(|c| a.st.activity.list.iter().find(|l| l.p.exe == *c)).map(|l| l.name.clone()),
        Some(What::Switcher) => a.st.switch.get(a.st.selected).and_then(|h| a.st.wins.iter().find(|w| w.hwnd == *h)).map(|w| w.title.clone()),
        _ => None,
    };
    let chosen = chosen.unwrap_or_default();
    if CHOSEN.with_borrow(|c| *c != chosen) {
        announce(a, &chosen);
        CHOSEN.set(chosen);
    }
}
/// Say something that has no place of its own, such as a notification.
pub fn announce(a: &App, text: &str) {
    if text.is_empty() || !listening() {
        return;
    }
    if let Some(s) = a.screens.iter().find(|s| s.m.id == a.st.monitor) {
        say(s.input, text);
    }
}
/// The same for a window of its own.
pub fn say(win: isize, text: &str) {
    if !text.is_empty() && listening() {
        let root: IRawElementProviderSimple = Root { win }.into();
        unsafe {
            let _ = UiaRaiseNotificationEvent(&root, NotificationKind_Other, NotificationProcessing_ImportantMostRecent, &BSTR::from(text), &BSTR::from("rancor"));
        }
    }
}
fn listening() -> bool {
    unsafe { UiaClientsAreListening().as_bool() }
}
/// The keyboard is somewhere else now.
pub fn focused(a: &App) {
    let Some((win, slot, p)) = a.focus else { return };
    if listening() {
        publish(a);
        let it: IRawElementProviderSimple = Item { win, id: encode(slot, p) }.into();
        unsafe {
            let _ = UiaRaiseAutomationEvent(&it, UIA_AutomationFocusChangedEventId);
        }
    }
}
fn title(win: isize) -> String {
    let mut b = [0; 256];
    let n = unsafe { GetWindowTextW(hwnd(win), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
/// The window is about to go.
pub fn forget(win: isize) {
    if SNAPS.with_borrow_mut(|s| s.remove(&win)).is_some() {
        unsafe {
            UiaReturnRawElementProvider(hwnd(win), WPARAM(0), LPARAM(0), None);
        }
    }
}

pub fn answer(h: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let win = handle(h);
    if l.0 as i32 != UiaRootObjectId || !SNAPS.with_borrow(|s| s.contains_key(&win)) {
        return None;
    }
    if !HEARD.replace(true) {
        ask(win, 0, Ask::Look);
    }
    let root: IRawElementProviderSimple = Root { win }.into();
    Some(unsafe { UiaReturnRawElementProvider(h, w, l, &root) })
}

/// The same for a window of Files or of a small program, which tells nothing until somebody asks.
pub fn answer_for(h: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if l.0 as i32 != UiaRootObjectId {
        return None;
    }
    let fresh = SNAPS.with_borrow_mut(|s| match s.entry(handle(h)) {
        std::collections::hash_map::Entry::Vacant(v) => {
            v.insert(Rc::new(Snap { room: true, ..Default::default() }));
            true
        }
        _ => false,
    });
    HEARD.set(true);
    if fresh {
        ask(handle(h), 0, Ask::Look);
    }
    answer(h, w, l)
}

fn missing() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}
/// "There is none" is not an error, but this is how it is said.
fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}
fn on_screen(win: isize, r: Rect) -> UiaRect {
    let mut w = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd(win), &mut w);
    }
    UiaRect { left: (w.left as f32 + r.x) as f64, top: (w.top as f32 + r.y) as f64, width: r.w as f64, height: r.h as f64 }
}
fn ask(win: isize, id: usize, a: Ask) {
    if snap(win).room {
        // Not at once: whoever asks waits for an answer first.
        return crate::files::later(win, crate::files::Ev::Read(id, a));
    }
    win::push(Ev::Ask(win, id, a));
    // The question may have come in the middle of waiting; look at the list again.
    win::nudge(win);
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    win: isize,
}
impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        nothing()
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match p {
            // The windows of Files and of the small programs have titles; the shell itself has none.
            UIA_NamePropertyId => VARIANT::from(if snap(self.win).room { title(self.win) } else { rancor_core::APP.to_string() }.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_PaneControlTypeId.0),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(hwnd(self.win)) }
    }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let s = snap(self.win);
        let to = match d {
            NavigateDirection_FirstChild => s.kids(0).next(),
            NavigateDirection_LastChild => s.kids(0).next_back(),
            _ => None,
        };
        to.map(|n| Item { win: self.win, id: n.id }.into()).ok_or(Error::empty())
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let mut w = RECT::default();
        unsafe { GetWindowRect(hwnd(self.win), &mut w)? };
        Ok(UiaRect { left: w.left as f64, top: w.top as f64, width: (w.right - w.left) as f64, height: (w.bottom - w.top) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win }.into())
    }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let zero = on_screen(self.win, Rect::default());
        let (x, y) = ((x - zero.left) as f32, (y - zero.top) as f32);
        let s = snap(self.win);
        // The groups come from the top layer down, and later places lie above earlier ones.
        let group = s.kids(0).find(|g| g.r.contains(x, y));
        let hit = group.map(|g| s.kids(g.id).rfind(|n| !n.hidden && n.r.contains(x, y)).unwrap_or(g));
        hit.map(|n| Item { win: self.win, id: n.id }.into()).ok_or(Error::empty())
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let s = snap(self.win);
        s.node(s.focus).map(|n| Item { win: self.win, id: n.id }.into()).ok_or(Error::empty())
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, ISelectionItemProvider, IRangeValueProvider, IValueProvider)]
struct Item {
    win: isize,
    id: usize,
}
impl Item {
    fn get<T>(&self, f: impl FnOnce(&Node) -> T) -> Result<T> {
        snap(self.win).node(self.id).map(f).ok_or_else(missing)
    }
    fn again(&self) -> Item {
        Item { win: self.win, id: self.id }
    }
    fn press(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, self.id, Ask::Press);
        Ok(())
    }
}
impl IRawElementProviderSimple_Impl for Item_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        let role = self.get(|n| n.role)?;
        match (p, role) {
            (UIA_InvokePatternId, Some(Role::Button | Role::Radio(_) | Role::Item(_))) => IInvokeProvider::from(self.again()).cast(),
            (UIA_TogglePatternId, Some(Role::Toggle(_))) => IToggleProvider::from(self.again()).cast(),
            (UIA_SelectionItemPatternId, Some(Role::Radio(_) | Role::Item(_))) => ISelectionItemProvider::from(self.again()).cast(),
            (UIA_RangeValuePatternId, Some(Role::Slider)) => IRangeValueProvider::from(self.again()).cast(),
            (UIA_ValuePatternId, Some(Role::Field)) => IValueProvider::from(self.again()).cast(),
            _ => nothing(),
        }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let focus = snap(self.win).focus == self.id;
        self.get(|n| match p {
            UIA_NamePropertyId => VARIANT::from(n.name.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(
                match n.role {
                    None if n.parent != 0 => UIA_TextControlTypeId,
                    None => UIA_GroupControlTypeId,
                    Some(Role::Item(_)) => UIA_ListItemControlTypeId,
                    Some(Role::Button) => UIA_ButtonControlTypeId,
                    Some(Role::Toggle(_)) => UIA_CheckBoxControlTypeId,
                    Some(Role::Radio(_)) => UIA_RadioButtonControlTypeId,
                    Some(Role::Slider) => UIA_SliderControlTypeId,
                    Some(Role::Field) => UIA_EditControlTypeId,
                }
                .0,
            ),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(n.role.is_some()),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focus),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsOffscreenPropertyId => VARIANT::from(n.hidden),
            UIA_HeadingLevelPropertyId if n.head => VARIANT::from(HeadingLevel2.0),
            UIA_IsPasswordPropertyId => VARIANT::from(n.secret),
            UIA_AutomationIdPropertyId => VARIANT::from(format!("{:x}", n.id).as_str()),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}
impl IRawElementProviderFragment_Impl for Item_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let s = snap(self.win);
        let me = s.node(self.id).ok_or_else(missing)?;
        let near = |by: isize| {
            let all: Vec<&Node> = s.kids(me.parent).collect();
            let i = all.iter().position(|n| n.id == me.id)?;
            all.get(i.checked_add_signed(by)?).copied()
        };
        let to = match d {
            NavigateDirection_Parent if me.parent == 0 => return Ok(Root { win: self.win }.into()),
            NavigateDirection_Parent => s.node(me.parent),
            NavigateDirection_NextSibling => near(1),
            NavigateDirection_PreviousSibling => near(-1),
            NavigateDirection_FirstChild => s.kids(me.id).next(),
            NavigateDirection_LastChild => s.kids(me.id).next_back(),
            _ => None,
        };
        to.map(|n| Item { win: self.win, id: n.id }.into()).ok_or(Error::empty())
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 2);
            for (i, v) in [UiaAppendRuntimeId as i32, self.id as i32].iter().enumerate() {
                SafeArrayPutElement(a, &(i as i32), v as *const i32 as _)?;
            }
            Ok(a)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.get(|n| on_screen(self.win, n.r))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        ask(self.win, self.id, Ask::Focus);
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win }.into())
    }
}
impl IInvokeProvider_Impl for Item_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}
impl IToggleProvider_Impl for Item_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        self.get(|n| if n.role == Some(Role::Toggle(true)) { ToggleState_On } else { ToggleState_Off })
    }
}
impl ISelectionItemProvider_Impl for Item_Impl {
    fn Select(&self) -> Result<()> {
        if !matches!(self.get(|n| n.role)?, Some(Role::Item(_))) {
            return self.press();
        }
        ask(self.win, self.id, Ask::Pick);
        Ok(())
    }
    fn AddToSelection(&self) -> Result<()> {
        ISelectionItemProvider_Impl::Select(self)
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Ok(())
    }
    fn IsSelected(&self) -> Result<BOOL> {
        self.get(|n| BOOL::from(matches!(n.role, Some(Role::Radio(true) | Role::Item(true)))))
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}
impl IRangeValueProvider_Impl for Item_Impl {
    fn SetValue(&self, v: f64) -> Result<()> {
        ask(self.win, self.id, Ask::Value((v / 100.0).clamp(0.0, 1.0) as f32));
        Ok(())
    }
    fn Value(&self) -> Result<f64> {
        self.get(|n| (n.value as f64 * 100.0).round())
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(100.0)
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        Ok(10.0)
    }
    fn SmallChange(&self) -> Result<f64> {
        Ok(5.0)
    }
}
impl IValueProvider_Impl for Item_Impl {
    fn SetValue(&self, v: &PCWSTR) -> Result<()> {
        ask(self.win, self.id, Ask::Text(unsafe { v.to_string()? }));
        Ok(())
    }
    fn Value(&self) -> Result<BSTR> {
        self.get(|n| BSTR::from(n.text.as_deref().unwrap_or_default()))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_lead_back_to_places() {
        let slots = [Slot::Sub, Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().chain(Island::ALL.iter().map(|i| Slot::Bar(*i))).chain(Piece::ALL.map(Slot::Low));
        for s in slots {
            for p in [Place::Chrome(0), Place::Chrome(7), Place::Body(0), Place::Body(900), Place::Rail(0), Place::Rail(27)] {
                assert_eq!(decode(encode(s, p)), Some((s, p)));
            }
        }
        assert_eq!(decode(0), None);
    }
}

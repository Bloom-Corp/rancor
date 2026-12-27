//! Add-ons: the page in the settings, and how their widgets look.
use super::settings::List;
use crate::addons::{face, wants, why, Ad};
use crate::state::*;
use crate::ui::{Kind, Ui};
use rancor_compose::{Align, TextStyle};
use rancor_core::addon::{Card, Name, View};
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};

/// What it is, what it wants, and the question.
fn asks(l: &mut List, c: &Card) {
    let st = l.ui.st;
    let had = st.cfg.addons.get(&c.id);
    l.section(&match had {
        Some(_) => format!("{} “{}”?", tr("Replace"), c.name),
        None => format!("{} “{}”?", tr("Add"), c.name),
    });
    let by = if c.by.is_empty() { String::new() } else { format!("{} {}", tr("By"), c.by) };
    l.note(&[c.about.as_str(), by.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n"));
    l.section(tr("What it may do"));
    let w = wants(c);
    if w.is_empty() {
        l.value(tr("It wants nothing: it can only think and show something"), "");
    }
    for (glyph, what) in w {
        l.told(glyph, &what);
    }
    l.buttons(tr("This and nothing else"), &places(c), &[(tr("No"), Act::AddOn(Ad::Leave)), (tr("Add"), Act::AddOn(Ad::Agree))]);
    l.note(tr("Windows keeps it from your files, the net and other programs. Whoever wrote it may still mean ill with what you give it"));
}
pub(super) fn page(l: &mut List) {
    let st = l.ui.st;
    let s = &st.addons;
    if let Some((c, _)) = &s.asks {
        return asks(l, c);
    }
    l.section(tr("Add-ons"));
    l.buttons(
        tr("Small programs others have written for Rancor"),
        tr("A widget, something in the ring or in search. One file each"),
        &[(tr("Write one…"), Act::AddOn(Ad::Begin)), (tr("Add…"), Act::AddOn(Ad::Choose))],
    );
    for (n, c) in &s.all {
        let n = *n;
        let had = st.cfg.addons.get(n.id());
        let name = face(n).1;
        let whole = had.is_some_and(|k| c.needs.within(&k.may));
        let sub = match s.wrong.get(&n) {
            _ if had.is_none() => tr("In the folder, but not added yet").to_string(),
            _ if !whole => tr("It wants more than you agreed to, so it rests").to_string(),
            Some(e) => e.clone(),
            None => c.about.clone(),
        };
        let look = Act::AddOn(Ad::Look(crate::addons::dir().join(format!("{}.js", n.id())).to_string_lossy().into_owned()));
        l.apart();
        if whole {
            l.switch(name, &sub, had.is_some_and(|k| k.on), Act::AddOn(Ad::Turn(n)));
        } else {
            l.button(name, &sub, tr("Look…"), look);
        }
        for (glyph, what) in wants(c) {
            l.told(glyph, &what);
        }
        let mut b = vec![(tr("Edit"), Act::AddOn(Ad::Edit(n))), (tr("Remove"), Act::AddOn(Ad::Remove(n)))];
        if whole && c.widget.is_some() && st.addon(n).is_some() {
            b.insert(0, (tr("Refresh"), Act::AddOn(Ad::Refresh(n))));
        }
        l.buttons(&places(c), if c.by.is_empty() { "" } else { &c.by }, &b);
    }
    for (name, b) in &s.bad {
        l.section(&format!("{name}.js"));
        l.value(why(*b), "");
    }
    l.note(tr("Each runs in a process of its own with little memory and little of the processor, starts when it is needed and ends right after. It has no way to your files, the net, other programs or the screen; for everything else it has to ask Rancor, which only allows what is listed here."));
}
/// Where it is to be found.
fn places(c: &Card) -> String {
    let mut v = vec![];
    if c.widget.is_some() {
        v.push(tr("Widget").to_string());
    }
    if let Some(r) = &c.ring {
        v.push(if r.files { tr("In the ring, for files").into() } else { tr("In the ring").into() });
    }
    if let Some(s) = &c.search {
        v.push(format!("{}: {} …", tr("Search"), s.word));
    }
    v.join(" · ")
}

const LINE: f32 = 21.0;
/// How high its widget is. One without lines is small and square.
pub fn small(st: &State, n: Name) -> bool {
    st.addons.card(n).and_then(|c| c.widget.as_ref()).is_none_or(|w| w.lines == 0)
}
pub fn height(st: &State, n: Name) -> f32 {
    let none = View::default();
    let v = st.addons.views.get(&n).unwrap_or(&none);
    let lines = st.addons.card(n).and_then(|c| c.widget.as_ref()).map_or(0, |w| w.lines as usize).min(v.lines.len());
    let part = |on: bool, h: f32| if on { h } else { 0.0 };
    (24.0
        + 22.0
        + part(!v.big.is_empty(), 36.0)
        + part(!v.small.is_empty(), 19.0)
        + part(v.part.is_some(), 16.0)
        + if lines > 0 { 5.0 + lines as f32 * LINE } else { 0.0 }
        + part(!v.buttons.is_empty(), 38.0))
    .max(76.0)
}
pub fn widget(ui: &mut Ui, r: Rect, n: Name) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let small = small(st, n);
    let (glyph, title) = face(n);
    let mut a = r.inset(13.0, 12.0);
    let mut head = a.cut_top(18.0);
    ui.p.icon(glyph, head.cut_left(14.0), 12.0, c.dim);
    head.cut_left(6.0);
    ui.text(title, head, 12.0, 400, c.dim);
    a.cut_top(4.0);
    let Some(v) = st.addons.views.get(&n) else {
        let t = st.addons.wrong.get(&n).map_or(tr("One moment…"), |e| e.as_str());
        return ui.p.text(t, a, TextStyle { wrap: true, ..Ui::style(12.0, 400, c.faint, Align::Left) });
    };
    // In a small one the buttons stand at the bottom, whatever else there is.
    if !v.buttons.is_empty() {
        let row = a.cut_bottom(30.0);
        let k = if small { v.buttons.len().min(2) } else { v.buttons.len() };
        for (q, (label, press)) in row.columns(k, 7.0).into_iter().zip(&v.buttons) {
            ui.button(q, None, label, Kind::Normal, Act::AddOn(Ad::Press(n, press.clone())));
        }
        a.cut_bottom(8.0);
    }
    if !v.big.is_empty() {
        let size = if small && v.big.chars().count() > 7 { 21.0 } else { 27.0 };
        ui.text(&v.big, a.cut_top(36.0), size, 600, c.text);
    }
    if !v.small.is_empty() {
        let two = small && ui.p.measure(&v.small, 12.0, 400) > a.w;
        let q = a.cut_top(if two { 34.0 } else { 19.0 });
        ui.p.text(&v.small, q, TextStyle { wrap: two, ..Ui::style(12.0, 400, c.dim, Align::Left) });
    }
    if let Some(p) = v.part {
        let q = a.cut_top(16.0);
        let bar = rect(q.x, q.cy() - 2.5, q.w, 5.0);
        ui.p.fill(bar, 2.5, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * p).max(5.0), 5.0), 2.5, c.accent);
    }
    if small {
        return;
    }
    a.cut_top(5.0);
    let most = st.addons.card(n).and_then(|c| c.widget.as_ref()).map_or(0, |w| w.lines as usize);
    for (left, right) in v.lines.iter().take(most) {
        let mut q = a.cut_top(LINE);
        if !right.is_empty() {
            let w = (ui.p.measure(right, 13.0, 600) + 2.0).min(q.w * 0.6);
            ui.right(right, q.cut_right(w), 13.0, 600, c.text);
            q.cut_right(8.0);
        }
        ui.text(left, q, 13.0, 400, if right.is_empty() { c.text } else { c.dim });
    }
}

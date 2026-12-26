//! Quick notes: all of them at the side, and the one that is open, which is a page to write on.
use crate::notes::Jot;
use crate::state::*;
use crate::ui::*;
use rancor_compose::{Block, Run};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::date::{minutes, Date};
use rancor_core::i18n::{capital, long_date, tr, weekday_short};
use rancor_core::notes::{Note, DONE, OPEN, POINT};
use rancor_core::rect;

const PAD: f32 = 16.0;
const LIST: f32 = 236.0;
const ROW: f32 = 56.0;
/// The letters, and those of the first line.
pub const TEXT: f32 = 14.0;
const TITLE: f32 = 22.0;
/// The boxes of what is to be done.
const BOX: f32 = 19.0;
/// Room around the text.
const SIDE: f32 = 26.0;
const TOP: f32 = 6.0;
const GOLD: Color = rgb(0xffcc00);

pub fn size(ctx: Ctx) -> (f32, f32) {
    (840.0_f32.min(ctx.w - 24.0), 600.0_f32.min(ctx.h - 90.0))
}
/// How the text looks: a large first line, points and boxes in colour, what is done crossed out.
pub fn runs(text: &str, c: &Palette) -> Vec<Run> {
    let mut v = vec![];
    let mut at = 0;
    for (n, line) in text.split('\n').enumerate() {
        let all = at..at + line.len();
        if n == 0 {
            v.push(Run { at: all.clone(), weight: Some(700), size: Some(TITLE), ..Default::default() });
        }
        let t = line.trim_start();
        let from = at + line.len() - t.len();
        // The boxes are painted, and only leave room here.
        for (mark, col) in [(OPEN, Color::BLACK.alpha(0.0)), (DONE, Color::BLACK.alpha(0.0)), (POINT, c.accent)] {
            if t.starts_with(mark) {
                let end = from + mark.len_utf8();
                v.push(Run { at: from..end, weight: Some(600), color: Some(col), size: (mark != POINT).then_some(BOX), ..Default::default() });
                if mark == DONE {
                    v.push(Run { at: (end + 1).min(all.end)..all.end, gone: true, color: Some(c.faint), ..Default::default() });
                }
            }
        }
        at = all.end + 1;
    }
    v
}
/// What to measure and paint for a text: both boxes are the same there. As long as the text itself.
pub fn shown(text: &str) -> String {
    text.replace(DONE, OPEN.encode_utf8(&mut [0; 4]))
}
/// The text as it is broken into lines. An empty page begins with a large letter.
pub fn block<'a>(text: &'a str, runs: &'a [Run], w: f32) -> Block<'a> {
    Block { text, size: if text.is_empty() { TITLE } else { TEXT }, weight: if text.is_empty() { 700 } else { 400 }, w, runs, lead: 1.22 }
}
/// When it was changed: the time today, the day this week, the date before that.
fn when(st: &State, at: i64) -> String {
    let (d, today) = (Date::of(at), st.today());
    if d == today {
        st.clock(minutes(at))
    } else if d > today.add(-6) {
        weekday_short(d.weekday()).to_string()
    } else {
        format!("{}.{:02}", d.d, d.m)
    }
}
fn name(n: &Note) -> &str {
    if n.empty() {
        tr("New note")
    } else {
        n.title().trim_start_matches([OPEN, DONE, POINT, ' '])
    }
}

pub fn draw(ui: &mut Ui, id: u64) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let mut left = a.cut_left(LIST + 2.0 * PAD).inset(PAD, PAD);
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut head = left.cut_top(34.0);
    ui.p.icon(g::EDIT, head.cut_right(30.0).center(30.0, 30.0), 15.0, c.accent);
    ui.spot(rect(head.right(), head.y + 2.0, 30.0, 30.0), tr("New note"), 15.0, Act::Jot(Jot::New)).tip = Some(format!("{}  Ctrl+N", tr("New note")));
    ui.text(tr("Notes"), head.inset(8.0, 0.0), 17.0, 600, c.text);
    left.cut_top(6.0);
    ui.field(left.cut_top(34.0), Field::Jots, tr("Search"), Some(g::SEARCH), 13.0);
    left.cut_top(10.0);
    let mut foot = left.cut_bottom(26.0);
    match &st.jot_gone {
        Some(n) => {
            let w = ui.p.measure(tr("Undo"), 12.0, 600) + 24.0;
            ui.button(foot.cut_right(w).center(w, 24.0), None, tr("Undo"), Kind::Normal, Act::Jot(Jot::Back));
            ui.text(&format!("{}: {}", tr("Deleted"), name(n)), foot.inset(8.0, 0.0), 12.0, 400, c.dim);
        }
        None => {
            let n = st.jots.0.iter().filter(|n| !n.empty()).count();
            ui.text(&format!("{}: {n}", tr("Notes")), foot.inset(8.0, 0.0), 12.0, 400, c.faint);
        }
    }
    left.cut_bottom(6.0);
    let found = st.jots.list(st.draft(Field::Jots));
    if found.is_empty() {
        ui.center(tr("Nothing found"), left.cut_top(60.0), 13.0, 400, c.faint);
    } else {
        ui.out.rail = Some((left, found.len() as f32 * ROW));
    }

    // The page.
    a.cut_top(PAD);
    let mut head = a.cut_top(34.0).inset(SIDE - 8.0, 0.0);
    a.cut_top(6.0);
    a.cut_bottom(14.0);
    ui.icon_button(head.cut_right(32.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    let Some(n) = st.jots.get(id) else { return };
    for (glyph, label, act) in [
        (g::DELETE, tr("Delete"), Jot::Delete(id)),
        (g::COPY, tr("Copy"), Jot::Copy(id)),
        (if n.pinned { g::UNPIN } else { g::PIN }, if n.pinned { tr("Unpin") } else { tr("Keep on top") }, Jot::Pin(id)),
        (g::TODO, tr("Checklist"), Jot::List),
    ] {
        ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), glyph, label, Act::Jot(act)).tip = Some(label.into());
    }
    let (d, t) = (Date::of(n.at), st.clock(minutes(n.at)));
    let day = if d == st.today() { tr("Today").to_string() } else { capital(&long_date(d)) };
    ui.text(&format!("{day}, {t}"), head.inset(8.0, 0.0), 12.0, 400, c.faint);
    let text = st.draft(Field::Jot);
    let marks = runs(text, &c);
    let h = ui.p.shared().lay(&block(&shown(text), &marks, a.w - 2.0 * SIDE)).map_or(0.0, |l| l.height()) + TOP + 40.0;
    // It grows by whole pieces, not with every line.
    let h = if h <= a.h { a.h } else { (h / 280.0).ceil() * 280.0 };
    ui.out.body = Some((a, h));
}

/// All notes, the last one touched on top.
pub fn rail(ui: &mut Ui, id: u64) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for n in st.jots.list(st.draft(Field::Jots)).into_iter().filter_map(|i| st.jots.get(i)) {
        let r = a.cut_top(ROW).inset(0.0, 1.0);
        let on = n.id == id;
        if on {
            ui.out.choice = Some((r, 13.0));
        }
        let rest = n.rest().replace([OPEN, DONE, POINT], "");
        let s = ui.spot(r, name(n), 13.0, Act::Open(What::Notes(n.id)));
        s.role = Role::Radio(on);
        s.detail = rest.clone();
        s.alt = Act::Open(What::Menu(Menu::Note(n.id)));
        if !ui.p.sees(r) {
            continue;
        }
        let mut q = r.inset(12.0, 0.0);
        let mut top = rect(q.x, q.y + 9.0, q.w, 18.0);
        if n.pinned {
            ui.p.icon(g::PIN, top.cut_right(14.0), 11.0, GOLD);
        }
        ui.text(name(n), top, 13.0, 600, if n.empty() { c.dim } else { c.text });
        q = rect(q.x, q.y + 28.0, q.w, 17.0);
        let t = when(st, n.at);
        let w = ui.p.measure(&t, 12.0, 500) + 8.0;
        ui.text(&t, q.cut_left(w), 12.0, 500, c.dim);
        ui.text(if rest.trim().is_empty() { tr("No more text") } else { rest.trim_start() }, q, 12.0, 400, c.faint);
    }
}

/// The text of the open one, with its caret and what is selected.
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let whole = ui.p.area();
    let a = rect(whole.x + SIDE, whole.y + TOP, whole.w - 2.0 * SIDE, whole.h - TOP);
    let empty = Default::default();
    let t = st.drafts.get(&Field::Jot).unwrap_or(&empty);
    let marks = runs(&t.text, &c);
    let s = ui.spot(whole, tr("Note"), 0.0, Act::Field(Field::Jot));
    s.role = Role::Field;
    s.glow = None;
    ui.out.edits.push((Field::Jot, a, TEXT));
    let text = shown(&t.text);
    let Some(l) = ui.p.shared().lay(&block(&text, &marks, a.w)) else { return };
    let (from, to) = t.selection();
    if from != to {
        for r in l.marks(from, to) {
            ui.p.fill(r.offset(a.x, a.y), 3.0, c.accent.alpha(0.32));
        }
    }
    if t.text.is_empty() {
        ui.text(tr("Title"), rect(a.x, a.y, a.w, TITLE * 1.4), TITLE, 700, c.faint);
    }
    ui.p.laid(&l, a.x, a.y, c.text);
    // The boxes can be ticked.
    let mut at = 0;
    for line in t.text.split('\n') {
        let space = line.chars().take_while(|c| c.is_whitespace()).count();
        if line.trim_start().starts_with([OPEN, DONE]) {
            let r = l.caret(at + space).offset(a.x, a.y);
            let done = line.trim_start().starts_with(DONE);
            let (x, y) = (r.x + 7.0, r.cy() + 1.0);
            if done {
                ui.p.circle(x, y, 8.0, c.accent);
                ui.p.icon(g::CHECK, rect(x - 8.0, y - 8.0, 16.0, 16.0), 9.5, c.on_accent);
            } else {
                ui.p.oval(rect(x - 7.3, y - 7.3, 14.6, 14.6), 1.4, c.faint);
            }
            let s = ui.spot(rect(x - 11.0, y - 11.0, 22.0, 22.0), line.trim_start(), 11.0, Act::Jot(Jot::Tick(at + space)));
            s.role = Role::Toggle(done);
        }
        at += line.chars().count() + 1;
    }
    if st.field == Some(Field::Jot) {
        let r = l.caret(t.caret);
        ui.out.caret = Some(rect(a.x + r.x, a.y + r.y + 1.0, 1.6, r.h - 2.0));
    }
}

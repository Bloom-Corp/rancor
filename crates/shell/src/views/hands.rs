//! Agents that use this computer: in the island, what they ask, and their page in the settings.
use super::bar::Flow;
use super::home::ago;
use super::live::{at_the_end, two, wide, GAP, RED};
use super::settings::List;
use crate::hands::{question, Ask, Den, Do, Guest, Say, Second, Tool, Wanted};
use crate::state::*;
use crate::ui::*;
use rancor_core::color::{rgb, Color};
use rancor_core::config::Config;
use rancor_core::gate::{FILES, ROOM};
use rancor_core::hands::{Risk, Way};
use rancor_core::i18n::tr;
use rancor_core::{rect, Rect};
use std::rc::Rc;

const AMBER: Color = rgb(0xff9f0a);
const BLUE: Color = rgb(0x0a84ff);
const INDIGO: Color = rgb(0x5e5ce6);
/// What a question needs.
pub const CARD: (f32, f32) = (444.0, 128.0);

/// A small sign with a hand in it; an amber dot while it waits for the user.
pub fn sign(ui: &mut Ui, r: Rect) {
    let crew = &ui.st.crew;
    let col = if crew.stopped { RED } else { INDIGO };
    ui.p.circle(r.cx(), r.cy(), r.h * 0.48, col);
    ui.p.icon(if crew.stopped { g::STOPPED } else { g::HAND }, r, r.h * if crew.stopped { 0.44 } else { 0.54 }, Color::WHITE);
    if !crew.wanted.is_empty() {
        ui.p.circle(r.right() - 1.5, r.y + 1.5, 4.0, Color::BLACK);
        ui.p.circle(r.right() - 1.5, r.y + 1.5, 2.8, AMBER);
    }
}
/// Where it works, in a word or two.
fn place(st: &State, g: &Guest) -> String {
    match g.app.as_str() {
        "" => g.doing.clone(),
        FILES => tr("Files").into(),
        ROOM => tr("In its room").into(),
        a if a.starts_with(rancor_core::gate::FOLDER) => tr("In its room").into(),
        a => st.app_name(a),
    }
}
pub fn small(f: &mut Flow, st: &State) {
    let c = f.c;
    let k = f.h - 6.0;
    f.gap(4.0);
    f.add(k, |ui, r| sign(ui, r.center(k, k)));
    f.gap(8.0);
    let (text, col) = if let Some(w) = st.crew.wanted.front() {
        (tr("{a} asks").replace("{a}", &w.agent), AMBER)
    } else if st.crew.stopped {
        (tr("Agents are stopped").to_string(), RED)
    } else {
        match st.crew.busy().first() {
            Some(g) => (format!("{} · {}", g.name, place(st, g)), c.text),
            None => return,
        }
    };
    let w = f.sh.measure(&text, 13.0, 600, None).0.ceil().min(230.0) + 1.0;
    f.add(w, |ui, r| ui.text(&text, r, 13.0, 600, col));
    f.gap(11.0);
}
/// What tells one content from another.
pub fn key(st: &State) -> String {
    let c = &st.crew;
    match (c.wanted.front(), c.busy().first()) {
        (Some(w), _) => format!("ask{}{}{}", w.n, w.app, w.say),
        _ if c.stopped => "halt".into(),
        (_, Some(g)) => format!("hand{}{}", g.n, g.window),
        _ => String::new(),
    }
}

fn face(ui: &mut Ui, app: &str, r: Rect) {
    match app {
        FILES => ui.p.icon(g::FOLDER, r, r.h * 0.8, ui.c.text),
        "" | ROOM => sign(ui, r),
        a if a.starts_with(rancor_core::gate::FOLDER) => ui.p.icon(g::FOLDER, r, r.h * 0.8, ui.c.text),
        a => ui.picture(&IconRef::App(a.into()), r),
    }
}
fn answers(w: &Wanted) -> Vec<(&'static str, Say, Option<Color>)> {
    match &w.what {
        Ask::Thing(r) => vec![(tr("No"), Say::No, None), (tr("Yes, this once"), Say::Once, Some(if *r == Risk::Delete { RED } else { BLUE }))],
        _ => vec![(tr("No"), Say::No, None), (tr("Always"), Say::Always, None), (tr("This time"), Say::Once, Some(BLUE))],
    }
}
/// A day, unless it is this one, and the time.
fn moment(st: &State, utc: i64) -> String {
    let at = utc + st.now - super::bar::utc(st);
    let (day, time) = (super::messages::when(st, at), st.clock(at.rem_euclid(86_400) / 60));
    if day == time {
        time
    } else {
        format!("{day} {time}")
    }
}
/// A question, with everything that is needed to answer it.
pub fn ask(ui: &mut Ui, r: Rect, w: &Wanted) {
    let c = ui.c;
    let mut a = r.inset(4.0, 0.0);
    let mut low = a.cut_bottom(34.0);
    a.cut_bottom(12.0);
    let pic = a.cut_left(44.0);
    face(ui, &w.app, rect(pic.x, pic.y + 4.0, 44.0, 44.0));
    a.cut_left(14.0);
    ui.text(&question(w), rect(a.x, a.y + 2.0, a.w, 20.0), 15.0, 600, c.text);
    let warn = match &w.what {
        Ask::Folder(f) => Some((f.clone(), c.dim)),
        _ if !w.place.is_empty() => Some((w.place.clone(), c.dim)),
        _ if w.anything => Some((tr("Whoever may write there can do anything on this computer").into(), AMBER)),
        _ => None,
    };
    ui.text(&w.say, rect(a.x, a.y + 24.0, a.w, 18.0), 13.0, 400, c.dim);
    if let Some((s, col)) = warn {
        ui.text(&s, rect(a.x, a.y + 42.0, a.w, 17.0), 12.0, 400, col);
    } else if st_more(ui) > 0 {
        ui.text(&format!("+{}", st_more(ui)), rect(a.x, a.y + 42.0, a.w, 17.0), 12.0, 600, c.faint);
    }
    let all = answers(w);
    let wide = (low.w - GAP * (all.len() - 1) as f32) / all.len() as f32;
    for (label, say, back) in all {
        let b = low.cut_left(wide);
        low.cut_left(GAP);
        ui.p.fill(b, b.h / 2.0, back.unwrap_or(c.track));
        ui.center(label, b, 13.0, 600, if back.is_some() { Color::WHITE } else { c.text });
        ui.spot(b, label, b.h / 2.0, Act::Hands(Do::Answer(say, w.id))).detail = question(w);
    }
}
fn st_more(ui: &Ui) -> usize {
    ui.st.crew.wanted.len().saturating_sub(1)
}

/// In the large place of the island: the window it works in, and how to stop it.
pub fn main(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut a = r.inset(14.0, 14.0);
    if st.crew.stopped {
        let mut top = a.cut_top(44.0);
        let pic = top.cut_left(34.0);
        sign(ui, pic.center(32.0, 32.0));
        top.cut_left(12.0);
        two(ui, top, tr("Agents are stopped"), tr("They touch nothing until you let them go on"), c.dim);
        let b = a.cut_bottom(34.0);
        return wide(ui, b, g::PLAY, tr("Let them go on"), Color::WHITE, INDIGO, Act::Hands(Do::Halt(false)));
    }
    let busy = st.crew.busy();
    let Some(x) = busy.first() else { return };
    let pic = a.cut_left(148.0);
    a.cut_left(14.0);
    let there = x.window != 0 && st.wins.iter().any(|w| w.hwnd == x.window && !w.minimized);
    if there {
        // As it looks at this moment, without its getting in the way.
        let k = rancor_platform::wins::shape(x.window);
        let (w, h) = if k > pic.w / pic.h { (pic.w, pic.w / k) } else { (pic.h * k, pic.h) };
        let shot = pic.center(w, h);
        ui.p.fill(shot, 9.0, c.track);
        ui.out.thumbs.push((x.window, shot));
        ui.spot(shot, &place(st, x), 9.0, Act::Window(x.window));
    } else {
        match st.crew.sight.as_ref().filter(|s| Some(s.0) == x.screen && x.app == ROOM) {
            Some((_, b)) => {
                let shot = pic.center(pic.w, pic.w / 1.6);
                ui.p.image(b, shot, 9.0, 1.0);
                ui.p.stroke(shot, 9.0, 1.0, c.line);
            }
            None => {
                ui.p.fill(pic, 14.0, c.track);
                face(ui, &x.app, pic.center(52.0, 52.0));
            }
        }
        if let Some(n) = x.screen {
            ui.spot(pic, tr("Look at its screen"), 14.0, Act::Hands(Do::Watch(n)));
        }
    }
    ui.text(&x.name, rect(a.x, a.y, a.w, 20.0), 15.0, 600, c.text);
    let more = busy.len() - 1;
    let at = if more > 0 { format!("{} · +{more}", place(st, x)) } else { place(st, x) };
    ui.text(&at, rect(a.x, a.y + 20.0, a.w, 17.0), 12.0, 600, if c.dark { INDIGO.mix(Color::WHITE, 0.4) } else { INDIGO });
    ui.para(&rancor_core::hands::trim(&x.doing, 64), rect(a.x, a.y + 39.0, a.w, 34.0), 12.0, c.dim);
    let mut low = a.cut_bottom(32.0);
    if let Some(n) = x.screen.filter(|_| x.app == ROOM) {
        let half = (low.w - GAP) / 2.0;
        // A long word for stopping takes the room, and the other button keeps its sign.
        let tight = ui.p.measure(tr("Stop"), 13.0, 600).max(ui.p.measure(tr("Look"), 13.0, 600)) + 32.0 > half;
        let l = low.cut_left(if tight { low.h } else { half });
        low.cut_left(GAP);
        if tight {
            ui.p.fill(l, l.h / 2.0, c.track);
            ui.p.icon(g::SCREEN, l, 13.5, c.text);
            ui.spot(l, tr("Look"), l.h / 2.0, Act::Hands(Do::Watch(n)));
        } else {
            wide(ui, l, g::SCREEN, tr("Look"), c.text, c.track, Act::Hands(Do::Watch(n)));
        }
    }
    wide(ui, low, g::STOPPED, tr("Stop"), RED, RED.alpha(0.2), Act::Hands(Do::Halt(true)));
}
/// Beside something else.
pub fn tile(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.crew.stopped {
        let a = at_the_end(ui, a, Ok(g::PLAY), Color::WHITE, INDIGO, tr("Let them go on"), Act::Hands(Do::Halt(false)));
        return two(ui, a, tr("Agents are stopped"), "Win+Esc", c.dim);
    }
    let busy = st.crew.busy();
    let Some(x) = busy.first() else { return };
    let a = at_the_end(ui, a, Ok(g::STOPPED), Color::WHITE, RED, tr("Stop"), Act::Hands(Do::Halt(true)));
    two(ui, a, &x.name, &place(st, x), c.dim);
}

// In the settings.

fn change(f: impl Fn(&mut Config) + 'static) -> Act {
    Act::Set(Rc::new(f))
}
pub(super) fn page(l: &mut List) {
    let st = l.ui.st;
    let h = &st.cfg.hands;
    let chat = |s: &str| Act::Own(crate::files::Which::Chat, s.into());
    match crate::files::chat::ready() {
        Some(m) => l.button(tr("Assistant"), &m.name(), tr("Open"), chat("")),
        None => l.button(tr("Assistant"), tr("Ask something, or let it do something for you. It is off until you choose who thinks for it"), tr("Set up"), chat("")),
    }
    l.section(tr("Agents on this computer"));
    l.toggle(tr("Agents may ask to use this computer"), tr("They press and type only in the programs you allow"), h.on, |c| c.hands.on ^= true);
    if !h.on {
        return l.note(tr("They never get to passwords, sign-ins or the questions of Windows. Win+Esc stops them all."));
    }
    if let Some(w) = st.crew.wanted.front() {
        let all: Vec<(&str, Act)> = answers(w).into_iter().map(|(label, s, _)| (label, Act::Hands(Do::Answer(s, w.id)))).collect();
        l.buttons(&question(w), &w.say, &all);
    }
    if st.crew.stopped {
        l.button(tr("Agents are stopped"), tr("They touch nothing until you let them go on"), tr("Let them go on"), Act::Hands(Do::Halt(false)));
    } else if !st.crew.guests.is_empty() {
        let names: Vec<String> = st.crew.guests.iter().map(|g| format!("{} ({})", g.name, g.folder.trim_end_matches('\\').rsplit('\\').next().unwrap_or(""))).collect();
        l.button(tr("Here now"), &names.join(", "), tr("Stop"), Act::Hands(Do::Halt(true)));
    }
    l.toggle(tr("They may change the settings of the computer"), tr("Sound, brightness, quiet, timers and profiles"), h.computer, |c| c.hands.computer ^= true);
    l.note(tr("What they read goes only to the agent you use. They never get to passwords, sign-ins or the questions of Windows. Win+Esc stops them all."));

    l.section(tr("Connect"));
    for (t, name) in [(Tool::Claude, "Claude Code"), (Tool::Codex, "Codex")] {
        match st.crew.linked.get(&t) {
            None => _ = l.row(name, "…", 0.0),
            Some(None) => _ = l.row(name, tr("Not on this PC"), 0.0),
            Some(Some(true)) => l.button(name, tr("Knows Rancor. It counts from its next start"), tr("Disconnect"), Act::Hands(Do::Link(t, false))),
            Some(Some(false)) => l.button(name, tr("Also when it runs inside T3 Code"), tr("Connect"), Act::Hands(Do::Link(t, true))),
        }
    }
    l.button(tr("Something else"), tr("For every program that knows MCP: put these lines into its settings"), tr("Copy"), Act::Hands(Do::CopyLine));

    l.section(tr("Programs"));
    if h.apps.is_empty() {
        l.note(tr("You are asked the first time an agent wants to use one. What you answer with Always stands here."));
    }
    for r in &h.apps {
        let id = r.app.clone();
        let to = |w: Way| {
            let id = id.clone();
            change(move |c| {
                if w == Way::Ask {
                    c.hands.apps.retain(|r| r.app != id);
                } else if let Some(r) = c.hands.apps.iter_mut().find(|r| r.app == id) {
                    r.way = w;
                }
            })
        };
        let all = [(tr("Use it"), Way::Use), (tr("Only look"), Way::Look), (tr("Never"), Way::Never), (tr("Ask me again"), Way::Ask)].map(|(n, w)| (n.to_string(), r.way == w, to(w)));
        l.menu(&r.name, "", &all);
        if r.way == Way::Use {
            let id = r.app.clone();
            l.switch(
                tr("Ask before it sends, buys or deletes something there"),
                "",
                !r.free,
                change(move |c| {
                    if let Some(r) = c.hands.apps.iter_mut().find(|r| r.app == id) {
                        r.free ^= true;
                    }
                }),
            );
        }
    }

    l.section(tr("A room of their own"));
    match &st.crew.den {
        Den::None => l.button(
            tr("Not there yet"),
            tr("A Linux of their own in WSL, with a browser and a screen for every agent. They work there without touching your files or your mouse. It takes about 5 GB and some ten minutes"),
            tr("Set up"),
            Act::Hands(Do::MakeRoom),
        ),
        Den::Making(0, what) if !what.is_empty() => _ = l.row(what, "", 0.0),
        Den::Making(n, what) => _ = l.row(&format!("{}… {}", tr("Setting it up"), if *n > 0 { format!("{n}%") } else { String::new() }), what, 0.0),
        Den::Failed(e) => {
            let why = match e.as_str() {
                "wsl" => tr("Windows has no WSL yet. Open a terminal, write wsl --install, and restart the computer").to_string(),
                "ubuntu" => tr("Ubuntu could not be fetched. Is there internet, and room on the disk?").to_string(),
                e => rancor_core::hands::trim(e, 160),
            };
            l.button(tr("That did not work"), &why, tr("Again"), Act::Hands(Do::MakeRoom));
        }
        Den::There(size) => {
            l.toggle(tr("Agents may work in it"), &format!("{} {}", bytes(*size), tr("on your disk. It sleeps while nobody is in it")), h.room, |c| c.hands.room ^= true);
            // T3 Code has a line of its own below.
            let own = |g: &Guest| st.crew.second != Second::Off && g.name == "T3 Code";
            for g in st.crew.guests.iter().filter(|g| !own(g)) {
                if let Some(n) = g.screen {
                    l.button(&g.name, tr("Has a screen in the room"), tr("Look"), Act::Hands(Do::Watch(n)));
                }
            }
            for f in &h.folders {
                let name = f.rsplit('\\').next().unwrap_or(f);
                l.button(name, f, tr("Remove"), Act::Hands(Do::Unshare(f.clone())));
            }
            l.button(tr("Open a folder in it"), tr("Nothing else of your disk can be seen from there"), tr("Choose"), Act::Hands(Do::Share));
            let t3 = tr("T3 Code in the room");
            match &st.crew.second {
                Second::On => {
                    let mut all = vec![(tr("Pair"), Act::Hands(Do::Pair))];
                    if let Some(n) = st.crew.guests.iter().find(|g| own(g)).and_then(|g| g.screen) {
                        all.push((tr("Look"), Act::Hands(Do::Watch(n))));
                    }
                    all.push((tr("Stop"), Act::Hands(Do::Second(false))));
                    l.buttons(t3, tr("It runs, with your folders as its projects. Sign in to Claude or Codex there once"), &all);
                }
                Second::Starting => _ = l.row(t3, tr("It is starting. The first time that takes a few minutes"), 0.0),
                s => {
                    let sub = match s {
                        Second::Failed(e) => rancor_core::hands::trim(e, 160),
                        _ => tr("A second computer for the T3 Code on Windows. Its first start fetches about 2 GB").to_string(),
                    };
                    l.button(t3, &sub, tr("Start"), Act::Hands(Do::Second(true)));
                }
            }
            let mut back: Vec<(String, bool, Act)> = vec![(tr("As it is now").into(), true, Act::None)];
            back.extend(st.crew.copies.iter().map(|c| (format!("{} · {}", moment(st, c.0), bytes(c.1)), false, Act::Hands(Do::BackTo(c.0)))));
            back.push((tr("Keep a copy now").into(), false, Act::Hands(Do::KeepRoom)));
            l.menu(tr("Go back to a copy"), tr("Rancor keeps one before agents start to work there. Your own folders are not in it"), &back);
            l.button(tr("Bring it up to date"), tr("Its browser, its tools and its Ubuntu. Whoever works in it has to start again"), tr("Update"), Act::Hands(Do::MakeRoom));
            let sure: Vec<(String, bool, Act)> = vec![(tr("Keep it").into(), true, Act::None), (tr("Remove it and everything in it").into(), false, Act::Hands(Do::DropRoom))];
            l.menu(tr("Remove the room"), "", &sure);
        }
    }

    l.section(tr("What they did"));
    if st.crew.deeds.is_empty() {
        l.note(tr("Everything an agent does on this computer is written down here, and stays on it."));
    } else {
        for d in st.crew.deeds.iter().rev().take(12) {
            let place = match d.app.as_str() {
                "" => String::new(),
                FILES => tr("Files").into(),
                ROOM => tr("Room").into(),
                a => st.app_name(a),
            };
            let who = [d.agent.as_str(), place.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            let when = ago(st, d.at);
            let sub = if d.ok { format!("{who} · {when}") } else { format!("{who} · {when} · {}", tr("did not work")) };
            l.row(&d.say, sub.trim_start_matches(" · "), 0.0);
        }
        l.button(tr("All of it"), "", tr("Show"), Act::Hands(Do::ShowLog));
    }
}

//! The panel of the profiles: which one is on, and what it is good to have at hand while it is.
use super::bar::{load_color, percent};
use super::settings::List;
use crate::profile::glyph;
use crate::ring::tr_name;
use crate::state::*;
use crate::ui::*;
use rancor_core::agents::Phase;
use rancor_core::config::{Config, Glass, Size};
use rancor_core::i18n::tr;
use rancor_core::order::Order as _;
use rancor_core::profile::{Auto, For, Power, Profile, Voices};
use rancor_core::rect;
use rancor_core::repo::Repo;
use rancor_core::ring::Tool;
use rancor_core::Rect;
use rancor_platform::ports::Port;
use rancor_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const COLS: usize = 4;
const TILE: f32 = 66.0;
const GAP: f32 = 8.0;
const LINE: f32 = 48.0;
const GAMES: usize = 8;
/// Programs that start games, by the names they have in the start menu.
const STARTERS: [&str; 7] = ["Steam", "Epic Games Launcher", "Xbox", "GOG GALAXY", "Battle.net", "EA", "Ubisoft Connect"];

type Tile = (char, String, Option<bool>, Act);
enum Block {
    Head(&'static str),
    Say(String),
    Tiles(Vec<Tile>),
    /// Start, end, title, place, and whether it is only tomorrow.
    Event(i64, i64, String, String, bool),
    Apps(Vec<String>),
    Modes(Mode),
    Load,
    Port(Port),
    Repo(Repo),
    Agent(String, String, bool, String),
    Button(char, &'static str, Act),
}
impl Block {
    fn height(&self) -> f32 {
        match self {
            Block::Head(_) => 34.0,
            Block::Say(_) => 38.0,
            Block::Tiles(t) => t.len().div_ceil(COLS) as f32 * (TILE + GAP),
            Block::Event(..) | Block::Port(_) | Block::Repo(_) | Block::Agent(..) => LINE,
            Block::Apps(v) => v.len().div_ceil(COLS) as f32 * 84.0,
            Block::Modes(_) => 40.0 + GAP,
            Block::Load => 58.0 + GAP,
            Block::Button(..) => 34.0 + GAP,
        }
    }
}

fn quiet(st: &State) -> Tile {
    (g::BELL, tr("Quiet").into(), Some(st.cfg.alerts.do_not_disturb || st.hush.is_some()), Act::Quiet)
}
fn awake(st: &State) -> Tile {
    (g::CUP, tr("Stay awake").into(), Some(st.awake.is_some()), Act::Awake(if st.awake.is_some() { None } else { Some(i64::MAX) }))
}
fn dim(st: &State) -> Tile {
    (g::DIM, tr("Dim the rest").into(), Some(st.cfg.tiles.dim), Act::Dim)
}
fn focus(st: &State) -> Tile {
    let on = st.timer.as_ref().is_some_and(|t| t.focus);
    (g::FOCUS, tr("Focus").into(), Some(on), if on { Act::TimerStop } else { Act::Focus })
}
/// What starts games, then the games themselves, those played lately first.
fn games(st: &State) -> Vec<String> {
    let mut v: Vec<&str> = STARTERS.iter().filter_map(|n| st.apps.iter().find(|a| a.name == *n)).map(|a| a.id.as_str()).collect();
    let mut games: Vec<_> = st.apps.iter().filter(|a| a.id.starts_with("steam:")).collect();
    games.order_key(|a| (st.lately.iter().position(|l| *l == a.id).unwrap_or(usize::MAX), a.name.to_lowercase()));
    v.extend(games.iter().map(|a| a.id.as_str()));
    v.truncate(GAMES);
    v.into_iter().map(String::from).collect()
}
/// What is still to come today; or else what tomorrow begins with.
fn next(st: &State) -> Vec<Block> {
    let ev = |late: bool| move |(a, b, title, place, _): (i64, i64, String, String, Option<usize>)| Block::Event(a, b, title, place, late);
    let v: Vec<_> = st.agenda(st.today()).into_iter().filter(|e| e.1.max(e.0) > st.now).take(3).map(ev(false)).collect();
    if v.is_empty() {
        return st.agenda(st.today().add(1)).into_iter().take(2).map(ev(true)).collect();
    }
    v
}

fn blocks(st: &State) -> Vec<Block> {
    let kind = st.profile.as_ref().map(|p| p.0);
    let mut v = vec![];
    match kind {
        Some(For::Work) => {
            v.push(Block::Head(tr("Coming up")));
            let n = next(st);
            if n.is_empty() {
                v.push(Block::Say(tr("Nothing planned").into()));
            }
            v.extend(n);
            v.push(Block::Head(tr("Who may interrupt")));
            v.push(Block::Say(if st.cfg.alerts.do_not_disturb || st.hush.is_some() {
                tr("Nobody").into()
            } else if st.cfg.alerts.only.is_empty() {
                tr("Everybody").into()
            } else {
                st.cfg.alerts.only.iter().map(|id| st.app_name(id)).collect::<Vec<_>>().join(", ")
            }));
            v.push(Block::Tiles(vec![quiet(st), dim(st), focus(st), awake(st)]));
        }
        Some(For::Gaming) => {
            let all = games(st);
            if !all.is_empty() {
                v.push(Block::Head(tr("Games")));
                v.push(Block::Apps(all));
            }
            v.push(Block::Load);
            if let Some(m) = st.mode {
                v.push(Block::Modes(m));
            }
            if st.replay {
                v.push(Block::Button(g::VIDEO, tr("Keep the last 30 seconds"), Act::Replay));
            }
            let free = !st.cfg.keys.no_win;
            let film = st.film.is_some();
            v.push(Block::Tiles(vec![
                (g::KEYBOARD, tr("No Win key").into(), Some(!free), Act::Set(Rc::new(move |c| c.keys.no_win = free))),
                quiet(st),
                awake(st),
                (if film { g::STOPPED } else { g::VIDEO }, if film { tr("Stop") } else { tr("Record") }.into(), Some(film), Act::Film),
            ]));
        }
        Some(For::Dev) => {
            v.push(Block::Load);
            let busy: Vec<_> = st.agents.iter().flatten().filter(|a| a.phase.waits() || a.phase == Phase::Working).take(3).collect();
            if !busy.is_empty() {
                v.push(Block::Head(tr("Agents")));
                v.extend(busy.into_iter().map(|a| Block::Agent(a.title.clone(), a.project.clone(), a.phase.waits(), a.id.clone())));
            }
            v.push(Block::Head(tr("Code")));
            if st.dev.repos.is_empty() {
                v.push(Block::Say(tr("Add your folder with code to what opens with this profile").into()));
            }
            v.extend(st.dev.repos.iter().cloned().map(Block::Repo));
            v.push(Block::Head(tr("Waiting for connections")));
            if st.dev.ports.is_empty() {
                v.push(Block::Say(tr("Nothing").into()));
            }
            v.extend(st.dev.ports.iter().cloned().map(Block::Port));
            v.push(Block::Head(tr("Tools")));
            v.push(Block::Tiles(vec![(g::PROMPT, tr("Terminal").into(), None, Act::Terminal(String::new())), (g::CODE, tr("Tidy JSON").into(), None, Act::Tidy), quiet(st), awake(st)]));
        }
        _ => {
            if kind.is_none() {
                v.push(Block::Say(tr("What a profile changes goes back when you leave it").into()));
            }
            v.push(Block::Tiles(vec![quiet(st), dim(st), focus(st), awake(st)]));
            v.push(Block::Tiles(vec![
                (g::EDIT, tr("Draw").into(), None, Act::Sketch),
                (g::SHELF, tr("Shelf").into(), None, Act::Basket),
                (g::PICTURE, tr("Screenshot").into(), None, Act::Snap(Default::default())),
                (g::MORE, tr("Ring").into(), None, Act::Ring),
            ]));
        }
    }
    if let Some(p) = st.profile.as_ref().and_then(|p| st.cfg.profiles.named(&p.1)) {
        if !p.open.is_empty() {
            v.push(Block::Button(g::OPEN, tr("Open everything that belongs to it"), Act::Together));
        }
    }
    v
}
fn chips(st: &State) -> f32 {
    st.cfg.profiles.all.len().div_ceil(COLS) as f32 * (TILE + GAP)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = PAD * 2.0 + 40.0 + chips(st) + blocks(st).iter().map(Block::height).sum::<f32>() - GAP + 4.0;
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(32.0);
    a.cut_top(8.0);
    ui.icon_button(h.cut_right(32.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Profiles)));
    ui.text(tr("Profiles"), h.inset(4.0, 0.0), 17.0, 650, ui.c.text);
    let on = st.profile.as_ref().map(|p| p.1.as_str());
    let all = st.cfg.profiles.all.iter().map(|p| (glyph(p.kind), tr_name(&p.name).to_string(), Some(on == Some(p.name.as_str())), Act::Profile(p.name.clone())));
    tiles(ui, &mut a, all.collect());
    a.h += GAP - 4.0;
    ui.out.body = Some((a, blocks(st).iter().map(Block::height).sum::<f32>()));
}

fn tiles(ui: &mut Ui, a: &mut Rect, all: Vec<Tile>) {
    for row in all.chunks(COLS) {
        for ((glyph, name, on, act), r) in row.iter().zip(a.cut_top(TILE).columns(COLS, GAP)) {
            super::quick::small(ui, r, *glyph, name, *on, act.clone());
        }
        a.cut_top(GAP);
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for b in blocks(st) {
        let mut r = a.cut_top(b.height());
        // Two lines of text next to each other's sign.
        let two = |ui: &mut Ui, r: Rect, top: &str, sub: &str, hot: bool| {
            ui.text(top, rect(r.x, r.cy() - 18.0, r.w, 19.0), 13.0, 600, c.text);
            ui.text(sub, rect(r.x, r.cy() + 1.0, r.w, 16.0), 12.0, 400, if hot { c.warn } else { c.dim });
        };
        match b {
            Block::Head(t) => ui.text(t, rect(r.x + 4.0, r.y + 8.0, r.w - 8.0, 22.0), 13.0, 600, c.dim),
            Block::Say(t) => ui.text(&t, rect(r.x + 4.0, r.y, r.w - 8.0, 30.0), 13.0, 400, c.dim),
            Block::Tiles(t) => tiles(ui, &mut r, t),
            Block::Event(from, to, title, place, late) => {
                let r = r.inset(0.0, 2.0);
                ui.card(r);
                let mut q = r.inset(13.0, 0.0);
                let now = from <= st.now;
                ui.p.fill(rect(q.x, r.y + 10.0, 3.0, r.h - 20.0), 1.5, if now { c.good } else { c.accent });
                q.cut_left(13.0);
                let all_day = to - from >= rancor_core::date::DAY;
                let time = |t: i64| st.clock(rancor_core::date::minutes(t));
                let mut sub = match (all_day, to > from) {
                    (true, _) => tr("All day").to_string(),
                    (_, true) => format!("{} – {}", time(from), time(to)),
                    _ => time(from),
                };
                if late {
                    sub = format!("{}, {sub}", tr("Tomorrow"));
                }
                if !place.is_empty() {
                    sub = format!("{sub} · {place}");
                }
                let wait = from - st.now;
                if !late && !all_day && (1..3600).contains(&wait) {
                    let s = tr("in {}").replace("{}", &rancor_core::date::span(wait));
                    let w = ui.p.measure(&s, 12.0, 600) + 4.0;
                    ui.right(&s, q.cut_right(w), 12.0, 600, c.accent);
                    q.cut_right(8.0);
                }
                two(ui, q, &title, &sub, false);
                ui.spot(r, &format!("{title}, {sub}"), 13.0, Act::Open(if st.mac() { What::Centre } else { What::Home }));
            }
            Block::Apps(all) => {
                for row in all.chunks(COLS) {
                    for (id, r) in row.iter().zip(r.cut_top(84.0).columns(COLS, GAP)) {
                        let q = r.inset(0.0, 2.0);
                        let name = st.app_name(id);
                        ui.spot(q, &name, 16.0, Act::Launch(id.clone()));
                        ui.picture(&IconRef::App(id.clone()), rect(q.cx() - 21.0, q.y + 8.0, 42.0, 42.0));
                        ui.center(&name, rect(q.x + 2.0, q.bottom() - 25.0, q.w - 4.0, 18.0), 11.5, 400, c.text);
                    }
                }
            }
            Block::Modes(m) => {
                let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (super::quick::mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
                ui.segments(rect(r.x, r.y, r.w, 40.0), &items);
            }
            Block::Load => {
                let s = &st.stats;
                let used = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
                for (r, (name, v)) in rect(r.x, r.y, r.w, 58.0).columns(2, GAP).into_iter().zip([(tr("Processor"), s.cpu), (tr("Memory"), used)]) {
                    ui.card(r);
                    let mut q = r.inset(13.0, 0.0);
                    let ring = q.cut_left(32.0);
                    ui.p.ring(ring.cx(), ring.cy(), 14.0, 4.0, v, load_color(&c, v), c.track);
                    q.cut_left(11.0);
                    ui.text(&percent(v), rect(q.x, q.cy() - 18.0, q.w, 20.0), 15.0, 600, c.text);
                    ui.text(name, rect(q.x, q.cy() + 2.0, q.w, 16.0), 12.0, 400, c.dim);
                }
            }
            Block::Port(p) => {
                let r = r.inset(0.0, 2.0);
                ui.card(r);
                let mut q = r.inset(12.0, 0.0);
                ui.picture(&IconRef::App(p.exe.clone()), q.cut_left(26.0).center(24.0, 24.0));
                q.cut_left(11.0);
                let name = st.app_name(&p.exe);
                let at = format!("localhost:{}", p.port);
                let stop = ui.icon_button(q.cut_right(30.0).center(28.0, 28.0), g::STOP, &format!("{}: {name}", tr("Stop")), Act::StopPort(p.port, p.pid));
                stop.tip = Some(tr("Stop").into());
                ui.icon_button(q.cut_right(30.0).center(28.0, 28.0), g::GLOBE, &format!("{}: {at}", tr("Open in the browser")), Act::Url(format!("http://{at}")));
                q.cut_right(6.0);
                two(ui, q, &at, &if p.here { name } else { format!("{name} · {}", tr("open to the network")) }, false);
            }
            Block::Repo(p) => {
                let r = r.inset(0.0, 2.0);
                ui.card(r);
                ui.spot(r, &p.name, 13.0, Act::Url(p.path.clone()));
                let mut q = r.inset(12.0, 0.0);
                ui.p.icon(g::CODE, q.cut_left(26.0), 15.0, c.accent);
                q.cut_left(11.0);
                ui.icon_button(q.cut_right(30.0).center(28.0, 28.0), g::PROMPT, &format!("{}: {}", tr("Terminal"), p.name), Act::Terminal(p.path.clone()));
                q.cut_right(6.0);
                let mut sub = if p.branch.is_empty() { tr("No branch").to_string() } else { p.branch.clone() };
                for (n, s) in [(p.ahead, '↑'), (p.behind, '↓')] {
                    if n > 0 {
                        sub += &format!("  {s}{n}");
                    }
                }
                sub += &match p.changed {
                    0 => format!(" · {}", tr("nothing changed")),
                    n => format!(" · {}", tr("changed files: {}").replace("{}", &n.to_string())),
                };
                two(ui, q, &p.name, &sub, false);
            }
            Block::Agent(title, project, waits, id) => {
                let r = r.inset(0.0, 2.0);
                ui.card(r);
                ui.spot(r, &title, 13.0, Act::Agent(id));
                let mut q = r.inset(12.0, 0.0);
                ui.p.circle(q.cut_left(26.0).cx(), r.cy(), 4.5, if waits { c.warn } else { c.good });
                q.cut_left(11.0);
                two(ui, q, &title, &if waits { format!("{} · {project}", tr("Waits for you")) } else { format!("{} · {project}", tr("Working")) }, waits);
            }
            Block::Button(glyph, t, act) => {
                ui.button(rect(r.x, r.y, r.w, 34.0), Some(glyph), t, Kind::Normal, act);
            }
        }
    }
}

// In the settings.

/// Change something about the profile that is open there.
fn change(n: usize, f: impl Fn(&mut Profile) + 'static) -> Act {
    Act::Set(Rc::new(move |c| {
        if let Some(p) = c.profiles.all.get_mut(n) {
            f(p)
        }
    }))
}
fn kind_name(k: For) -> &'static str {
    match k {
        For::Work => tr("Work"),
        For::Gaming => tr("Gaming"),
        For::Dev => tr("Dev"),
        For::Hybrid => tr("Hybrid"),
    }
}
/// What somebody could mean: the apps in the dock and those that run, without what is chosen already.
fn at_hand(st: &State, but: &[String]) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    let all = st.tasks.iter().map(|t| &t.id).chain(&st.lately).chain(st.apps.iter().filter(|a| STARTERS.contains(&a.name.as_str())).map(|a| &a.id));
    for id in all {
        if !v.contains(id) && !but.contains(id) && st.app(id).is_some() {
            v.push(id.clone());
        }
    }
    v.truncate(24);
    v
}

pub(super) fn page(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    let all = &cfg.profiles;
    let same = || tr("As it is").to_string();
    l.section(tr("Profiles"));
    l.toggle(tr("Profiles"), tr("Win+F1 to F4 put one on, the same key takes it off, and all it changed goes back"), all.on, |c| c.profiles.on ^= true);
    if !all.on {
        return;
    }
    let n = st.editing.min(all.all.len().saturating_sub(1));
    for (i, p) in all.all.iter().enumerate() {
        l.choice(glyph(p.kind), tr_name(&p.name), i == n, Act::EditProfile(i));
    }
    if all.all.len() < rancor_core::profile::MOST {
        l.button(tr("One of your own"), "", tr("Add"), Act::NewProfile);
    }
    let Some(p) = all.all.get(n) else { return };
    let on = st.profile.as_ref().is_some_and(|x| x.1 == p.name);
    l.section(tr_name(&p.name));
    l.switch(tr("On now"), "", on, Act::Profile(p.name.clone()));
    l.field(tr("Name"), "", Field::Profile, tr_name(&p.name));
    let kinds: Vec<_> = For::ALL.into_iter().map(|k| (kind_name(k).to_string(), p.kind == k, change(n, move |p| p.kind = k))).collect();
    l.menu(tr("Its panel is for"), "", &kinds);
    if p.kind != For::Hybrid {
        l.button(tr("Find what suits it"), tr("Apps you have, for the dock and for who may interrupt"), tr("Suggest"), Act::SuitProfile(n));
    }

    l.section(tr("How it looks"));
    let mut v = vec![(same(), p.dress.is_empty(), change(n, |p| p.dress.clear()))];
    v.extend(cfg.themes.kept.iter().map(|d| {
        let name = d.name.clone();
        (d.name.clone(), p.dress == d.name, change(n, move |p| p.dress.clone_from(&name)))
    }));
    l.menu(tr("Theme"), if cfg.themes.kept.is_empty() { tr("Keep one under Appearance first") } else { "" }, &v);
    let glass = [(tr("As it is"), None), ("Liquid Glass", Some(Glass::Live)), (tr("Frosted"), Some(Glass::Wallpaper)), (tr("Ribbed"), Some(Glass::Ribbed)), (tr("Solid"), Some(Glass::Solid))];
    l.menu(tr("Material"), "", &glass.map(|(t, g)| (t.to_string(), p.glass == g, change(n, move |p| p.glass = g))));
    let sizes = [(tr("As it is"), None), (tr("Small"), Some(Size::Small)), (tr("Normal"), Some(Size::Normal)), (tr("Large"), Some(Size::Large)), (tr("Larger"), Some(Size::Larger))];
    l.menu(tr("Size"), "", &sizes.map(|(t, s)| (t.to_string(), p.size == s, change(n, move |p| p.size = s))));
    let (pins, order) = (st.pins().to_vec(), cfg.bar.order.clone());
    let names = |v: &[String]| v.iter().map(|id| st.app_name(id)).collect::<Vec<_>>().join(", ");
    let now = change(n, move |p| p.pins = Some(pins.clone()));
    match &p.pins {
        Some(v) => l.buttons(tr("Dock"), &names(v), &[(tr("As it is"), change(n, |p| p.pins = None)), (tr("Take what is there now"), now)]),
        None => l.button(tr("Dock"), &same(), tr("Take what is there now"), now),
    }
    let now = change(n, move |p| p.order = Some(order.clone()));
    match &p.order {
        Some(v) => {
            let names = v.iter().map(|i| super::settings::island_name(*i)).collect::<Vec<_>>().join(", ");
            l.buttons(tr("Bar"), &names, &[(tr("As it is"), change(n, |p| p.order = None)), (tr("Take what is there now"), now)]);
        }
        None => l.button(tr("Bar"), &same(), tr("Take what is there now"), now),
    }

    l.section(tr("Who may interrupt"));
    let voices = [(tr("As it is"), Voices::Same), (tr("Only some"), Voices::Some), (tr("Nobody"), Voices::Nobody)];
    l.choose(tr("Notifications"), "", &voices.map(|(t, v)| (t.to_string(), p.voices == v, change(n, move |p| p.voices = v))));
    if p.voices == Voices::Some {
        for id in &p.may {
            let k = id.clone();
            l.thing(&IconRef::App(id.clone()), &st.app_name(id), "", tr("Remove"), change(n, move |p| p.may.retain(|x| *x != k)));
        }
        let more: Vec<_> = at_hand(st, &p.may).into_iter().map(|id| (st.app_name(&id), false, change(n, move |p| p.may.push(id.clone())))).collect();
        l.button(tr("Another app"), if p.may.is_empty() { tr("Until you choose one, everybody may") } else { "" }, tr("Choose…"), Act::Choose(Rc::new(more)));
    }

    l.section(tr("How the computer behaves"));
    if st.mode.is_some() {
        let modes = Power::ALL.map(|m| {
            let name = match m {
                Power::Same => tr("As it is"),
                Power::Efficiency => tr("Efficiency"),
                Power::Balanced => tr("Balanced"),
                Power::Performance => tr("Performance"),
            };
            (name.to_string(), p.power == m, change(n, move |p| p.power = m))
        });
        l.menu(tr("Power"), "", &modes);
    }
    l.switch(tr("Stay awake"), "", p.awake, change(n, |p| p.awake ^= true));
    l.switch(tr("Dim the rest"), tr("Everything but the window in front gets darker"), p.dim, change(n, |p| p.dim ^= true));
    l.switch(tr("The Windows key does nothing"), tr("For games. Ring and profiles still answer"), p.no_win, change(n, |p| p.no_win ^= true));

    l.switch(
        &crate::filming::kept_name(),
        tr("They stay in memory and are gone unless you press Win+Shift+G. The graphics card films all the time for that"),
        p.replay,
        change(n, |p| p.replay ^= true),
    );
    let sub = if p.kind == For::Dev { tr("Win+Shift+B opens the one of the code you are working on") } else { tr("Win+Shift+B opens it while this profile is on") };
    l.switch(tr("A board of its own"), sub, !p.shared_board, change(n, |p| p.shared_board ^= true));

    l.section(tr("Opens with it"));
    for t in &p.open {
        let k = t.clone();
        let gone = change(n, move |p| p.open.retain(|x| *x != k));
        if st.app(t).is_some() {
            l.thing(&IconRef::App(t.clone()), &st.app_name(t), "", tr("Remove"), gone);
        } else {
            let name = t.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(t);
            l.thing(&IconRef::File(t.clone()), name, t, tr("Remove"), gone);
        }
    }
    let more: Vec<_> = at_hand(st, &p.open).into_iter().map(|id| (st.app_name(&id), false, change(n, move |p| p.open.push(id.clone())))).collect();
    let sub = if p.kind == For::Dev { tr("Folders with code show what git says in the panel") } else { "" };
    l.buttons(tr("Add"), sub, &[(tr("File…"), Act::OpensWith(n, false)), (tr("Folder…"), Act::OpensWith(n, true)), (tr("App…"), Act::Choose(Rc::new(more)))]);
    let mut v = vec![(tr("None").to_string(), p.layout.is_empty(), change(n, |p| p.layout.clear()))];
    v.extend(st.layouts.iter().map(|a| {
        let name = a.name.clone();
        (a.name.clone(), p.layout == a.name, change(n, move |p| p.layout.clone_from(&name)))
    }));
    l.menu(tr("Window layout"), if st.layouts.is_empty() { tr("Keep one under Window layout first") } else { "" }, &v);
    if all.all.len() > 1 {
        l.button(tr("Forget this profile"), "", tr("Remove"), {
            Act::Set(Rc::new(move |c| {
                if n < c.profiles.all.len() {
                    c.profiles.all.remove(n);
                }
            }))
        });
    }

    l.section(tr("By itself"));
    let a = &all.auto;
    let pick = |now: &str, put: fn(&mut Auto, String)| -> Vec<(String, bool, Act)> {
        let mut v = vec![(tr("Never").to_string(), now.is_empty(), Act::Set(Rc::new(move |c| put(&mut c.profiles.auto, String::new()))))];
        v.extend(all.all.iter().map(|p| {
            let name = p.name.clone();
            (tr_name(&p.name).to_string(), *now == p.name, Act::Set(Rc::new(move |c| put(&mut c.profiles.auto, name.clone()))))
        }));
        v
    };
    l.menu(tr("While a game runs"), "", &pick(&a.game, |a, n| a.game = n));
    l.menu(tr("With a second screen"), "", &pick(&a.screen, |a, n| a.screen = n));
    let net = if st.net.wireless { st.net.name.clone() } else { String::new() };
    if a.wifi.is_empty() && !net.is_empty() {
        let v = pick("", |_, _| {}).into_iter().zip(std::iter::once(String::new()).chain(all.all.iter().map(|p| p.name.clone()))).map(|((label, on, _), name)| {
            let net = net.clone();
            (label, on, Act::Set(Rc::new(move |c| (c.profiles.auto.wifi, c.profiles.auto.wifi_name) = (name.clone(), net.clone()))))
        });
        l.menu(tr("In this Wi-Fi"), &net, &v.collect::<Vec<_>>());
    } else if !a.wifi.is_empty() {
        l.menu(tr("In the Wi-Fi"), &a.wifi_name, &pick(&a.wifi, |a, n| a.wifi = n));
    }
    l.menu(tr("On working days"), "", &pick(&a.hours, |a, n| a.hours = n));
    if !a.hours.is_empty() {
        let times = |hours: std::ops::Range<u16>, now: u16, put: fn(&mut Auto, u16)| -> Vec<(String, bool, Act)> {
            hours.map(|h| (st.clock(h as i64 * 60), now == h * 60, Act::Set(Rc::new(move |c| put(&mut c.profiles.auto, h * 60))))).collect()
        };
        l.menu(tr("From"), "", &times(5..13, a.from, |a, v| a.from = v));
        l.menu(tr("Until"), "", &times(13..24, a.to, |a, v| a.to = v));
    }
    l.note(tr("What came by itself goes by itself. What you take off stays off until it is called for again."));
}

pub(super) fn ring_page(l: &mut List) {
    let st = l.ui.st;
    let r = &st.cfg.ring;
    l.section(tr("Ring"));
    l.toggle("Win+Q", tr("A few things to do around the pointer. Flick towards one, or press its letter"), r.on, |c| c.ring.on ^= true);
    l.toggle(tr("Alt while you drag files"), tr("Convert, make smaller, turn, pack or send them, right there"), r.files, |c| c.ring.files ^= true);
    l.toggle(tr("Win and the right button"), tr("Places for the window under the pointer: halves, corners, thirds, the next screen"), r.windows, |c| c.ring.windows ^= true);
    l.section(tr("Shelf"));
    l.toggle(tr("Shake what you drag"), tr("A small shelf comes to the pointer and keeps it until you need it elsewhere"), r.shake, |c| c.ring.shake ^= true);
    if !r.on {
        return;
    }
    l.section(tr("What is in the ring"));
    for (i, t) in r.tools.iter().enumerate() {
        let t = *t;
        let (_, name) = crate::ring::face(t);
        let gone = (tr("Remove"), Act::Set(Rc::new(move |c: &mut Config| c.ring.tools.retain(|x| *x != t))));
        let up = (
            tr("Up"),
            Act::Set(Rc::new(move |c: &mut Config| {
                if i > 0 && i < c.ring.tools.len() {
                    c.ring.tools.swap(i, i - 1);
                }
            })),
        );
        // The last place of the first ring leads to the others.
        let sub = if i == rancor_core::ring::MOST - 1 && r.tools.len() > rancor_core::ring::MOST { tr("From here on behind More") } else { "" };
        if i == 0 {
            l.buttons(name, sub, &[gone]);
        } else {
            l.buttons(name, sub, &[up, gone]);
        }
    }
    let rest: Vec<_> = Tool::ALL
        .into_iter()
        .chain(l.ui.st.addons.all.iter().filter(|a| a.1.ring.as_ref().is_some_and(|r| !r.files) && l.ui.st.addon(a.0).is_some()).map(|a| Tool::AddOn(a.0)))
        .filter(|t| !r.tools.contains(t))
        .collect();
    if !rest.is_empty() {
        l.section(tr("Not in it"));
        for t in rest {
            l.button(crate::ring::face(t).1, "", tr("Add"), Act::Set(Rc::new(move |c| c.ring.tools.push(t))));
        }
    }
}

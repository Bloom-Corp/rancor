//! The rest of what the settings of Windows have. What Windows gives no way in for is one click away.
use super::settings::{List, Pic};
use super::system::windows;
use crate::state::*;
use crate::ui::*;
use rancor_core::color::Color;
use rancor_core::date;
use rancor_core::i18n::{month_short, plural, tr};
use rancor_core::night::WARM;
use rancor_core::order::Order as _;
use rancor_core::screens::{beside, lead, put, Beside, Spot};
use rancor_core::{rect, search};
use rancor_platform::beam::Way;
use rancor_platform::knobs::ease::Tool;
use rancor_platform::knobs::rights::What as Right;
use rancor_platform::knobs::{account, ease, links, printers, region, rights, updates, Do, Side};
use rancor_platform::system::{Display, Do as Sys};
use rancor_platform::util;

pub(super) fn rows(l: &mut List, p: Page) {
    match p {
        Page::Links => links_page(l),
        Page::Updates => updates_page(l),
        Page::Printers => printers_page(l),
        Page::Ease => ease_page(l),
        Page::Rights => rights_page(l),
        Page::Account => account_page(l),
        Page::Region => region_page(l),
        Page::Every => every(l),
        _ => {}
    }
}
/// What it is written in instead of its number, or what stands there while Windows is asked.
fn or<'a>(s: &'a str, none: &'a str) -> &'a str {
    if s.is_empty() {
        none
    } else {
        s
    }
}

fn links_page(l: &mut List) {
    let st = l.ui.st;
    let k = &st.knobs.links;
    let to = |d: links::Do| Act::Knob(Do::Links(d));
    let busy = st.asking == Some(Side::Links);
    l.section("VPN");
    for (name, on) in &k.vpns {
        let sub = if busy {
            tr("One moment…")
        } else if *on {
            tr("Connected")
        } else {
            tr("Not connected")
        };
        l.item(g::SHIELD, *on, name, sub, if *on { tr("Disconnect") } else { tr("Connect") }, to(links::Do::Vpn(name.clone(), !on)));
    }
    if k.vpns.is_empty() {
        l.note(tr("No VPN is set up in Windows. Programs with a VPN of their own are not listed here."));
    }
    windows(l, tr("Add or change a VPN"), tr("Windows keeps its password"), "network-vpn");
    if let Some(h) = &k.hotspot {
        l.section(tr("Hotspot"));
        let guests = plural(h.guests as u64, "device is connected", "devices are connected", ["urządzenie jest połączone", "urządzenia są połączone", "urządzeń jest połączonych"]);
        l.switch(tr("Share the internet of this computer"), if h.on { &guests } else { tr("Others join it like any Wi-Fi") }, h.on, to(links::Do::Hotspot(!h.on)));
        l.value(tr("Name"), &h.name);
        l.button(tr("Password"), &"•".repeat(h.password.chars().count().min(12)), tr("Copy"), Act::Copy(h.password.clone()));
        windows(l, tr("Change the name and password"), "", "network-mobilehotspot");
    }
    l.section("Proxy");
    l.switch(tr("Go through a server"), or(&k.proxy.server, tr("None is set")), k.proxy.on, to(links::Do::Proxy(!k.proxy.on)));
    l.field(tr("Server"), tr("Address and port; Enter keeps it"), Field::Proxy, "10.0.0.1:8080");
    l.field(tr("Or a script that says which"), tr("The address of the script; empty for none"), Field::Script, "https://");
    if !k.ip.is_empty() {
        l.section(tr("This connection"));
        for a in &k.ip {
            l.button(if a.contains(':') { "IPv6" } else { "IPv4" }, a, tr("Copy"), Act::Copy(a.clone()));
        }
        l.value(tr("Router"), &k.router);
        l.value(tr("Names are looked up at"), &k.dns.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
        windows(l, tr("Change the addresses"), "", "network-status");
    }
    if !k.known.is_empty() {
        l.section(tr("Known networks"));
        for n in &k.known {
            l.item(g::WIFI[4], *n == st.net.name, n, "", tr("Forget"), to(links::Do::Forget(n.clone())));
        }
        l.note(tr("The computer joins these by itself when they are near. For one that is forgotten it asks for the password again."));
    }
    l.section(tr("More in Windows"));
    windows(l, tr("Adapters"), "", "network-advancedsettings");
    windows(l, tr("Data usage"), "", "datausage");
    windows(l, tr("Aeroplane mode"), "", "network-airplanemode");
}

fn updates_page(l: &mut List) {
    let st = l.ui.st;
    let k = &st.knobs.updates;
    let to = |d: updates::Do| Act::Knob(Do::Updates(d));
    let busy = st.asking == Some(Side::Updates);
    if k.restart {
        l.button(tr("Windows wants to restart"), tr("To finish an update"), tr("Restart…"), Act::Open(What::Menu(Menu::Power)));
    }
    match &k.waiting {
        _ if busy && k.waiting.is_none() => l.value(tr("Asking Windows for updates…"), tr("up to a minute")),
        None => l.button(tr("Windows did not say what waits"), tr("Is the computer online?"), tr("Ask again"), to(updates::Do::Look)),
        Some(v) if v.is_empty() => l.button(tr("Windows is up to date"), "", if busy { tr("One moment…") } else { tr("Look again") }, to(updates::Do::Look)),
        Some(v) => {
            l.section(tr("These wait"));
            for u in v {
                let size = if u.size > 0 { bytes(u.size) } else { String::new() };
                let sub: Vec<&str> = [if u.extra { tr("Can be left out") } else { "" }, if u.here { tr("Is here already") } else { &size }].into_iter().filter(|s| !s.is_empty()).collect();
                l.item(g::DOWNLOAD, !u.extra, &u.title, &sub.join(" · "), "", Act::None);
            }
            l.button(tr("Install them"), tr("Windows does that itself, in its own window"), tr("Install…"), Act::Url("ms-settings:windowsupdate-action".into()));
        }
    }
    l.section(tr("When"));
    let until = k.when.paused;
    let sub = until.map_or(tr("Updates come when Windows has them").to_string(), |t| tr("Nothing comes until {}").replace("{}", &day(util::to_local(t), st)));
    let v: Vec<_> = [(0, tr("Not paused")), (7, tr("1 week")), (14, tr("2 weeks")), (21, tr("3 weeks")), (35, tr("5 weeks"))]
        .into_iter()
        .map(|(d, s)| {
            let left = until.map_or(0, |t| (t - util::now() + 43_200) / 86_400);
            (s.to_string(), if d == 0 { until.is_none() } else { left == d as i64 }, to(updates::Do::Pause(d)))
        })
        .collect();
    l.menu(tr("Pause them"), &sub, &v);
    let (a, b) = k.when.hours;
    let hour = |h: u32| date::clock(h as i64 * 60, st.h24());
    let v: Vec<_> = (0..24).map(|h| (hour(h), h == a, to(updates::Do::Hours(h, b)))).collect();
    l.menu(tr("Never restart by itself from"), "", &v);
    // Windows allows eighteen hours.
    let v: Vec<_> = (1..=18).map(|n| (a + n) % 24).map(|h| (hour(h), h == b, to(updates::Do::Hours(a, h)))).collect();
    l.menu(tr("until"), "", &v);
    l.note(tr("Windows asks for an administrator the first time. After that it stays quiet for a few minutes."));
    if !k.came.is_empty() {
        l.section(tr("What came"));
        for (t, when, ok) in k.came.iter().take(8) {
            l.item(if *ok { g::CHECK } else { g::CLOSE }, *ok, t, &format!("{}{}", day(util::to_local(*when), st), if *ok { "" } else { tr(" · did not work") }), "", Act::None);
        }
    }
    l.section(tr("More in Windows"));
    windows(l, tr("Remove an update"), "", "windowsupdate-history");
    windows(l, tr("Optional updates"), "", "windowsupdate-optionalupdates");
    windows(l, tr("Early versions of Windows"), "", "windowsinsider");
    windows(l, tr("Recovery"), tr("Go back to an earlier version, or start anew"), "recovery");
}
fn day(t: i64, st: &State) -> String {
    let d = date::Date::of(t);
    let year = if d.y == st.today().y { String::new() } else { format!(" {}", d.y) };
    format!("{} {}{year}", d.d, month_short(d.m))
}

fn printers_page(l: &mut List) {
    let st = l.ui.st;
    let k = &st.knobs.printers;
    let to = |d: printers::Do| Act::Knob(Do::Printers(d));
    for p in &k.all {
        l.section(&p.name);
        let state = if p.offline {
            tr("It is off or not connected").to_string()
        } else if p.trouble {
            tr("Paper, ink or something else is missing").into()
        } else if p.paused {
            tr("Paused").into()
        } else if p.jobs > 0 {
            plural(p.jobs as u64, "paper waits", "papers wait", ["dokument czeka", "dokumenty czekają", "dokumentów czeka"])
        } else {
            tr("Ready").into()
        };
        l.buttons(&state, "", &[(tr("What waits"), to(printers::Do::Queue(p.name.clone()))), (tr("Test page"), to(printers::Do::Test(p.name.clone())))]);
        l.switch(tr("Print on this one"), tr("Unless you choose another one"), p.main, if p.main { Act::None } else { to(printers::Do::Main(p.name.clone())) });
        l.buttons(tr("Paper, sides and colour"), "", &[(tr("Remove"), to(printers::Do::Remove(p.name.clone()))), (tr("Change…"), to(printers::Do::How(p.name.clone())))]);
    }
    if k.all.is_empty() {
        l.note(if st.asking == Some(Side::Printers) { tr("One moment…") } else { tr("There is no printer yet.") });
    }
    l.section(tr("Printers"));
    l.switch(tr("Take the one that was used last"), tr("Windows changes the printer by itself then"), k.by_itself, to(printers::Do::ByItself(!k.by_itself)));
    windows(l, tr("Add a printer or scanner"), tr("Windows finds those that are switched on"), "printers");
}

fn ease_page(l: &mut List) {
    let st = l.ui.st;
    let e = &st.knobs.ease;
    let to = |d: ease::Do| Act::Knob(Do::Ease(d));
    l.section(tr("See"));
    l.slide(tr("Size of text"), &tr("{} · open programs take it when they are started again").replace("{}", &format!("{}%", e.text)), (e.text.max(100) - 100) as f32 / 125.0, None, Slide::Text);
    l.slide(tr("Size of the pointer"), "", (e.pointer.max(1) - 1) as f32 / 14.0, None, Slide::Arrow);
    l.slide(tr("Width of the line where you type"), "", (e.caret.max(1) - 1) as f32 / 19.0, None, Slide::Caret);
    l.toggle(tr("Shake to find the pointer"), "", st.cfg.input.seek, |c| c.input.seek ^= true);
    l.switch(tr("Bars at the side of a page always there"), "", e.bars, to(ease::Do::Bars(!e.bars)));
    l.switch(tr("Things move"), tr("Windows and Rancor both follow it"), e.animations, Act::System(Sys::Animations(!e.animations)));
    l.switch(tr("Glass in Windows"), tr("Off is one colour, easier to read on"), e.transparency, Act::System(Sys::Transparency(!e.transparency)));
    l.button(tr("Magnifier"), "Win + +", tr("Open"), to(ease::Do::Start(Tool::Magnifier)));
    l.button(tr("Narrator"), tr("Reads aloud what is on the screen"), tr("Start"), to(ease::Do::Start(Tool::Narrator)));
    windows(l, tr("Contrast themes"), "", "easeofaccess-highcontrast");
    windows(l, tr("Colour filters"), tr("For those who see colours differently"), "easeofaccess-colorfilter");
    l.section(tr("Hear"));
    l.button(tr("Captions"), tr("What is said in any film or call, written below. Win + Ctrl + L"), tr("Start"), to(ease::Do::Start(Tool::Captions)));
    l.switch(tr("The screen flashes with a sound"), "", e.flash, to(ease::Do::Flash(!e.flash)));
    let v: Vec<_> = [5, 7, 15, 30, 60, 300].into_iter().map(|s| (date::exact(s as i64), s == e.messages, to(ease::Do::Messages(s)))).collect();
    l.menu(tr("Messages of Windows stay for"), "", &v);
    windows(l, tr("Both ears the same"), "", "easeofaccess-audio");
    l.section(tr("Type"));
    l.switch(tr("Keys one after the other"), tr("Ctrl, then C, instead of both together"), e.sticky, to(ease::Do::Sticky(!e.sticky)));
    l.switch(tr("Leave out short presses"), tr("For hands that shake"), e.filter, to(ease::Do::Filter(!e.filter)));
    l.switch(tr("A sound with Caps Lock"), "", e.beeps, to(ease::Do::Beeps(!e.beeps)));
    l.switch(tr("Shift five times asks for these"), tr("Off is better for games"), e.shortcuts, to(ease::Do::Shortcuts(!e.shortcuts)));
    l.switch(tr("Underline the letters in menus"), "", e.underline, to(ease::Do::Underline(!e.underline)));
    l.button(tr("Keys on the screen"), "", tr("Open"), to(ease::Do::Start(Tool::Keyboard)));
    l.button(tr("Use the computer by voice"), "", tr("Start"), to(ease::Do::Start(Tool::Voice)));
    l.section(tr("More in Windows"));
    windows(l, tr("The mouse with the keys"), "", "easeofaccess-mouse");
    windows(l, tr("Look instead of clicking"), "", "easeofaccess-eyecontrol");
}

fn right_name(w: Right) -> (&'static str, char) {
    match w {
        Right::Camera => (tr("Camera"), g::CAMERA),
        Right::Microphone => (tr("Microphone"), g::MIC),
        Right::Place => (tr("Where you are"), g::PLACE),
        Right::Contacts => (tr("Contacts"), g::PERSON),
        Right::Calendar => (tr("Calendar"), g::CALENDAR),
        Right::Alerts => (tr("Notifications of others"), g::BELL),
        Right::Pictures => (tr("Pictures"), g::PICTURE),
        Right::Documents => (tr("Documents"), g::FILE),
        Right::Account => (tr("Your name and picture"), g::PERSON),
    }
}
fn rights_page(l: &mut List) {
    let st = l.ui.st;
    let to = |d: rights::Do| Act::Knob(Do::Rights(d));
    if st.knobs.rights.is_empty() {
        l.note(tr("One moment…"));
    }
    // The others are asked for so rarely that one switch is enough.
    let whole = |r: &rights::Right| matches!(r.what, Right::Camera | Right::Microphone | Right::Place) || !r.apps.is_empty();
    let (big, small): (Vec<_>, Vec<_>) = st.knobs.rights.iter().partition(|r| whole(r));
    for (i, r) in big.iter().chain(&small).enumerate() {
        let (name, glyph) = right_name(r.what);
        let whole = i < big.len();
        if whole {
            l.section(name);
        } else if i == big.len() {
            l.section(tr("Personal things"));
        }
        if r.barred {
            l.button(tr("Switched off for everybody on this computer"), "", tr("Open settings"), Act::Url(format!("ms-settings:{}", r.what.page())));
            continue;
        }
        l.switch(if whole { tr("Programs may use it") } else { name }, "", r.on, to(rights::Do::All(r.what, !r.on)));
        if !r.on {
            continue;
        }
        if let Some(on) = r.desktop {
            l.switch(tr("Also programs that are not from the Store"), tr("Windows has one switch for all of them"), on, to(rights::Do::Desktop(r.what, !on)));
        }
        for a in &r.apps {
            let last = match a.last {
                Some(0) => tr("Uses it now").to_string(),
                Some(t) => {
                    // "Today" stands in the middle of the line here.
                    let when = rancor_core::listing::when(util::to_local(t), util::local_now(), st.h24());
                    let mut c = when.chars();
                    let first: String = c.next().into_iter().flat_map(char::to_lowercase).collect();
                    format!("{} {first}{}", tr("Last used:"), c.as_str())
                }
                None => tr("Never used it").into(),
            };
            if a.file {
                l.app(&a.id, &util::file_stem(&a.id), &last, None);
            } else if let Some(x) = st.apps.iter().find(|x| x.id.split('!').next() == Some(&a.id)) {
                l.package(Pic::Icon(IconRef::App(x.id.clone())), &x.name, &last, a.on, to(rights::Do::App(r.what, a.id.clone(), !a.on)));
            } else {
                // Without a tile of its own, like parts of Windows.
                let name = a.id.split('_').next().unwrap_or(&a.id).rsplit('.').next().unwrap_or(&a.id);
                l.package(Pic::Glyph(glyph), name, &last, a.on, to(rights::Do::App(r.what, a.id.clone(), !a.on)));
            }
        }
    }
    l.section(tr("More in Windows"));
    windows(l, tr("What Windows sends home"), tr("Diagnostics and typing"), "privacy-feedback");
    windows(l, tr("Everything else"), "", "privacy");
}

fn account_page(l: &mut List) {
    let st = l.ui.st;
    let k = &st.knobs.account;
    let to = |d: account::Do| Act::Knob(Do::Account(d));
    l.section(or(&k.name, &st.user));
    l.value(tr("Signs in as"), &k.login);
    l.value(tr("Kind"), if k.admin { tr("Administrator") } else { tr("Normal user") });
    l.value(tr("Microsoft account"), or(&k.microsoft, tr("None. This account belongs to this computer alone")));
    windows(l, tr("Picture and name"), "", "yourinfo");
    l.section(tr("Sign-in"));
    windows(l, tr("PIN, fingerprint, face and password"), tr("Only Windows ever sees these"), "signinoptions");
    let v: Vec<_> = [(Some(0), tr("At once")), (Some(60), "1 min"), (Some(300), "5 min"), (Some(900), "15 min"), (None, tr("Never"))]
        .into_iter()
        .map(|(s, t)| (t.to_string(), s == k.asks, to(account::Do::Asks(s))))
        .collect();
    l.menu(tr("Ask again after the screen was dark for"), "", &v);
    l.switch(tr("Lock when I walk away"), tr("When the paired phone is out of reach"), k.walks, to(account::Do::Walks(!k.walks)));
    l.section(tr("More in Windows"));
    windows(l, tr("Mail and other accounts"), "", "emailandaccounts");
    windows(l, tr("Family"), "", "family-group");
    windows(l, tr("Other people on this computer"), "", "otherusers");
    windows(l, tr("Work or school"), "", "workplace");
    windows(l, tr("Keep settings the same on all computers"), "", "backup");
    windows(l, tr("Passkeys"), "", "savedpasskeys");
}

fn region_page(l: &mut List) {
    let st = l.ui.st;
    let k = &st.knobs.region;
    let to = |d: region::Do| Act::Knob(Do::Region(d));
    l.section(tr("Date and time"));
    let now = k.zones.iter().find(|z| z.0 == k.zone).map_or(k.zone.as_str(), |z| &z.1);
    l.switch(tr("Set the clock over the internet"), "", k.by_net, to(region::Do::ByNet(!k.by_net)));
    l.button(tr("Set it now"), "", if st.asking == Some(Side::Region) { tr("One moment…") } else { tr("Set") }, to(region::Do::Sync));
    l.switch(tr("The time zone follows the place"), tr("Windows has to know where the computer is"), k.by_place, to(region::Do::ByPlace(!k.by_place)));
    if !k.by_place {
        l.field(tr("Time zone"), now, Field::Zone, tr("A city or a country"));
        picks(l, Field::Zone, &k.zones, &k.zone, g::GLOBE, |z| Act::Knob(Do::Region(region::Do::Zone(z))));
    }
    l.section(tr("Region"));
    l.field(tr("Country"), &k.country, Field::Country, tr("A few letters of it"));
    picks(l, Field::Country, &k.countries, "", g::PLACE, |c| Act::Knob(Do::Region(region::Do::Country(c))));
    l.menu(tr("Date"), &k.writes, &k.dates.iter().map(|(p, s)| (s.clone(), *p == k.date, to(region::Do::Date(p.clone())))).collect::<Vec<_>>());
    l.choose(tr("Time"), "", &[("24 h".into(), k.long_day, to(region::Do::LongDay(true))), ("12 h".into(), !k.long_day, to(region::Do::LongDay(false)))]);
    let days = [(0, tr("Monday")), (5, tr("Saturday")), (6, tr("Sunday"))].map(|(n, s)| (s.to_string(), n == k.first_day, to(region::Do::FirstDay(n))));
    l.choose(tr("The week begins on"), "", &days);
    l.choose(tr("Measures"), "", &[(tr("Metric").into(), k.metric, to(region::Do::Metric(true))), ("US".into(), !k.metric, to(region::Do::Metric(false)))]);
    l.note(tr("Most programs take these when they are started the next time."));
    l.section(tr("Language"));
    l.value(tr("Windows speaks"), &k.speaks);
    l.link(tr("Language of Rancor"), "", Act::Open(What::Settings(Page::General)));
    for g in &st.langs {
        l.value(tr("Keyboard"), &g.name);
    }
    windows(l, tr("Add a language or a keyboard"), tr("Windows downloads what belongs to it"), "regionlanguage");
    windows(l, tr("Numbers and money"), "", "regionformatting");
    windows(l, tr("Speech"), "", "speech");
}
/// The few that fit what was typed.
fn picks(l: &mut List, f: Field, all: &[(String, String)], now: &str, glyph: char, act: impl Fn(String) -> Act) {
    let wanted = l.ui.st.draft(f).trim().to_string();
    if wanted.is_empty() {
        return;
    }
    let mut v: Vec<_> = all.iter().filter_map(|x| Some((search::score(&wanted, &x.1).or_else(|| search::score(&wanted, &x.0))?, x))).collect();
    v.order_key(|x| std::cmp::Reverse(x.0));
    for (_, x) in v.iter().take(6) {
        l.choice(glyph, &x.1, x.0 == now, act(x.0.clone()));
    }
    if v.is_empty() {
        l.note(tr("Nothing found"));
    }
}

/// The night light, and where the screens stand.
pub(super) fn night(l: &mut List) {
    match l.ui.st.sys.night {
        Some((on, warm)) => {
            l.section(tr("Night light"));
            l.switch(tr("Warmer colours"), tr("Easier on the eyes in the evening"), on, Act::System(Sys::Night(!on)));
            l.slide(tr("How warm"), "", (WARM.0 - warm.clamp(WARM.1, WARM.0)) as f32 / (WARM.0 - WARM.1) as f32, Some(g::NIGHT), Slide::Warm);
            windows(l, tr("By itself every evening"), "", "nightlight");
        }
        None => windows(l, tr("Night light"), tr("Warmer colours in the evening"), "nightlight"),
    }
}
pub(super) fn several(l: &mut List, all: &[Display], name: impl Fn(&Display) -> String) {
    let spots: Vec<Spot> = all.iter().map(|d| (d.id.clone(), d.at, d.size)).collect();
    let Some(main) = spots.iter().find(|s| s.1 == (0, 0)).cloned().filter(|_| all.len() > 1) else { return };
    l.section(tr("Together"));
    let (x0, y0) = (all.iter().map(|d| d.at.0).min().unwrap_or(0), all.iter().map(|d| d.at.1).min().unwrap_or(0));
    let w = all.iter().map(|d| d.at.0 + d.size.0 as i32).max().unwrap_or(0) - x0;
    let h = all.iter().map(|d| d.at.1 + d.size.1 as i32).max().unwrap_or(0) - y0;
    if let Some(r) = l.block(170.0) {
        let c = l.ui.c;
        l.ui.p.fill(rect(r.x, r.y, r.w, 158.0), 14.0, c.card);
        let k = ((r.w - 60.0) / w.max(1) as f32).min(126.0 / h.max(1) as f32);
        let (ox, oy) = (r.cx() - w as f32 * k / 2.0, r.y + 79.0 - h as f32 * k / 2.0);
        for d in all {
            let q = rect(ox + (d.at.0 - x0) as f32 * k, oy + (d.at.1 - y0) as f32 * k, d.size.0 as f32 * k, d.size.1 as f32 * k).inset(2.0, 2.0);
            l.ui.p.fill(q, 6.0, if d.primary { c.accent } else { c.track });
            l.ui.center(&name(d), q, 12.0, 600, if d.primary { Color::WHITE } else { c.text });
        }
    }
    for d in all.iter().filter(|d| !d.primary) {
        let now = beside(&main, &(d.id.clone(), d.at, d.size));
        let v = [(Beside::Left, tr("Left")), (Beside::Right, tr("Right")), (Beside::Above, tr("Above")), (Beside::Below, tr("Below"))]
            .map(|(b, s)| (s.to_string(), b == now, Act::System(Sys::Place(put(&spots, &d.id, b)))));
        l.menu(&tr("{} stands").replace("{}", &name(d)), tr("Next to the main screen, so that the pointer goes over at the right side"), &v);
        l.button(&tr("Make {} the main screen").replace("{}", &name(d)), tr("New windows open there"), tr("Make it so"), Act::System(Sys::Place(lead(&spots, &d.id))));
    }
}
/// What the second one shows. Also when only one is on.
pub(super) fn shown(l: &mut List) {
    let st = l.ui.st;
    if st.beams < 2 {
        return;
    }
    let v = Way::ALL.map(|w| (crate::more::way(w).to_string(), Some(w) == st.sys.beam, Act::Beam(w)));
    l.menu(tr("What the screens show"), "Win + P", &v);
}

/// Every page there is in the settings of Windows.
pub const EVERY: &[(&str, &[(&str, &str)])] = &[
    (
        "System",
        &[
            ("Display", "display"),
            ("Night light", "nightlight"),
            ("HDR", "display-hdr"),
            ("Graphics of single programs", "display-advancedgraphics"),
            ("Sound", "sound"),
            ("Volume of each program", "apps-volume"),
            ("Notifications", "notifications"),
            ("Focus", "quiethours"),
            ("Power and sleep", "powersleep"),
            ("Battery saver", "batterysaver"),
            ("Battery use by app", "batterysaver-usagedetails"),
            ("Storage", "storagesense"),
            ("Clean up by itself", "storagepolicies"),
            ("Disks", "disksandvolumes"),
            ("Nearby sharing", "crossdevice"),
            ("Windows next to each other", "multitasking"),
            ("Activation", "activation"),
            ("Troubleshoot", "troubleshoot"),
            ("Recovery", "recovery"),
            ("Projecting to this PC", "project"),
            ("Remote Desktop", "remotedesktop"),
            ("Clipboard", "clipboard"),
            ("Optional features", "optionalfeatures"),
            ("For developers", "developers"),
            ("About this PC", "about"),
        ],
    ),
    (
        "Bluetooth and devices",
        &[
            ("Bluetooth and devices", "bluetooth"),
            ("Devices", "connecteddevices"),
            ("Printers and scanners", "printers"),
            ("Phone", "mobile-devices"),
            ("Cameras", "camera"),
            ("Mouse", "mousetouchpad"),
            ("Touchpad", "devices-touchpad"),
            ("Pen", "pen"),
            ("AutoPlay", "autoplay"),
            ("USB", "usb"),
        ],
    ),
    (
        "Network and internet",
        &[
            ("Network and internet", "network"),
            ("Wi-Fi", "network-wifi"),
            ("Cable", "network-ethernet"),
            ("VPN", "network-vpn"),
            ("Mobile hotspot", "network-mobilehotspot"),
            ("Aeroplane mode", "network-airplanemode"),
            ("Proxy", "network-proxy"),
            ("Dial-up", "network-dialup"),
            ("Data usage", "datausage"),
        ],
    ),
    (
        "Look of Windows",
        &[
            ("Wallpaper", "personalization-background"),
            ("Colours", "personalization-colors"),
            ("Themes", "themes"),
            ("Lighting of devices", "personalization-lighting"),
            ("Lock screen", "lockscreen"),
            ("Touch keyboard", "personalization-touchkeyboard"),
            ("Start", "personalization-start"),
            ("Taskbar", "taskbar"),
            ("Fonts", "fonts"),
        ],
    ),
    (
        "Apps",
        &[
            ("Installed apps", "appsfeatures"),
            ("Default apps", "defaultapps"),
            ("Offline maps", "maps"),
            ("Apps for websites", "appsforwebsites"),
            ("Playing films", "videoplayback"),
            ("Startup apps", "startupapps"),
        ],
    ),
    (
        "Accounts",
        &[
            ("Your info", "yourinfo"),
            ("Sign-in options", "signinoptions"),
            ("Mail and accounts", "emailandaccounts"),
            ("Family", "family-group"),
            ("Other people", "otherusers"),
            ("Backup", "backup"),
            ("Work or school", "workplace"),
            ("Passkeys", "savedpasskeys"),
        ],
    ),
    ("Time and language", &[("Date and time", "dateandtime"), ("Language and region", "regionlanguage"), ("Formats", "regionformatting"), ("Typing", "typing"), ("Speech", "speech")]),
    ("Games", &[("Game bar", "gaming-gamebar"), ("Captures", "gaming-gamedvr"), ("Game mode", "gaming-gamemode")]),
    (
        "Accessibility",
        &[
            ("Text size", "easeofaccess-display"),
            ("Visual effects", "easeofaccess-visualeffects"),
            ("Pointer and touch", "easeofaccess-mousepointer"),
            ("Text cursor", "easeofaccess-cursor"),
            ("Magnifier", "easeofaccess-magnifier"),
            ("Colour filters", "easeofaccess-colorfilter"),
            ("Contrast themes", "easeofaccess-highcontrast"),
            ("Narrator", "easeofaccess-narrator"),
            ("Hearing devices", "easeofaccess-hearingaids"),
            ("Audio", "easeofaccess-audio"),
            ("Captions", "easeofaccess-closedcaptioning"),
            ("Speech recognition", "easeofaccess-speechrecognition"),
            ("Keyboard", "easeofaccess-keyboard"),
            ("Mouse with the keys", "easeofaccess-mouse"),
            ("Eye control", "easeofaccess-eyecontrol"),
        ],
    ),
    (
        "Privacy and security",
        &[
            ("Privacy and security", "privacy"),
            ("Windows Security", "windowsdefender"),
            ("Find my device", "findmydevice"),
            ("Encryption", "deviceencryption"),
            ("General", "privacy-general"),
            ("Speech and typing", "privacy-speech"),
            ("Diagnostics", "privacy-feedback"),
            ("Activity history", "privacy-activityhistory"),
            ("Search permissions", "search-permissions"),
            ("Searching Windows", "cortana-windowssearch"),
            ("Location", "privacy-location"),
            ("Camera", "privacy-webcam"),
            ("Microphone", "privacy-microphone"),
            ("Screenshots by programs", "privacy-graphicscaptureprogrammatic"),
            ("Phone calls", "privacy-phonecalls"),
            ("Messages", "privacy-messaging"),
            ("Programs in the background", "privacy-backgroundapps"),
        ],
    ),
    (
        "Windows Update",
        &[
            ("Windows Update", "windowsupdate"),
            ("Update history", "windowsupdate-history"),
            ("Advanced options", "windowsupdate-options"),
            ("Optional updates", "windowsupdate-optionalupdates"),
            ("Delivery of updates", "delivery-optimization"),
            ("Early versions of Windows", "windowsinsider"),
        ],
    ),
];
fn every(l: &mut List) {
    l.note(tr("Most of this is in Rancor too. Whatever is not, or not yet, opens in Windows from here."));
    for (group, pages) in EVERY {
        l.section(tr(group));
        for (name, page) in *pages {
            windows(l, tr(name), "", page);
        }
    }
    l.section(tr("Older ones"));
    for (name, what) in [
        ("Control Panel", "control.exe"),
        ("Device Manager", "devmgmt.msc"),
        ("Disk Management", "diskmgmt.msc"),
        ("Services", "services.msc"),
        ("Task Scheduler", "taskschd.msc"),
        ("Event Viewer", "eventvwr.msc"),
        ("Registry Editor", "regedit.exe"),
        ("System variables", "SystemPropertiesAdvanced.exe"),
        ("Windows features", "OptionalFeatures.exe"),
    ] {
        l.link(tr(name), "", Act::Url(what.into()));
    }
}

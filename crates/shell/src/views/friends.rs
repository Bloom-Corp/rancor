//! The page about an Android phone and other computers.
use super::settings::List;
use crate::friends::{glyph, Fr};
use crate::state::*;
use crate::ui::{g, Kind};
use rancor_core::config::Config;
use rancor_core::i18n::tr;
use rancor_core::link::{Friend, Side, Why};
use rancor_core::Rect;
use std::rc::Rc;

fn change(id: &str, f: impl Fn(&mut Friend) + 'static) -> Act {
    let id = id.to_string();
    Act::Set(Rc::new(move |c: &mut Config| c.link.friends.iter_mut().filter(|x| x.id == id).for_each(&f)))
}
pub(super) fn page(l: &mut List) {
    let st = l.ui.st;
    let (cfg, f) = (&st.cfg.link, &st.friends);
    l.section(tr("In the same network"));
    l.toggle(tr("An Android phone and other computers"), tr("Files, clipboard, notifications, one pointer. Encrypted, and only with those you agree to"), cfg.on, |c| c.link.on ^= true);
    if !cfg.on {
        l.note(tr("Phones need free KDE Connect (Google Play or F-Droid); PCs need Rancor. Local network only, no account."));
        return;
    }
    if f.failed {
        l.note(tr("Windows blocked startup. Toggle it off and on again."));
    }
    if f.taken {
        l.note(tr("Another app (such as KDE Connect for Windows) uses the same port. Close it, then toggle off and on."));
    }
    for x in &cfg.friends {
        one(l, x);
    }
    code(l);
    if f.shown.is_none() {
        l.section(if cfg.friends.is_empty() { tr("Connect") } else { tr("Connect another one") });
        if !f.meeting {
            l.button(tr("Look for new ones"), tr("Your PC is visible on this network while searching"), tr("Look…"), Act::Friend(Fr::Meet(true)));
        } else {
            for w in &f.near {
                let asked = f.asked.as_ref() == Some(&w.id);
                l.item(glyph(w.kind), false, &w.name, if asked { tr("Say yes over there…") } else { "" }, if f.asked.is_some() { "" } else { tr("Connect") }, Act::Friend(Fr::Ask(w.id.clone())));
            }
            if f.near.is_empty() {
                l.item(g::WIFI[4], true, tr("Looking for it…"), "", tr("Cancel"), Act::Friend(Fr::Meet(false)));
            }
            l.note(tr("Open KDE Connect on phone, or this page on the other PC, and search on both. Same network required."));
            if st.shared.public {
                l.button(tr("Windows treats this network as public"), tr("Firewall blocks your phone. Set this network to Private if it is yours"), tr("Open"), Act::Url("ms-settings:network".into()));
            }
        }
        if let Some(w) = f.over {
            l.note(match w {
                Why::No => tr("It said no. Try again and agree on both of them."),
                Why::Late => tr("Timed out. Retry and accept on the other device within 30 seconds."),
                Why::Clocks => tr("Device clocks do not match. Sync time on both and retry."),
            });
        }
    }
    if cfg.friends.iter().any(|x| !x.kind.computer()) {
        l.section(tr("With the phone"));
        l.toggle(tr("Use it as a touchpad and keyboard"), tr("KDE Connect remote input; anyone holding the phone can control this PC"), cfg.pad, |c| c.link.pad ^= true);
        l.button(tr("See its screen here"), tr("Uses free scrcpy; requires USB debugging and a cable the first time"), tr("Show"), Act::Friend(Fr::Screen));
    }
    l.note(tr("Allow private networks when Windows asks about incoming connections."));
}
fn one(l: &mut List, x: &Friend) {
    let st = l.ui.st;
    let f = &st.friends;
    let here = f.here.contains_key(&x.id);
    l.section(&x.name);
    let sub = match (here, f.battery.get(&x.id)) {
        (true, Some((b, plugged))) => format!("{} · {b}%{}", tr("Connected"), if *plugged { " ⚡" } else { "" }),
        (true, None) => tr("Connected").to_string(),
        _ => tr("Not here right now").to_string(),
    };
    let remove = (tr("Remove"), Act::Friend(Fr::Remove(x.id.clone())));
    if here {
        let mut v = vec![remove];
        if !x.kind.computer() {
            v.push((tr("Let it ring"), Act::Friend(Fr::Find(x.id.clone()))));
        }
        if !x.clipboard {
            v.push((tr("Send clipboard"), Act::Friend(Fr::Clipboard(x.id.clone()))));
        }
        v.push((tr("Send files…"), Act::Friend(Fr::Files(x.id.clone()))));
        l.buttons(&sub, "", &v);
    } else {
        l.buttons(&sub, "", &[remove]);
    }
    let sub = if x.kind.computer() { tr("What you copy on one can be pasted on the other") } else { tr("PC clipboard syncs to phone; on phone press “Send clipboard” to send back") };
    l.switch(tr("One clipboard"), sub, x.clipboard, change(&x.id, |x| x.clipboard ^= true));
    if x.kind.computer() {
        l.switch(tr("One pointer and keyboard"), tr("Move the pointer past the screen edge; Ctrl+Alt+Esc brings it back"), x.reach, change(&x.id, |x| x.reach ^= true));
        if x.reach {
            let name = |s: Side| match s {
                Side::Left => tr("On the left"),
                Side::Right => tr("On the right"),
                Side::Top => tr("Above"),
                Side::Bottom => tr("Below"),
            };
            let all: Vec<_> = Side::ALL
                .iter()
                .map(|s| {
                    (name(*s).to_string(), x.side == *s, {
                        let s = *s;
                        change(&x.id, move |x| x.side = s)
                    })
                })
                .collect();
            l.menu(tr("Where it stands"), tr("Relative to this PC; enable the toggle above on both computers"), &all);
        }
        return;
    }
    l.switch(tr("Notifications"), tr("Reply here; dismissing clears them on the phone too"), x.notes, change(&x.id, |x| x.notes ^= true));
    l.switch(tr("Calls"), tr("See who is calling"), x.calls, change(&x.id, |x| x.calls ^= true));
    l.switch(tr("Music"), tr("Displays phone media here and lets the phone control PC playback"), x.music, change(&x.id, |x| x.music ^= true));
}
/// Both show it, and somebody has to compare.
fn code(l: &mut List) {
    let Some(s) = &l.ui.st.friends.shown else { return };
    l.section(tr("Do codes match?"));
    let Some(r) = l.block(134.0) else { return };
    let ui = &mut *l.ui;
    let c = ui.c;
    ui.card(r);
    let mut a = r.inset(16.0, 14.0);
    let mut low = a.cut_bottom(32.0);
    let (x, y) = s.code.split_at(s.code.len() / 2);
    ui.center(&format!("{x} {y}"), a.cut_top(44.0), 34.0, 600, c.text);
    let say = if s.ask { tr("{} wants to connect and shows the same code") } else { tr("{} shows the same code? Then say yes there") };
    ui.center(&say.replace("{}", &s.name), a.cut_top(22.0), 13.0, 400, c.dim);
    let half = |r: &mut Rect| {
        let q = r.cut_left((r.w - 10.0) / 2.0);
        r.cut_left(10.0);
        q
    };
    if s.ask {
        ui.button(half(&mut low), None, tr("No"), Kind::Normal, Act::Friend(Fr::Same(false)));
        ui.button(low, None, tr("Yes, connect"), Kind::Primary, Act::Friend(Fr::Same(true))).detail = s.code.clone();
    } else {
        ui.button(low, None, tr("Cancel"), Kind::Normal, Act::Friend(Fr::Same(false))).detail = s.code.clone();
    }
}

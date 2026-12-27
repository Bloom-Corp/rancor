//! The page about another computer: taking everything there, what came from one, and a stick for a new one.
use super::settings::List;
use crate::moving::Mv;
use crate::state::*;
use crate::ui::g;
use rancor_core::answer::FOLDERS;
use rancor_core::date::Date;
use rancor_core::i18n::{long_date, plural, tr};
use rancor_platform::util;

pub fn folder(n: &str) -> &'static str {
    match n {
        "Desktop" => tr("Desktop"),
        "Documents" => tr("Documents"),
        "Downloads" => tr("Downloads"),
        "Music" => tr("Music"),
        "Pictures" => tr("Pictures"),
        _ => tr("Videos"),
    }
}
pub(super) fn rows(l: &mut List) {
    let m = &l.ui.st.moving;
    if let Some(f) = &m.found {
        l.section(&match f.what.from.as_str() {
            "" => tr("From another computer").to_string(),
            n => format!("{} {n}", tr("From the computer")),
        });
        if f.settings {
            l.button(tr("Rancor as it was there"), tr("Settings, to-dos, events, notes and layouts (backs up current setup)"), tr("Bring over"), Act::Moving(Mv::Settings));
        }
        if !f.what.apps.is_empty() {
            let n = plural(f.what.apps.len() as u64, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]);
            l.button(&n, tr("App centre downloads your chosen apps from their publishers"), tr("Choose…"), Act::Moving(Mv::Install));
        }
        if !f.what.folders.is_empty() {
            let v: Vec<_> = f.what.folders.iter().map(|n| folder(n)).collect();
            l.button(&v.join(", "), tr("Copies into matching folders without overwriting existing files"), tr("Copy"), Act::Moving(Mv::Files));
        }
        l.note(&format!("{} {}", tr("Packed on"), long_date(Date::of(f.what.made + util::local_now() - util::now()))));
    }
    l.section(tr("Take everything along"));
    for (i, n) in FOLDERS.iter().enumerate() {
        l.switch(folder(n), "", m.folders[i], Act::Moving(Mv::Folder(i)));
    }
    l.switch(tr("The list of apps"), tr("Apps that winget can reinstall automatically"), m.apps, Act::Moving(Mv::Apps));
    l.button(tr("Pack it"), tr("Packs data and Rancor settings onto a drive or network folder"), tr("Choose where…"), Act::Moving(Mv::Pack));
    l.note(tr("Plain unencrypted folder named “Rancor move”: keep it safe. Passwords and cloud-only files are excluded."));
    l.section(tr("Moving in"));
    l.button(tr("Something from another computer"), tr("Choose the folder “Rancor move”, or the disk it is on"), tr("Choose…"), Act::Moving(Mv::Look));
    l.section(tr("A stick for a new computer"));
    if m.sticks.is_empty() {
        l.button(
            tr("No stick with Windows on it"),
            tr("Create one free with Microsoft’s tool, plug it in, then reopen this page"),
            tr("Get the tool"),
            Act::Url("https://www.microsoft.com/software-download/windows11".into()),
        );
    }
    for s in &m.sticks {
        let name = if s.label.is_empty() { format!("{}:", s.letter) } else { format!("{} ({}:)", s.label, s.letter) };
        if s.taken {
            l.item(g::STICK, false, &name, tr("Existing custom answer file kept untouched"), "", Act::Close);
        } else if s.ours {
            l.item(g::STICK, true, &name, tr("Rancor comes along"), tr("Take it off"), Act::Moving(Mv::Stick(s.letter, false)));
        } else {
            l.item(g::STICK, false, &name, tr("Unmodified Microsoft Windows installer"), tr("Add Rancor"), Act::Moving(Mv::Stick(s.letter, true)));
        }
    }
    l.note(tr(
        "Adds two files; the rest stays untouched. Setup asks for disk, Wi-Fi, name and PIN, and Rancor starts at first sign-in. If “Rancor move” is also on the stick, it offers to unpack it.",
    ));
}

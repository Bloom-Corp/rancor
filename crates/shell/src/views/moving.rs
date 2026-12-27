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
            l.button(tr("Rancor as it was there"), tr("Settings, to-dos, events, notes and layouts. What is here now is kept as a file"), tr("Bring over"), Act::Moving(Mv::Settings));
        }
        if !f.what.apps.is_empty() {
            let n = plural(f.what.apps.len() as u64, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"]);
            l.button(&n, tr("The App centre gets them from their makers. You choose which"), tr("Choose…"), Act::Moving(Mv::Install));
        }
        if !f.what.folders.is_empty() {
            let v: Vec<_> = f.what.folders.iter().map(|n| folder(n)).collect();
            l.button(&v.join(", "), tr("Into the same folders here. Nothing that is here already is replaced"), tr("Copy"), Act::Moving(Mv::Files));
        }
        l.note(&format!("{} {}", tr("Packed on"), long_date(Date::of(f.what.made + util::local_now() - util::now()))));
    }
    l.section(tr("Take everything along"));
    for (i, n) in FOLDERS.iter().enumerate() {
        l.switch(folder(n), "", m.folders[i], Act::Moving(Mv::Folder(i)));
    }
    l.switch(tr("The list of apps"), tr("Those that the installer of Windows can get again"), m.apps, Act::Moving(Mv::Apps));
    l.button(tr("Pack it"), tr("With the settings of Rancor, onto a stick, a disk or another computer in the house"), tr("Choose where…"), Act::Moving(Mv::Pack));
    l.note(tr("It is a plain folder called “Rancor move”. Nothing in it is locked, so take care who gets it. Passwords do not go along, and neither do files that are only in the cloud."));
    l.section(tr("Moving in"));
    l.button(tr("Something from another computer"), tr("Choose the folder “Rancor move”, or the disk it is on"), tr("Choose…"), Act::Moving(Mv::Look));
    l.section(tr("A stick for a new computer"));
    if m.sticks.is_empty() {
        l.button(
            tr("No stick with Windows on it"),
            tr("Microsoft's own tool makes one for free. Plug it in then, and open this page again"),
            tr("Get the tool"),
            Act::Url("https://www.microsoft.com/software-download/windows11".into()),
        );
    }
    for s in &m.sticks {
        let name = if s.label.is_empty() { format!("{}:", s.letter) } else { format!("{} ({}:)", s.label, s.letter) };
        if s.taken {
            l.item(g::STICK, false, &name, tr("Somebody has put answers of their own on it, and they stay"), "", Act::Close);
        } else if s.ours {
            l.item(g::STICK, true, &name, tr("Rancor comes along"), tr("Take it off"), Act::Moving(Mv::Stick(s.letter, false)));
        } else {
            l.item(g::STICK, false, &name, tr("The setup of Windows, as Microsoft made it"), tr("Add Rancor"), Act::Moving(Mv::Stick(s.letter, true)));
        }
    }
    l.note(tr("Two files are added; the rest of the stick stays as it is. The new computer then asks for the disk, the Wi-Fi, your name and your PIN, and Rancor is there after the first sign-in. If a packed folder lies on the stick as well, it offers to unpack it."));
}

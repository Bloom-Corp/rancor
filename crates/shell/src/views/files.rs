//! The settings for files: rules for folders, what was done by them, and what Rancor keeps for its tools.
use super::settings::List;
use crate::rules::{age, title, what, Trouble};
use crate::state::*;
use rancor_core::i18n::{capital, plural, tr};
use rancor_core::rules::{ready, Of, Rule, Then, AGES, MOST};
use std::rc::Rc;

fn change(n: usize, f: impl Fn(&mut Rule) + 'static) -> Act {
    Act::Set(Rc::new(move |c| {
        if let Some(r) = c.rules.get_mut(n) {
            f(r)
        }
    }))
}
fn files(n: usize) -> String {
    plural(n as u64, "file", "files", ["plik", "pliki", "plików"])
}
/// What it would do now, or when it does something next.
fn sight(st: &State, n: usize, r: &Rule) -> String {
    let Some(s) = st.sights.get(n) else { return what(r) };
    let more = match s.trouble {
        Some(Trouble::Gone) if r.then == Then::Folder && r.to.is_empty() => tr("Choose where to").to_string(),
        Some(Trouble::Gone) => tr("This folder is not there").into(),
        Some(Trouble::NoBin) => tr("No Recycle Bin on this folder; nothing will be deleted").into(),
        None if !s.files.is_empty() => {
            let some = s.files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
            format!("{} {}: {some}{}", if r.on { tr("Now") } else { tr("Would take") }, files(s.files.len()), if s.files.len() > 3 { "…" } else { "" })
        }
        None => match s.next {
            Some(t) => format!("{} {}", tr("Next:"), rancor_core::listing::when(t, st.now, st.h24())),
            None => tr("Nothing to do now").into(),
        },
    };
    format!("{}. {more}", what(r))
}

pub(super) fn page(l: &mut List) {
    let st = l.ui.st;
    let all = &st.cfg.rules;
    l.section(tr("Folder rules"));
    let at = st.rule.min(all.len().saturating_sub(1));
    for (i, r) in all.iter().enumerate() {
        l.rule(&title(r), &sight(st, i, r), r.on, i == at, change(i, |r| r.on ^= true), Act::Rule(i));
    }
    if all.len() < MOST {
        let more: Vec<_> = ready()
            .into_iter()
            .filter(|r| !all.iter().any(|a| (&a.folder, a.of, a.then) == (&r.folder, r.of, r.then)))
            .map(|r| (format!("{}: {}", title(&r), what(&r)), false, Act::NewRule(r)))
            .collect();
        let sub = if all.is_empty() { tr("Automatic folder rules; previews matches before you enable them") } else { "" };
        l.buttons(tr("Another rule"), sub, &[(tr("Ready ones…"), Act::Choose(Rc::new(more))), (tr("For a folder…"), Act::RuleFolder(None, false))]);
    }
    if let Some(r) = all.get(at) {
        l.section(&title(r));
        l.button(tr("Folder"), &crate::rules::place(&r.folder), tr("Choose…"), Act::RuleFolder(Some(at), false));
        l.menu(tr("Which files"), "", &Of::ALL.map(|o| (o.name().to_string(), r.of == o, change(at, move |r| r.of = o))));
        let ages: Vec<_> = AGES.into_iter().map(|d| (capital(&age(d)), r.days == d, change(at, move |r| r.days = d))).collect();
        l.menu(tr("When"), tr("Counted since the file was added or last modified"), &ages);
        l.menu(tr("What happens"), "", &Then::ALL.map(|t| (t.name().to_string(), r.then == t, change(at, move |r| r.then = t))));
        if r.then == Then::Folder {
            l.button(tr("Into the folder"), &r.to, tr("Choose…"), Act::RuleFolder(Some(at), true));
        }
        if let Some(s) = st.sights.get(at).filter(|s| s.files.len() > 3) {
            let n = s.files.len();
            let mut v = s.files.iter().take(40).cloned().collect::<Vec<_>>().join(", ");
            if n > 40 {
                v.push('…');
            }
            l.note(&v);
        }
        l.button(
            tr("Forget this rule"),
            "",
            tr("Remove"),
            Act::Set(Rc::new(move |c| {
                if at < c.rules.len() {
                    c.rules.remove(at);
                }
            })),
        );
        l.note(tr("Folders, shortcuts and hidden files are skipped. Actions can be undone for a week."));
    }
    if !st.diary.deeds.is_empty() {
        l.section(tr("Done in the last week"));
        for d in st.diary.deeds.iter().take(30) {
            let when = rancor_core::listing::when(d.at, st.now, st.h24());
            l.button(&format!("{} · {when}", files(d.files)), &d.rule, tr("Undo"), Act::Unrule(d.at, d.rule.clone()));
        }
    }

    l.section(tr("Kept for the tools"));
    let (model, sign) = st.kept;
    if model {
        l.button(tr("Cutout and face-blur models"), &crate::files::kit::size(rancor_platform::cutout::SIZE as u64), tr("Remove"), Act::Forget(true));
    } else {
        l.value(tr("Cutout and face-blur models"), tr("Not downloaded; fetches on use"));
    }
    if sign {
        l.button(tr("Your signature"), tr("Encrypted for your Windows account only"), tr("Remove"), Act::Forget(false));
    } else {
        l.value(tr("Your signature"), tr("Not drawn yet"));
    }
}

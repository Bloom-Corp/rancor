//! The rest of what is in the settings of Windows. Each page is only looked at while it is open, and on a thread of
//! its own: some of these take seconds.
pub mod account;
pub mod ease;
pub mod links;
pub mod printers;
pub mod region;
pub mod rights;
pub mod updates;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Links,
    Printers,
    Region,
    Rights,
    Ease,
    Updates,
    Account,
}
/// What was found. Only the part that was asked for is new.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Links(links::Links),
    Printers(printers::Printers),
    Region(region::Region),
    Rights(Vec<rights::Right>),
    Ease(ease::Ease),
    Updates(updates::Updates),
    When(updates::When),
    Account(account::Account),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knobs {
    pub links: links::Links,
    pub printers: printers::Printers,
    pub region: region::Region,
    pub rights: Vec<rights::Right>,
    pub ease: ease::Ease,
    pub updates: updates::Updates,
    pub account: account::Account,
}
impl Knobs {
    /// Whether anything is different now.
    pub fn take(&mut self, f: Found) -> bool {
        fn swap<T: PartialEq>(a: &mut T, b: T) -> bool {
            let new = *a != b;
            *a = b;
            new
        }
        match f {
            Found::Links(x) => swap(&mut self.links, x),
            Found::Printers(x) => swap(&mut self.printers, x),
            Found::Region(x) => swap(&mut self.region, x),
            Found::Rights(x) => swap(&mut self.rights, x),
            Found::Ease(x) => swap(&mut self.ease, x),
            Found::Updates(x) => swap(&mut self.updates, x),
            Found::When(x) => swap(&mut self.updates.when, x),
            Found::Account(x) => swap(&mut self.account, x),
        }
    }
}
#[derive(Clone, Debug)]
pub enum Do {
    Links(links::Do),
    Printers(printers::Do),
    Region(region::Do),
    Rights(rights::Do),
    Ease(ease::Do),
    Updates(updates::Do),
    Account(account::Do),
}
impl Do {
    pub fn side(&self) -> Side {
        match self {
            Do::Links(_) => Side::Links,
            Do::Printers(_) => Side::Printers,
            Do::Region(_) => Side::Region,
            Do::Rights(_) => Side::Rights,
            Do::Ease(_) => Side::Ease,
            Do::Updates(_) => Side::Updates,
            Do::Account(_) => Side::Account,
        }
    }
}
pub fn look(s: Side) -> Found {
    match s {
        Side::Links => Found::Links(links::look()),
        Side::Printers => Found::Printers(printers::look()),
        Side::Region => Found::Region(region::look()),
        Side::Rights => Found::Rights(rights::look()),
        Side::Ease => Found::Ease(ease::look()),
        Side::Updates => Found::Updates(updates::look()),
        Side::Account => Found::Account(account::look()),
    }
}
/// `false`: Windows did not take it.
pub fn change(d: &Do) -> bool {
    match d {
        Do::Links(d) => links::change(d),
        Do::Printers(d) => printers::change(d),
        Do::Region(d) => region::change(d),
        Do::Rights(d) => rights::change(d),
        Do::Ease(d) => ease::change(d),
        Do::Updates(d) => updates::change(d),
        Do::Account(d) => account::change(d),
    }
}
/// Run something of Windows out of sight, and wait for it.
fn quiet(exe: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let exe = crate::util::expand(&format!(r"%SystemRoot%\System32\{exe}"));
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Only what can be said about any computer; the times are for whoever looks.
    #[test]
    fn all_of_them_answer() {
        for s in [Side::Links, Side::Printers, Side::Region, Side::Rights, Side::Ease, Side::Account] {
            let t = std::time::Instant::now();
            let f = look(s);
            println!("{s:?} {:?}", t.elapsed());
            match f {
                Found::Links(l) => println!("vpns {} known {} ip {} router {} dns {} hotspot {}", l.vpns.len(), l.known.len(), l.ip.len(), !l.router.is_empty(), l.dns.len(), l.hotspot.is_some()),
                Found::Printers(p) => println!("printers {}", p.all.len()),
                Found::Account(a) => {
                    println!("admin {} microsoft {} asks {:?} walks {}", a.admin, !a.microsoft.is_empty(), a.asks, a.walks);
                    assert!(!a.name.is_empty());
                }
                _ => {}
            }
        }
        println!("night {:?}", crate::system::look().night);
    }
}

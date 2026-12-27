//! Finding, installing, updating and removing programs with Windows' own installer (winget). It runs
//! in a process of its own and asks for permission itself where that is needed.
use crate::store_api::*;
use rancor_core::leftover::key;
use rancor_core::order::Order as _;
use rancor_core::shop;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Com::*;

/// The names under which the installer offers its parts to other programs.
const MANAGER: u128 = 0xC53A4F16_787E_42A4_B304_29EFFB4BF597;
const FIND: u128 = 0x572DED96_9C60_4526_8F92_EE7D91D38C1A;
const COMPOSITE: u128 = 0x526534B8_7E46_47C8_8416_B1685C327D37;
const INSTALL: u128 = 0x1095F097_EB96_453B_B4E6_1613637F3B14;
const UNINSTALL: u128 = 0xE1D9A11E_9F85_4D87_9C17_2B93143ADB8D;
const FILTER: u128 = 0xD02C9DAF_99DC_429C_B503_4E504E4AB000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub maker: String,
    /// The newest version there is, if the installer knows it.
    pub newest: String,
    /// The version that is on this computer.
    pub here: Option<String>,
    pub update: bool,
    /// What its picture is made from: the name Windows knows the app by, or a file.
    pub icon: String,
    /// It is in the list, so it can be had again.
    pub listed: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    pub about: String,
    pub site: String,
    pub news: String,
    pub news_at: String,
    pub licence: String,
    pub privacy: String,
    pub maker: String,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Waiting,
    /// How much of it is here, from 0 to 1, and how many bytes it is.
    Loading(f32, u64),
    Installing,
    Removing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Install,
    Update,
    Remove,
}
pub enum Cmd {
    /// What there is by this name; the number comes back with the answer.
    Find(String, u32),
    /// How things stand with these.
    Look(Vec<String>),
    /// Everything on this computer.
    Mine,
    More(String),
    Do(Do, String),
    Stop(String),
}
#[derive(Clone, Debug)]
pub enum Say {
    Found(u32, Vec<App>),
    Looked(Vec<App>),
    Mine(Vec<App>),
    More(String, More),
    Step(String, Step),
    /// What became of it: nothing, or why not.
    Done(Do, String, Option<Why>),
    /// The installer cannot be reached at all.
    Broken(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    Stopped,
    NoNetwork,
    /// There is nothing for this computer.
    NotForUs,
    Forbidden,
    /// Windows' word for it, and its number.
    Other(String, u32),
}

fn make<T: Interface>(id: u128) -> Result<T> {
    unsafe { CoCreateInstance(&GUID::from_u128(id), None, CLSCTX_LOCAL_SERVER) }
}
type Known = Arc<Mutex<HashMap<String, CatalogPackage>>>;
type Tell = Arc<dyn Fn(Say) + Send + Sync>;
trait Stop: Send {
    fn stop(&self);
}
impl<T: RuntimeType + 'static, P: RuntimeType + 'static> Stop for windows_future::IAsyncOperationWithProgress<T, P> {
    fn stop(&self) {
        let _ = self.cast::<windows_future::IAsyncInfo>().and_then(|i| i.Cancel());
    }
}
#[derive(Clone)]
struct Shop {
    pm: PackageManager,
    tell: Tell,
    known: Known,
    going: Going,
    /// It remembers what was here when it was opened, so it is opened again now and then.
    all: Arc<Mutex<Option<(Instant, PackageCatalog)>>>,
}
impl Shop {
    /// Programs that can be had, together with what is known about them here; or only those that are here.
    fn catalog(&self, here: bool) -> Result<PackageCatalog> {
        let o: CreateCompositePackageCatalogOptions = make(COMPOSITE)?;
        let r = self.pm.GetPredefinedPackageCatalog(PredefinedPackageCatalog::OpenWindowsCatalog)?;
        o.Catalogs()?.Append(&r)?;
        o.SetCompositeSearchBehavior(if here { CompositeSearchBehavior::LocalCatalogs } else { CompositeSearchBehavior::RemotePackagesFromAllCatalogs })?;
        let c = self.pm.CreateCompositePackageCatalog(&o)?.Connect()?;
        if c.Status()? != ConnectResultStatus::Ok {
            return Err(c.ExtendedErrorCode().map(Error::from_hresult).unwrap_or_else(|e| e));
        }
        c.PackageCatalog()
    }
    fn everything(&self) -> Result<PackageCatalog> {
        let mut all = self.all.lock().unwrap();
        if all.as_ref().is_none_or(|a| a.0.elapsed() > Duration::from_secs(60)) {
            *all = Some((Instant::now(), self.catalog(false)?));
        }
        Ok(all.as_ref().unwrap().1.clone())
    }
    fn filter(field: PackageMatchField, how: PackageFieldMatchOption, what: &str) -> Result<PackageMatchFilter> {
        let f: PackageMatchFilter = make(FILTER)?;
        f.SetField(field)?;
        f.SetOption(how)?;
        f.SetValue(&HSTRING::from(what))?;
        Ok(f)
    }
    fn ask(&self, c: &PackageCatalog, any: Vec<PackageMatchFilter>, most: u32) -> Result<Vec<CatalogPackage>> {
        let o: FindPackagesOptions = make(FIND)?;
        for f in any {
            o.Selectors()?.Append(&f)?;
        }
        if most > 0 {
            o.SetResultLimit(most)?;
        }
        let r = c.FindPackages(&o)?;
        if r.Status()? != FindPackagesResultStatus::Ok {
            return Err(r.ExtendedErrorCode().map(Error::from_hresult).unwrap_or_else(|e| e));
        }
        let m = r.Matches()?;
        (0..m.Size()?).map(|i| m.GetAt(i)?.CatalogPackage()).collect()
    }
    fn app(&self, p: &CatalogPackage) -> Result<App> {
        let id = p.Id()?.to_string();
        let here = p.InstalledVersion().and_then(|v| v.Version()).ok().map(|v| v.to_string());
        let newest = p.DefaultInstallVersion();
        let maker = newest.as_ref().ok().or(p.InstalledVersion().ok().as_ref()).and_then(|v| v.Publisher().ok()).map(|s| s.to_string()).unwrap_or_default();
        let a = App {
            name: p.Name()?.to_string(),
            maker,
            newest: newest.as_ref().ok().and_then(|v| v.Version().ok()).map(|s| s.to_string()).unwrap_or_default(),
            update: here.is_some() && p.IsUpdateAvailable().unwrap_or(false),
            here,
            icon: String::new(),
            listed: newest.is_ok(),
            id: id.clone(),
        };
        self.known.lock().unwrap().insert(id, p.clone());
        Ok(a)
    }
    fn find(&self, q: &str) -> Result<Vec<App>> {
        let c = self.everything()?;
        use PackageFieldMatchOption as How;
        let any = vec![
            Self::filter(PackageMatchField::Name, How::ContainsCaseInsensitive, q)?,
            Self::filter(PackageMatchField::Moniker, How::ContainsCaseInsensitive, q)?,
            Self::filter(PackageMatchField::Id, How::ContainsCaseInsensitive, q)?,
        ];
        let mut v: Vec<App> = self.ask(&c, any, 60)?.iter().filter_map(|p| self.app(p).ok()).collect();
        let k = q.to_lowercase();
        // What is called exactly that comes first, then what begins like it; among equals the well-known ones.
        v.order_key(|a| {
            let n = a.name.to_lowercase();
            let known = shop::pick(&a.id).is_none();
            (
                if n == k {
                    0
                } else if n.starts_with(&k) {
                    1
                } else if n.contains(&k) {
                    2
                } else {
                    3
                },
                known,
                n.len(),
            )
        });
        dress(&mut v);
        Ok(v)
    }
    fn look(&self, ids: &[String]) -> Result<Vec<App>> {
        let c = self.everything()?;
        let any = ids.iter().map(|i| Self::filter(PackageMatchField::Id, PackageFieldMatchOption::EqualsCaseInsensitive, i)).collect::<Result<Vec<_>>>()?;
        let mut v: Vec<App> = self.ask(&c, any, 0)?.iter().filter_map(|p| self.app(p).ok()).collect();
        dress(&mut v);
        Ok(v)
    }
    fn mine(&self) -> Result<Vec<App>> {
        let c = self.catalog(true)?;
        let mut v: Vec<App> = self.ask(&c, vec![], 0)?.iter().filter_map(|p| self.app(p).ok()).filter(|a| a.here.is_some()).collect();
        dress(&mut v);
        // Parts of Windows and of other programs that nobody has asked for have no place in the Start menu.
        v.retain(|a| !a.id.starts_with("MSIX\\") || !a.icon.is_empty());
        v.order_key(|a| a.name.to_lowercase());
        v.dedup_by(|a, b| a.name == b.name && a.here == b.here);
        Ok(v)
    }
    fn package(&self, id: &str) -> Result<CatalogPackage> {
        if let Some(p) = self.known.lock().unwrap().get(id) {
            return Ok(p.clone());
        }
        self.look(&[id.to_string()])?;
        self.known.lock().unwrap().get(id).cloned().ok_or_else(|| Error::from_hresult(HRESULT(0x80070490u32 as i32)))
    }
    fn more(&self, id: &str) -> Result<More> {
        let p = self.package(id)?;
        let m = p.DefaultInstallVersion().or_else(|_| p.InstalledVersion())?.GetCatalogPackageMetadata()?;
        let s = |r: Result<HSTRING>| r.map(|s| s.to_string()).unwrap_or_default();
        let long = s(m.Description());
        let site = s(m.PackageUrl());
        Ok(More {
            about: if long.is_empty() { s(m.ShortDescription()) } else { long },
            site: if site.is_empty() { s(m.PublisherUrl()) } else { site },
            news: s(m.ReleaseNotes()),
            news_at: s(m.ReleaseNotesUrl()),
            licence: s(m.License()),
            privacy: s(m.PrivacyUrl()),
            maker: s(m.Publisher()),
        })
    }
    fn act(&self, what: Do, id: String) {
        let p = match self.package(&id) {
            Ok(p) => p,
            Err(e) => return (self.tell)(Say::Done(what, id, Some(why(&e)))),
        };
        (self.tell)(Say::Step(id.clone(), Step::Waiting));
        let me = self.clone();
        // Each on its own, so that several can go on at once and the list stays usable.
        crate::util::thread("install", move || {
            let (tell, going) = (&me.tell, &me.going);
            let mut r = if what == Do::Remove { remove(&me.pm, &p, &id, tell, going) } else { install(&me.pm, &p, &id, what, tell, going) };
            going.lock().unwrap().remove(&id);
            if what == Do::Remove && matches!(r, Ok(None)) {
                // Many removers go on for a moment after they have said that they are done.
                let here = || {
                    *me.all.lock().unwrap() = None;
                    me.look(std::slice::from_ref(&id)).is_ok_and(|v| v.iter().any(|a| a.here.is_some()))
                };
                let until = Instant::now() + Duration::from_secs(20);
                while here() {
                    if Instant::now() > until {
                        // Somebody has said no in its window.
                        r = Ok(Some(Why::Stopped));
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(700));
                }
            }
            *me.all.lock().unwrap() = None;
            tell(Say::Done(what, id, r.unwrap_or_else(|e| Some(why(&e)))));
        });
    }
}
type Going = Arc<Mutex<HashMap<String, Box<dyn Stop>>>>;
fn install(pm: &PackageManager, p: &CatalogPackage, id: &str, what: Do, tell: &Tell, going: &Going) -> Result<Option<Why>> {
    let o: InstallOptions = make(INSTALL)?;
    o.SetPackageInstallMode(PackageInstallMode::Silent)?;
    o.SetAcceptPackageAgreements(true)?;
    let op = if what == Do::Update { pm.UpgradePackageAsync(p, &o)? } else { pm.InstallPackageAsync(p, &o)? };
    let (t, name) = (tell.clone(), id.to_string());
    op.SetProgress(&windows_future::AsyncOperationProgressHandler::new(move |_, s: Ref<InstallProgress>| {
        if let Some(s) = s.as_ref() {
            t(Say::Step(
                name.clone(),
                match s.State {
                    PackageInstallProgressState::Queued => Step::Waiting,
                    PackageInstallProgressState::Downloading => Step::Loading(s.DownloadProgress as f32, s.BytesRequired),
                    _ => Step::Installing,
                },
            ));
        }
        Ok(())
    }))?;
    going.lock().unwrap().insert(id.into(), Box::new(op.clone()));
    let r = op.join()?;
    let e = r.ExtendedErrorCode().unwrap_or_default();
    Ok(match r.Status()? {
        InstallResultStatus::Ok => None,
        InstallResultStatus::BlockedByPolicy => Some(Why::Forbidden),
        InstallResultStatus::DownloadError | InstallResultStatus::CatalogError => Some(Why::NoNetwork),
        InstallResultStatus::NoApplicableInstallers | InstallResultStatus::NoApplicableUpgrade => Some(Why::NotForUs),
        _ => Some(failed(e, r.InstallerErrorCode().unwrap_or(0))),
    })
}
fn remove(pm: &PackageManager, p: &CatalogPackage, id: &str, tell: &Tell, going: &Going) -> Result<Option<Why>> {
    let o: UninstallOptions = make(UNINSTALL)?;
    o.SetPackageUninstallMode(PackageUninstallMode::Silent)?;
    let op = pm.UninstallPackageAsync(p, &o)?;
    tell(Say::Step(id.into(), Step::Removing));
    going.lock().unwrap().insert(id.into(), Box::new(op.clone()));
    let r = op.join()?;
    Ok(match r.Status()? {
        UninstallResultStatus::Ok => None,
        UninstallResultStatus::BlockedByPolicy => Some(Why::Forbidden),
        _ => Some(failed(r.ExtendedErrorCode().unwrap_or_default(), r.UninstallerErrorCode().unwrap_or(0))),
    })
}
/// Somebody has said no to the question of Windows, or in the installer itself.
fn refused(code: u32) -> bool {
    matches!(code, 1602 | 1223 | 0x8007_04C7 | 0x8000_4004 | 0x8007_0642 | 0x8A15_010C)
}
fn failed(e: HRESULT, installer: u32) -> Why {
    if refused(installer) || refused(e.0 as u32) {
        return Why::Stopped;
    }
    let code = if installer != 0 { installer } else { e.0 as u32 };
    Why::Other(Error::from_hresult(if installer != 0 && installer < 0x10000 { HRESULT::from_win32(installer) } else { e }).message(), code)
}
fn why(e: &Error) -> Why {
    failed(e.code(), 0)
}
/// Give those that are here the picture Windows has for them.
fn dress(v: &mut [App]) {
    if v.iter().all(|a| a.here.is_none()) {
        return;
    }
    let apps = crate::apps::installed();
    let by_name: HashMap<String, &crate::apps::App> = apps.iter().map(|a| (key(&a.name), a)).collect();
    let files = crate::apps::pictures();
    for a in v.iter_mut().filter(|a| a.here.is_some()) {
        let family = a.id.strip_prefix("MSIX\\").and_then(|f| Some(format!("{}_{}!", f.split('_').next()?, f.rsplit('_').next()?)));
        let k = key(&a.name);
        a.icon = if let Some(f) = family {
            apps.iter().find(|x| x.id.starts_with(&f)).map(|x| x.id.clone()).unwrap_or_default()
        } else if let Some(x) = by_name.get(&k) {
            x.id.clone()
        } else {
            files.iter().find(|f| key(&f.0) == k).map(|f| f.1.clone()).unwrap_or_default()
        };
    }
}

const PARTS: &str = "Microsoft.Management.Deployment.winmd";
/// Windows can only carry our questions to the installer when the description of them lies next to
/// the program that asks. The installer brings it along, so we take it from there.
fn describe() -> Result<()> {
    use windows::Management::Deployment::PackageManager as Packages;
    let all = Packages::new()?.FindPackagesByUserSecurityIdPackageFamilyName(h!(""), h!("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe"))?;
    let from = all.First()?.Current()?.InstalledPath()?.to_string();
    let from = std::path::Path::new(&from).join(PARTS);
    let to = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(PARTS))).ok_or_else(Error::empty)?;
    let size = |p: &std::path::Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if size(&to).is_none() || size(&to) != size(&from) {
        // The one that is there may be in use, and does as well.
        let there = to.exists();
        if let Err(e) = std::fs::copy(&from, &to) {
            return if there { Ok(()) } else { Err(e.into()) };
        }
    }
    Ok(())
}
/// Start the one who does it all; it ends when the sender is dropped.
pub fn open(tell: impl Fn(Say) + Send + Sync + 'static) -> Sender<Cmd> {
    let (tx, rx): (Sender<Cmd>, Receiver<Cmd>) = channel();
    let tell: Tell = Arc::new(tell);
    crate::util::thread("store", move || {
        let pm = match describe().and_then(|_| make::<PackageManager>(MANAGER)) {
            Ok(p) => p,
            Err(e) => return tell(Say::Broken(e.message())),
        };
        let mut s = Shop { pm, tell: tell.clone(), known: Default::default(), going: Default::default(), all: Default::default() };
        while let Ok(c) = rx.recv() {
            if let Cmd::Mine | Cmd::More(_) = c {
                // These take their time, and nobody has to wait for them.
                let s = s.clone();
                crate::util::thread("store", move || match c {
                    Cmd::Mine => match s.mine() {
                        Ok(v) => (s.tell)(Say::Mine(v)),
                        Err(e) => (s.tell)(Say::Broken(e.message())),
                    },
                    Cmd::More(id) => {
                        let m = s.more(&id).unwrap_or_default();
                        (s.tell)(Say::More(id, m));
                    }
                    _ => {}
                });
                continue;
            }
            let r = match c {
                Cmd::Find(q, n) => s.find(&q).map(|v| tell(Say::Found(n, v))),
                Cmd::Look(ids) => s.look(&ids).map(|v| tell(Say::Looked(v))),
                Cmd::Mine | Cmd::More(_) => Ok(()),
                Cmd::Do(what, id) => {
                    s.act(what, id);
                    Ok(())
                }
                Cmd::Stop(id) => {
                    if let Some(o) = s.going.lock().unwrap().get(&id) {
                        o.stop();
                    }
                    Ok(())
                }
            };
            if let Err(e) = r {
                // The process of the installer ends when it is idle; the next question starts a new one.
                *s.all.lock().unwrap() = None;
                s.known.lock().unwrap().clear();
                if let Ok(p) = make(MANAGER) {
                    s.pm = p;
                }
                tell(Say::Broken(e.message()));
            }
        }
    });
    tx
}

//! Folders: what is in them, what changes in them, and everything that can be done with files.
//! Copying, moving and deleting is left to the shell, which knows about the bin, about rights,
//! about names that are taken, and shows its own progress when something takes long.
use crate::image;
use crate::paper::{self, Book};
use crate::util::{hwnd, thread, to_local};
use rancor_core::listing::{Item, Kind};
use rancor_core::media::Order;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;

use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn secs(f: FILETIME) -> i64 {
    let t = (f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64;
    if t == 0 {
        0
    } else {
        to_local(t / 10_000_000 - 11_644_473_600)
    }
}
fn join(dir: &str, name: &str) -> String {
    format!("{}\\{name}", dir.trim_end_matches('\\'))
}
/// Paths longer than Windows was made for need to say so.
fn long(p: &str) -> HSTRING {
    match p.strip_prefix(r"\\") {
        _ if p.len() < 240 || p.starts_with(r"\\?\") => p.into(),
        Some(share) => format!(r"\\?\UNC\{share}").into(),
        None => format!(r"\\?\{p}").into(),
    }
}

/// Everything in a folder, in no order. Nothing of the files themselves is read.
pub fn list(dir: &str) -> Result<Vec<Item>> {
    unsafe {
        let mut d = WIN32_FIND_DATAW::default();
        let h = match FindFirstFileExW(&long(&join(dir, "*")), FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) {
            Ok(h) => h,
            // The root of an empty disk has not even the two dots.
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let mut out = vec![];
        loop {
            let name = crate::util::text(&d.cFileName);
            if name != "." && name != ".." {
                let has = |a: FILE_FLAGS_AND_ATTRIBUTES| d.dwFileAttributes & a.0 != 0;
                let folder = has(FILE_ATTRIBUTE_DIRECTORY);
                // Links to other places that old programs expect; nobody may look into them.
                let junk = has(FILE_ATTRIBUTE_SYSTEM) && has(FILE_ATTRIBUTE_HIDDEN);
                if !junk {
                    out.push(Item {
                        path: join(dir, &name),
                        kind: Kind::of(&name, folder),
                        size: if folder { 0 } else { (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64 },
                        modified: secs(d.ftLastWriteTime),
                        added: secs(d.ftCreationTime),
                        hidden: has(FILE_ATTRIBUTE_HIDDEN) || name.starts_with('.'),
                        from: None,
                        name,
                    });
                }
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
        Ok(out)
    }
}
/// One file or folder.
pub fn one(path: &str) -> Option<Item> {
    let m = std::fs::metadata(path).ok()?;
    let name = Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned());
    let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| to_local(d.as_secs() as i64));
    let (modified, added) = (secs(m.modified()), secs(m.created()));
    Some(Item { kind: Kind::of(&name, m.is_dir()), size: if m.is_dir() { 0 } else { m.len() }, modified, added, hidden: false, from: None, path: path.into(), name })
}

const RECYCLE: GUID = GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871);
/// What is in the bin, under the names it had.
pub fn bin() -> Result<Vec<Item>> {
    let mut out = vec![];
    in_bin(|i, path| unsafe {
        let two: IShellItem2 = i.cast()?;
        let name = binned(i, path)?;
        let folder = i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).is_ok_and(|a| a.0 & (SFGAO_FOLDER | SFGAO_STREAM).0 == SFGAO_FOLDER.0);
        let from = two.GetString(&PROPERTYKEY { fmtid: RECYCLE, pid: 2 }).map(crate::util::take).ok();
        let when = two.GetFileTime(&PROPERTYKEY { fmtid: RECYCLE, pid: 3 }).map_or(0, secs);
        let size = two.GetUInt64(&windows::Win32::Storage::EnhancedStorage::PKEY_Size).unwrap_or(0);
        out.push(Item { kind: Kind::of(&name, folder), name, path: path.into(), size, modified: when, added: when, hidden: false, from });
        Ok(())
    })?;
    Ok(out)
}
/// The name something in the bin had. The shell leaves the extension out when Windows is told to hide those, so ask
/// the note that lies next to every deleted file first.
fn binned(i: &IShellItem, path: &str) -> Result<String> {
    let (dir, file) = split(path);
    let note = file.strip_prefix("$R").and_then(|rest| std::fs::read(join(&dir, &format!("$I{rest}"))).ok());
    match note.and_then(|n| noted(&n)) {
        Some(was) => Ok(split(&was).1),
        None => unsafe { i.GetDisplayName(SIGDN_PARENTRELATIVEEDITING).map(crate::util::take) },
    }
}
/// The path in such a note: a version, a size and a time of eight bytes each, then the text; since Windows 10 with its length before it.
fn noted(b: &[u8]) -> Option<String> {
    let text = match b.first_chunk().map(|v| u64::from_le_bytes(*v))? {
        1 => b.get(24..)?,
        2 => b.get(28..)?,
        _ => return None,
    };
    let wide: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16(&wide).ok().filter(|p| !split(p).1.is_empty())
}
fn in_bin(mut f: impl FnMut(&IShellItem, &str) -> Result<()>) -> Result<()> {
    unsafe {
        let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = bin.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            let mut n = 0;
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Ok(());
            }
            let Some(i) = one[0].take() else { return Ok(()) };
            let path = i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(crate::util::take).unwrap_or_default();
            // Something odd in the bin is no reason to show nothing.
            let _ = f(&i, &path);
        }
    }
}

/// The folders every user has, wherever they were moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    Screenshots,
}
pub fn known(k: Known) -> Option<String> {
    let id = match k {
        Known::Home => FOLDERID_Profile,
        Known::Desktop => FOLDERID_Desktop,
        Known::Documents => FOLDERID_Documents,
        Known::Downloads => FOLDERID_Downloads,
        Known::Pictures => FOLDERID_Pictures,
        Known::Music => FOLDERID_Music,
        Known::Videos => FOLDERID_Videos,
        Known::Screenshots => FOLDERID_Screenshots,
    };
    unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None) }.ok().map(crate::util::take).filter(|p| !p.is_empty())
}
/// The number Windows gives a file, and that of its disk. It stays when the file is moved there or renamed.
pub fn identity(path: &str) -> Option<(u64, u64)> {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let h = CreateFileW(&HSTRING::from(path), FILE_READ_ATTRIBUTES.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).ok()?;
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        let ok = GetFileInformationByHandle(h, &mut i).is_ok();
        let _ = CloseHandle(h);
        ok.then_some((i.dwVolumeSerialNumber as u64, (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64))
    }
}
/// Where the file with this number is now. `near`: some path on the same disk.
pub fn whereabouts(id: (u64, u64), near: &str) -> Option<String> {
    unsafe {
        let root = near.get(..3).filter(|r| r.ends_with(":\\"))?;
        if identity(root)?.0 != id.0 {
            return None;
        }
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let disk = CreateFileW(&HSTRING::from(root), FILE_READ_ATTRIBUTES.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).ok()?;
        let d = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: FileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id.1 as i64 } };
        let h = OpenFileById(disk, &d, FILE_READ_ATTRIBUTES.0, share, None, FILE_FLAG_BACKUP_SEMANTICS);
        let _ = CloseHandle(disk);
        let h = h.ok()?;
        let mut b = [0u16; 1024];
        let n = GetFinalPathNameByHandleW(h, &mut b, FILE_NAME_NORMALIZED) as usize;
        let _ = CloseHandle(h);
        let p = String::from_utf16_lossy(b.get(..n).filter(|p| !p.is_empty())?);
        Some(p.strip_prefix(r"\\?\").unwrap_or(&p).to_string())
    }
}
/// Free space where a folder is.
pub fn free(dir: &str) -> Option<u64> {
    let mut n = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut n), None, None) }.ok().map(|_| n)
}
/// How much there is in folders, and how many files. `go_on` is asked now and then.
pub fn weigh(paths: &[String], go_on: impl Fn(u64, u64) -> bool) -> Option<(u64, u64)> {
    let mut todo: Vec<String> = paths.to_vec();
    let (mut size, mut n) = (0, 0);
    while let Some(d) = todo.pop() {
        for i in list(&d).unwrap_or_default() {
            if i.folder() {
                // A link to a folder is not in this one.
                let a = unsafe { GetFileAttributesW(&long(&i.path)) };
                if a & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                    todo.push(i.path);
                }
            } else {
                size += i.size;
                n += 1;
            }
        }
        if !go_on(size, n) {
            return None;
        }
    }
    Some((size, n))
}

/// Tells when something changes in a folder, until it is dropped.
pub struct Watch(Arc<Stop>);
struct Stop(HANDLE);
unsafe impl Send for Stop {}
unsafe impl Sync for Stop {}
impl Drop for Stop {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.0 .0);
        }
    }
}
pub fn watch(dir: &str, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    watching(dir, false, changed)
}
/// The folder and everything below it.
pub fn watch_deep(dir: &str, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    watching(dir, true, changed)
}
fn watching(dir: &str, deep: bool, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    unsafe {
        let stop = Arc::new(Stop(CreateEventW(None, true, false, None).ok()?));
        let theirs = stop.clone();
        let dir = long(dir);
        thread("folder", move || {
            const LIST: u32 = 1;
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let Ok(d) = CreateFileW(&dir, LIST, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None) else { return };
            let Ok(ready) = CreateEventW(None, true, false, None) else {
                let _ = CloseHandle(d);
                return;
            };
            let mut buf = [0u32; 1024];
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            loop {
                let mut o = OVERLAPPED { hEvent: ready, ..Default::default() };
                let _ = ResetEvent(ready);
                if ReadDirectoryChangesW(d, buf.as_mut_ptr() as _, 4096, deep, what, None, Some(&mut o), None).is_err() {
                    break;
                }
                let woke = WaitForMultipleObjects(&[theirs.0, ready], false, INFINITE);
                let mut n = 0;
                if woke != WAIT_EVENT(1) {
                    let _ = CancelIoEx(d, Some(&o));
                    let _ = GetOverlappedResult(d, &o, &mut n, true);
                    break;
                }
                if GetOverlappedResult(d, &o, &mut n, false).is_err() {
                    break;
                }
                changed();
                // A program that writes a file tells about it many times; one look is enough.
                if WaitForSingleObject(theirs.0, 160) == WAIT_OBJECT_0 {
                    break;
                }
            }
            let _ = CloseHandle(ready);
            let _ = CloseHandle(d);
        });
        Some(Watch(stop))
    }
}

/// Something to do with files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Job {
    /// Into a folder. Things that are there already get another name when they are copied beside themselves.
    Copy(Vec<String>, String),
    Move(Vec<String>, String),
    /// From where to where, whole paths.
    Put(Vec<(String, String)>),
    Rename(String, String),
    NewFolder(String, String),
    Bin(Vec<String>),
    /// For good; the shell asks first.
    Erase(Vec<String>),
    /// Back from the bin to where they were.
    Restore(Vec<String>),
    /// Into an archive with this path.
    Pack(Vec<String>, String),
    /// Out of an archive, into a new folder with this path.
    Unpack(String, String),
    /// Into a new folder with this path.
    Gather(Vec<String>, String),
    /// Out of that folder again, which goes if nothing else is in it.
    Scatter(Vec<(String, String)>, String),
    /// Turn pictures to the right, or to the left. Only the note about how they are held changes.
    Turn(Vec<String>, bool),
    /// Something new out of pictures; they stay as they are.
    Make(Make, Vec<String>),
    /// Something new out of films and sounds. Without a name for it, it lies beside the first of its parts.
    Remake(Vec<Order>),
    /// New documents, and what they are to be called.
    Paper(Vec<(Book, String)>),
    /// Every page of a document as one of its own, or as a picture. In a new folder. The second is its password.
    Split(String, String, bool),
}
impl Job {
    /// Worth telling how far it is, and that it can be stopped.
    pub fn long(&self) -> bool {
        matches!(self, Job::Make(..) | Job::Remake(_) | Job::Paper(_) | Job::Split(..))
    }
}
/// Why something did not work, if that is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nobody here can read this kind of file.
    Unknown,
    /// It cannot be made that small.
    Small,
    /// It has a password.
    Locked,
    Damaged,
    /// Nothing can be written there.
    Disk,
    /// The model for it is not here.
    Model,
}
/// What can be made of pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Make {
    Jpeg,
    Png,
    /// Small enough to be sent.
    Small,
    /// One document with a picture on every page.
    Pdf,
    /// As phones keep them: half as large, where Windows can write them.
    Heic,
    /// As good as possible, but no more bytes than this.
    Below(u64),
    /// The longer side is so many pixels at most. It stays the kind of file it is.
    Within(u32),
    /// As the web likes them.
    Webp,
    /// All of them on one sheet.
    Sheet,
    /// Only what they are about.
    Cutout,
}
/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// The things that are new here, to be chosen in the view.
    pub made: Vec<String>,
    /// What would put everything back.
    pub undo: Option<Job>,
    pub failed: bool,
    pub why: Option<Why>,
    /// Somebody has stopped it.
    pub stopped: bool,
}

#[derive(Default)]
struct Log {
    /// From where to where.
    pairs: Vec<(String, String)>,
    failed: bool,
}
#[implement(IFileOperationProgressSink)]
struct Sink(Rc<RefCell<Log>>);
fn path(i: Ref<IShellItem>) -> Option<String> {
    unsafe { i.as_ref()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok().map(crate::util::take) }
}
impl Sink_Impl {
    fn note(&self, from: Option<String>, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        let mut l = self.0.borrow_mut();
        if r.is_err() {
            l.failed = true;
        } else if let Some(to) = path(new) {
            l.pairs.push((from.unwrap_or_default(), to));
        }
        Ok(())
    }
}
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.note(path(i), r, new)
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.note(path(i), r, new)
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.note(path(i), r, new)
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.note(path(i), r, new)
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, r: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.note(None, r, new)
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

fn item(p: &str) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p), None) }
}
fn split(p: &str) -> (String, String) {
    let p = Path::new(p);
    (p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(), p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// Do it on a thread of its own and tell what came of it. Questions of the shell belong to `win`.
pub fn work(win: isize, job: Job, done: impl FnOnce(Done) + Send + 'static) {
    work_on(win, job, |_| true, done)
}
/// The same, and `step` hears how much of it is done, 0–1, where that is known. It says whether to go on.
pub fn work_on(win: isize, job: Job, step: impl Fn(f32) -> bool + Send + 'static, done: impl FnOnce(Done) + Send + 'static) {
    let run = move || unsafe {
        let ole = OleInitialize(None);
        let d = perform_on(win, &job, &step).unwrap_or(Done { failed: true, ..Default::default() });
        done(d);
        if ole.is_ok() {
            OleUninitialize();
        }
    };
    let _ = std::thread::Builder::new().name("files".into()).spawn(run);
}
thread_local! {
    /// Nobody is there to answer questions.
    static ALONE: Cell<bool> = const { Cell::new(false) };
}
/// The same, but Windows asks nothing and shows nothing. What cannot be done then is left as it is.
pub fn perform_alone(job: &Job) -> Result<Done> {
    ALONE.set(true);
    let r = perform(0, job);
    ALONE.set(false);
    r
}
/// The largest file that would really end up in the bin of this place, instead of being gone at once. `None`: there is no bin.
pub fn bin_room(dir: &str) -> Option<u64> {
    const DISK: u32 = 3;
    const BINS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    unsafe {
        let mut root = [0u16; 261];
        GetVolumePathNameW(&long(dir), &mut root).ok()?;
        let root = HSTRING::from(crate::util::text(&root));
        if GetDriveTypeW(&root) != DISK {
            return None;
        }
        let mut id = [0u16; 64];
        GetVolumeNameForVolumeMountPointW(&root, &mut id).ok()?;
        let id = crate::util::text(&id);
        let id = id.get(id.find('{')?..=id.find('}')?)?.to_string();
        let ask = |name: &str| crate::util::reg_u32(HKEY_CURRENT_USER, &format!(r"{BINS}\{id}"), name);
        if ask("NukeOnDelete").is_some_and(|v| v != 0) {
            return None;
        }
        // Windows writes this down once something was deleted there; until then it is a part of the disk.
        Some(ask("MaxCapacity").map_or(1 << 30, |mb| (mb as u64) << 20))
    }
}
/// The calling thread needs to be a single-threaded apartment.
pub fn perform(win: isize, job: &Job) -> Result<Done> {
    perform_on(win, job, &|_| true)
}
fn perform_on(win: isize, job: &Job, step: &dyn Fn(f32) -> bool) -> Result<Done> {
    unsafe {
        match job {
            Job::Pack(from, to) => return Ok(pack(from, to)),
            Job::Unpack(from, to) => return Ok(unpack(from, to)),
            Job::Restore(p) => return restore(win, p),
            Job::Gather(from, to) => {
                std::fs::create_dir(to).map_err(|_| Error::from(E_FAIL))?;
                let mut d = perform(win, &Job::Move(from.clone(), to.clone()))?;
                d.undo = match d.undo {
                    Some(Job::Put(v)) => Some(Job::Scatter(v, to.clone())),
                    _ => {
                        let _ = std::fs::remove_dir(to);
                        None
                    }
                };
                // It is the folder that is new here.
                d.made = d.undo.iter().map(|_| to.clone()).collect();
                return Ok(d);
            }
            Job::Scatter(v, dir) => {
                let mut d = perform(win, &Job::Put(v.clone()))?;
                // This only works while it is empty.
                let _ = std::fs::remove_dir(dir);
                d.undo = None;
                return Ok(d);
            }
            Job::Turn(p, right) => {
                let done: Vec<String> = p.iter().filter(|f| turn(f, *right).is_some()).cloned().collect();
                return Ok(Done { made: vec![], failed: done.len() < p.len(), undo: (!done.is_empty()).then_some(Job::Turn(done, !right)), ..Default::default() });
            }
            Job::Make(m, p) => return Ok(make(*m, p, step)),
            Job::Remake(v) => return Ok(remake(v, step)),
            Job::Paper(v) => return Ok(papers(v, step)),
            Job::Split(p, key, drawn) => return Ok(split_up(p, key, *drawn, step)),
            _ => {}
        }
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let log = Rc::new(RefCell::new(Log::default()));
        op.Advise(&IFileOperationProgressSink::from(Sink(log.clone())))?;
        if win != 0 {
            op.SetOwnerWindow(hwnd(win))?;
        }
        // Creating a folder on the way or moving something to the bin is nothing to ask about.
        let mut flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR;
        if ALONE.get() {
            flags |= FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMATION | FOF_RENAMEONCOLLISION;
        }
        match job {
            Job::Copy(from, to) => {
                if from.iter().any(|f| split(f).0.eq_ignore_ascii_case(to.trim_end_matches('\\'))) {
                    flags |= FOF_RENAMEONCOLLISION;
                }
                let dir = item(to)?;
                for f in from {
                    op.CopyItem(&item(f)?, &dir, None, None)?;
                }
            }
            Job::Move(from, to) => {
                let dir = item(to)?;
                for f in from.iter().filter(|f| !split(f).0.eq_ignore_ascii_case(to.trim_end_matches('\\'))) {
                    op.MoveItem(&item(f)?, &dir, None, None)?;
                }
            }
            Job::Put(v) => {
                for (from, to) in v {
                    let (dir, name) = split(to);
                    op.MoveItem(&item(from)?, &item(&dir)?, &HSTRING::from(name), None)?;
                }
            }
            Job::Rename(p, name) => op.RenameItem(&item(p)?, &HSTRING::from(name), None)?,
            Job::NewFolder(dir, name) => op.NewItem(&item(dir)?, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(name), None, None)?,
            Job::Bin(p) | Job::Erase(p) => {
                if matches!(job, Job::Erase(_)) {
                    flags &= !FOF_ALLOWUNDO;
                } else {
                    flags |= FOF_NOCONFIRMATION | FILEOPERATION_FLAGS(FOFX_RECYCLEONDELETE.0) | FOF_WANTNUKEWARNING;
                }
                for f in p {
                    op.DeleteItem(&item(f)?, None)?;
                }
            }
            Job::Pack(..) | Job::Unpack(..) | Job::Restore(_) | Job::Gather(..) | Job::Scatter(..) | Job::Turn(..) | Job::Make(..) | Job::Remake(_) | Job::Paper(_) | Job::Split(..) => unreachable!(),
        }
        op.SetOperationFlags(flags)?;
        let r = op.PerformOperations();
        let gone = op.GetAnyOperationsAborted().is_ok_and(|b| b.as_bool());
        drop(op);
        let l = std::mem::take(&mut *log.borrow_mut());
        let all = |i: fn((String, String)) -> String| l.pairs.iter().cloned().map(i).collect::<Vec<_>>();
        let made = if matches!(job, Job::Bin(_) | Job::Erase(_)) { vec![] } else { all(|p| p.1) };
        let undo = match job {
            _ if l.pairs.is_empty() => None,
            Job::Copy(..) | Job::NewFolder(..) => Some(Job::Bin(all(|p| p.1))),
            Job::Move(..) | Job::Put(_) => Some(Job::Put(l.pairs.iter().map(|(a, b)| (b.clone(), a.clone())).collect())),
            Job::Rename(from, _) => Some(Job::Rename(l.pairs[0].1.clone(), split(from).1)),
            Job::Bin(_) => Some(Job::Restore(all(|p| p.1))),
            _ => None,
        };
        // Whoever pressed "Cancel" knows that nothing came of it.
        Ok(Done { made, undo, failed: (r.is_err() || l.failed) && !gone, ..Default::default() })
    }
}
/// The longer side of a picture that is to be sent, and of one on a page.
const SENT: u32 = 1600;
const PAGE: u32 = 2400;
/// A name beside a file that is not taken yet.
fn vacant(f: &str, ext: &str) -> std::path::PathBuf {
    let (dir, _) = split(f);
    let dir = Path::new(&dir).to_path_buf();
    let name = rancor_core::listing::free_name(&crate::util::file_stem(f), ext, |n| dir.join(n).exists());
    dir.join(name)
}
/// What is made of all these, one after the other. Whatever is there when it is stopped goes again.
fn each<T>(all: &[T], step: &dyn Fn(f32) -> bool, one: impl Fn(&T, &dyn Fn(f32) -> bool) -> std::result::Result<String, Option<Why>>) -> Done {
    let (mut made, mut why, mut failed) = (vec![], None, false);
    for (i, t) in all.iter().enumerate() {
        let go = |v: f32| step((i as f32 + v) / all.len() as f32);
        match if go(0.0) { one(t, &go) } else { Err(None) } {
            Ok(p) => made.push(p),
            Err(_) if !go(0.0) => {
                made.iter().for_each(|p| _ = std::fs::remove_file(p));
                return Done { stopped: true, ..Default::default() };
            }
            Err(w) => {
                failed = true;
                why = why.or(w);
            }
        }
    }
    Done { undo: (!made.is_empty()).then(|| Job::Bin(made.clone())), failed, made, why, stopped: false }
}
/// It is as old as what it was made of, so it stays next to it in a folder sorted by date.
fn as_old(from: &str, to: &Path) {
    if let (Ok(old), Ok(new)) = (std::fs::metadata(from).and_then(|m| m.modified()), std::fs::File::options().write(true).open(to)) {
        let _ = new.set_modified(old);
    }
}
fn remake(all: &[Order], step: &dyn Fn(f32) -> bool) -> Done {
    use crate::remake as film;
    each(all, step, |o, go| {
        let Some(first) = o.parts.first().map(|p| p.path.clone()) else { return Err(None) };
        let mut o = o.clone();
        if o.to.is_empty() {
            o.to = film::beside(&first, o.kind);
        }
        film::make(&o, go).map_err(|w| match w {
            film::Why::Unknown => Some(Why::Unknown),
            film::Why::Small => Some(Why::Small),
            _ => None,
        })?;
        as_old(&first, Path::new(&o.to));
        Ok(o.to)
    })
}
fn told(w: paper::Why) -> Option<Why> {
    match w {
        paper::Why::Damaged => Some(Why::Damaged),
        paper::Why::Locked => Some(Why::Locked),
        paper::Why::Disk => Some(Why::Disk),
        paper::Why::Stopped => None,
    }
}
fn papers(all: &[(Book, String)], step: &dyn Fn(f32) -> bool) -> Done {
    each(all, step, |(b, to), go| {
        let to = vacant(to, "pdf");
        paper::write(b, &to, go).map_err(told)?;
        Ok(to.to_string_lossy().into_owned())
    })
}
fn split_up(p: &str, key: &str, drawn: bool, step: &dyn Fn(f32) -> bool) -> Done {
    let dir = vacant(p, "");
    let fail = |w: Option<Why>| Done { failed: true, why: w, ..Default::default() };
    let n = match paper::pages(p, key) {
        Ok(n) => n,
        Err(w) => return fail(told(w)),
    };
    if std::fs::create_dir(&dir).is_err() {
        return fail(Some(Why::Disk));
    }
    let wide = n.to_string().len().max(2);
    let name = |i: usize, ext: &str| dir.join(format!("{} {:0wide$}.{ext}", crate::util::file_stem(p), i + 1));
    let bad = Cell::new(None);
    let mut ok = true;
    if drawn {
        let all: Vec<usize> = (0..n).collect();
        let r = crate::pdf::draw(p, key, &all, 2000, &mut |i, px| {
            ok &= image::save(&name(i, "png"), &px).is_ok();
            step((i + 1) as f32 / n as f32) && ok
        });
        ok &= r.is_ok();
    } else {
        for page in 0..n {
            let b = Book { files: vec![(p.into(), key.into())], sheets: vec![paper::Sheet { page, ..Default::default() }], ..Default::default() };
            let r = paper::write(&b, &name(page, "pdf"), &|v| step((page as f32 + v) / n as f32));
            if let Err(w) = r {
                bad.set(told(w));
                ok = false;
                break;
            }
        }
    }
    if !ok {
        // Only what was just made is in it.
        let _ = std::fs::remove_dir_all(&dir);
        return if step(1.0) { fail(bad.get()) } else { Done { stopped: true, ..Default::default() } };
    }
    let dir = dir.to_string_lossy().into_owned();
    Done { made: vec![dir.clone()], undo: Some(Job::Bin(vec![dir])), ..Default::default() }
}
fn make(m: Make, from: &[String], step: &dyn Fn(f32) -> bool) -> Done {
    if m == Make::Pdf {
        let Some(first) = from.first() else { return Done::default() };
        let mut made = vec![];
        let to = vacant(first, "pdf");
        let page = |(i, f): (usize, &String)| {
            if !step(i as f32 / from.len() as f32) {
                return None;
            }
            let p = image::load(f, PAGE).ok()?;
            Some(rancor_core::paper::Page { w: p.w, h: p.h, jpeg: image::jpeg(&p).ok()? })
        };
        let pages: Vec<_> = from.iter().enumerate().filter_map(page).collect();
        if !step(1.0) {
            return Done { stopped: true, ..Default::default() };
        }
        if !pages.is_empty() && std::fs::write(&to, rancor_core::paper::pdf(&pages)).is_ok() {
            made.push(to.to_string_lossy().into_owned());
        }
        return Done { undo: (!made.is_empty()).then(|| Job::Bin(made.clone())), failed: made.is_empty() || pages.len() < from.len(), made, ..Default::default() };
    }
    if m == Make::Sheet {
        return each(&[from], step, |from, go| {
            let first = from.first().ok_or(None)?;
            let to = vacant(first, "jpg");
            let p = crate::pictures::collage(from, go).map_err(|_| None)?;
            image::save(&to, &p).map_err(|_| Some(Why::Disk))?;
            Ok(to.to_string_lossy().into_owned())
        });
    }
    each(from, step, |f, go| {
        let ext = rancor_core::listing::extension(f);
        let to = match m {
            Make::Png | Make::Cutout => "png",
            Make::Webp => "webp",
            Make::Heic => "heic",
            Make::Within(_) if ext == "png" || ext == "heic" && image::heic() => ext.as_str(),
            _ => "jpg",
        };
        let to = vacant(f, to);
        let most = match m {
            Make::Small => SENT,
            Make::Within(n) => n,
            _ => 0,
        };
        if m == Make::Cutout {
            if !crate::cutout::have() {
                return Err(Some(Why::Model));
            }
            crate::cutout::make(f, &to, go).map_err(|_| None)?;
        } else {
            let made_it = image::load(f, most).map_err(|_| Some(Why::Unknown)).and_then(|p| match m {
                Make::Below(n) => below(&p, n).map_err(|_| Some(Why::Small)).and_then(|b| std::fs::write(&to, b).map_err(|_| Some(Why::Disk))),
                _ => image::save(&to, &p).map_err(|_| Some(Why::Disk)),
            });
            if let Err(w) = made_it {
                let _ = std::fs::remove_file(&to);
                return Err(w);
            }
        }
        as_old(f, &to);
        Ok(to.to_string_lossy().into_owned())
    })
}
/// The best JPEG of it that has no more bytes than this.
fn below(p: &image::Pixels, most: u64) -> Result<Vec<u8>> {
    let p = image::on_paper(p);
    let mut now: Option<(f32, image::Pixels)> = None;
    let v = rancor_core::fit::below(most as usize, |q, k| {
        if now.as_ref().is_none_or(|n| n.0 != k) {
            let to = |v: u32| ((v as f32 * k).round() as u32).max(1);
            now = Some((k, image::scaled(&p, (to(p.w), to(p.h)))?));
        }
        image::jpeg_at(&now.as_ref().unwrap().1, q)
    })?;
    v.ok_or(E_FAIL.into())
}
/// The same file with its picture turned. It is written beside it first, so there is a whole one at any time.
fn turn(f: &str, right: bool) -> Option<()> {
    let old = Path::new(f);
    let new = old.with_file_name(format!("{}.turned.{}", crate::util::file_stem(f), rancor_core::listing::extension(f)));
    let done = match rancor_core::exif::turn(&std::fs::read(f).ok()?, right) {
        Some(b) => std::fs::write(&new, b).is_ok(),
        // Only those that lose nothing when they are written again.
        None if matches!(rancor_core::listing::extension(f).as_str(), "png" | "bmp") => image::load(f, 0).and_then(|p| image::save(&new, &p.quarter(right))).is_ok(),
        None => return None,
    };
    let done = done && unsafe { ReplaceFileW(&HSTRING::from(f), &HSTRING::from(new.as_os_str()), None, REPLACE_FILE_FLAGS(0), None, None) }.is_ok();
    if !done {
        let _ = std::fs::remove_file(&new);
    }
    done.then_some(())
}
fn restore(win: isize, want: &[String]) -> Result<Done> {
    let mut back = vec![];
    let mut ids: Vec<*mut ITEMIDLIST> = vec![];
    unsafe {
        in_bin(|i, p| {
            if want.iter().any(|w| w.eq_ignore_ascii_case(p)) {
                let two: IShellItem2 = i.cast()?;
                let dir = two.GetString(&PROPERTYKEY { fmtid: RECYCLE, pid: 2 }).map(crate::util::take)?;
                back.push(join(&dir, &binned(i, p)?));
                ids.push(SHGetIDListFromObject(i)?);
            }
            Ok(())
        })?;
        let r = with_ids(&ids, |a| {
            let m: IContextMenu = a.BindToHandler(None, &BHID_SFUIObject)?;
            verb_of(win, &m, "undelete")
        });
        ids.iter().for_each(|p| ILFree(Some(*p)));
        r?;
    }
    Ok(Done { failed: back.is_empty(), undo: (!back.is_empty()).then(|| Job::Bin(back.clone())), made: back, ..Default::default() })
}
/// Windows has had a program for archives for years; it knows more kinds than the shell.
fn tar(args: &[&str], names: &[String]) -> bool {
    use std::os::windows::process::CommandExt;
    let exe = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()) + r"\System32\tar.exe";
    std::process::Command::new(exe).args(args).args(names).creation_flags(CREATE_NO_WINDOW.0).status().is_ok_and(|s| s.success())
}
fn pack(from: &[String], to: &str) -> Done {
    let Some(dir) = from.first().map(|f| split(f).0) else { return Done::default() };
    // A name that begins with `@` or `-` would mean something else.
    let names: Vec<String> = from.iter().map(|f| format!("./{}", split(f).1)).collect();
    let ok = !Path::new(to).exists() && tar(&["-a", "-c", "-f", to, "-C", &dir], &names);
    if !ok {
        let _ = std::fs::remove_file(to);
        return Done { failed: true, ..Default::default() };
    }
    Done { made: vec![to.into()], undo: Some(Job::Bin(vec![to.into()])), ..Default::default() }
}
fn unpack(from: &str, to: &str) -> Done {
    // The folder is new, so nothing that is there can be written over, and nothing gets out of it:
    // without `-P` the program refuses names that lead elsewhere.
    let ok = std::fs::create_dir(to).is_ok() && tar(&["-x", "-f", from, "-C", to], &[]);
    let empty = std::fs::read_dir(to).map_or(true, |mut d| d.next().is_none());
    if !ok && empty {
        let _ = std::fs::remove_dir(to);
        return Done { failed: true, ..Default::default() };
    }
    Done { made: vec![to.into()], undo: Some(Job::Bin(vec![to.into()])), failed: !ok, ..Default::default() }
}

unsafe fn with_ids<T>(ids: &[*mut ITEMIDLIST], f: impl FnOnce(&IShellItemArray) -> Result<T>) -> Result<T> {
    unsafe {
        let v: Vec<_> = ids.iter().map(|p| *p as *const ITEMIDLIST).collect();
        if v.is_empty() {
            return Err(E_FAIL.into());
        }
        f(&SHCreateShellItemArrayFromIDLists(&v)?)
    }
}
unsafe fn with<T>(paths: &[String], f: impl FnOnce(&IShellItemArray) -> Result<T>) -> Result<T> {
    unsafe {
        let ids: Vec<_> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_str()))).filter(|p| !p.is_null()).collect();
        let r = with_ids(&ids, f);
        ids.iter().for_each(|p| ILFree(Some(*p)));
        r
    }
}
/// The menu Windows would show for these.
pub(crate) fn with_menu(paths: &[String]) -> Result<IContextMenu> {
    unsafe { with(paths, |a| a.BindToHandler(None, &BHID_SFUIObject)) }
}
/// The same object Explorer would drag, so that every program knows what to do with it.
pub fn data(paths: &[String]) -> Result<IDataObject> {
    unsafe { with(paths, |a| a.BindToHandler(None, &BHID_DataObject)) }
}

unsafe fn verb_of(win: isize, m: &IContextMenu, verb: &str) -> Result<()> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let r = m.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL).ok().and_then(|_| {
            let name = std::ffi::CString::new(verb).unwrap_or_default();
            let i = CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                fMask: SEE_MASK_NOASYNC,
                hwnd: hwnd(win),
                lpVerb: PCSTR(name.as_ptr() as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            m.InvokeCommand(&i)
        });
        let _ = DestroyMenu(menu);
        r
    }
}
/// What the shell calls `properties`, `openas` and so on. The calling thread has to go on reading its messages.
pub fn verb(win: isize, paths: &[String], verb: &str) -> bool {
    unsafe { with(paths, |a| verb_of(win, &a.BindToHandler(None, &BHID_SFUIObject)?, verb)) }.is_ok()
}

thread_local! {
    /// The menu that is open; some of its entries draw themselves.
    static OPEN: RefCell<Option<IContextMenu3>> = const { RefCell::new(None) };
}
/// Windows' own menu for some files, at a point of the screen. Comes back when it is closed.
pub fn menu(win: isize, paths: &[String], x: i32, y: i32) -> bool {
    unsafe {
        with(paths, |a| {
            let m: IContextMenu = a.BindToHandler(None, &BHID_SFUIObject)?;
            let menu = CreatePopupMenu()?;
            m.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL | CMF_EXPLORE).ok()?;
            OPEN.replace(m.cast().ok());
            let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, hwnd(win), None);
            OPEN.replace(None);
            let r = if id.0 > 0 {
                let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: hwnd(win), lpVerb: PCSTR((id.0 - 1) as usize as _), nShow: SW_SHOWNORMAL.0, ..Default::default() };
                m.InvokeCommand(&i)
            } else {
                Ok(())
            };
            let _ = DestroyMenu(menu);
            r
        })
    }
    .is_ok()
}
/// Give a message of the window to the menu that is open.
pub fn menu_message(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        return None;
    }
    let menu = OPEN.with_borrow(|o| o.clone())?;
    let mut r = LRESULT(0);
    unsafe { menu.HandleMenuMsg2(m, w, l, Some(&mut r)) }.ok().map(|_| r)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rancor-folder-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // By its full name: the temporary folder may be given by a short one, and Windows answers with the full.
        std::fs::canonicalize(&d).unwrap().to_string_lossy().trim_start_matches(r"\\?\").into()
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = list(&d.to_string_lossy()).unwrap().into_iter().map(|i| i.name).collect();
        v.sort();
        v
    }
    #[test]
    fn notes_of_the_bin_keep_the_whole_name() {
        let wide = |s: &str| s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let new = [&2u64.to_le_bytes()[..], &[7; 16], &11u32.to_le_bytes(), &wide(r"C:\x\ą.txt")].concat();
        assert_eq!(noted(&new).as_deref(), Some(r"C:\x\ą.txt"));
        let old = [&1u64.to_le_bytes()[..], &[7; 16], &wide(r"C:\a.txt.txt"), &[0; 90]].concat();
        assert_eq!(noted(&old).as_deref(), Some(r"C:\a.txt.txt"));
        for rubbish in [&[][..], &new[..20], &new[..28], &[9; 60]] {
            assert_eq!(noted(rubbish), None);
        }
    }
    #[test]
    fn something_new_out_of_pictures() {
        unsafe { OleInitialize(None).unwrap() };
        let d = place();
        let s = |n: &str| d.join(n).to_string_lossy().into_owned();
        let p = image::Pixels { w: 2000, h: 100, bgra: [40, 90, 200, 255].repeat(200_000) };
        image::save(&d.join("a.png"), &p).unwrap();
        image::save(&d.join("b.jpg"), &p).unwrap();
        let both = vec![s("a.png"), s("b.jpg")];
        let r = perform(0, &Job::Make(Make::Small, both.clone())).unwrap();
        assert_eq!((r.failed, r.made.clone()), (false, vec![s("a.jpg"), s("b 2.jpg")]));
        assert_eq!(image::size(&r.made[1]).unwrap(), (1600, 80));
        assert_eq!(perform(0, &Job::Make(Make::Png, vec![s("b.jpg")])).unwrap().made, [s("b.png")]);
        let r = perform(0, &Job::Make(Make::Pdf, both)).unwrap();
        assert_eq!(r.made, [s("a.pdf")]);
        let pdf = std::fs::read(s("a.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.windows(9).any(|w| w == b"/Count 2 "));
        // As large as asked for, in bytes and in pixels.
        let noise = image::Pixels {
            w: 900,
            h: 600,
            bgra: (0..540_000u32)
                .flat_map(|i| {
                    let v = i.wrapping_mul(2_654_435_761);
                    [v as u8, (v >> 9) as u8, (v >> 17) as u8, 255]
                })
                .collect(),
        };
        image::save(&d.join("n.png"), &noise).unwrap();
        let r = perform(0, &Job::Make(Make::Below(60_000), vec![s("n.png")])).unwrap();
        assert_eq!(r.made, [s("n.jpg")]);
        let size = std::fs::metadata(s("n.jpg")).unwrap().len();
        assert!((20_000..=60_000).contains(&size), "{size}");
        assert!(perform(0, &Job::Make(Make::Below(20), vec![s("n.png")])).unwrap().failed);
        let r = perform(0, &Job::Make(Make::Within(300), vec![s("n.png")])).unwrap();
        assert_eq!((r.made.clone(), image::size(&r.made[0]).unwrap()), (vec![s("n 2.png")], (300, 200)));
        // What is no picture is left out and told about.
        std::fs::write(s("c.jpg"), "no").unwrap();
        let r = perform(0, &Job::Make(Make::Png, vec![s("c.jpg")])).unwrap();
        assert!(r.failed && r.made.is_empty() && !d.join("c.png").exists());
        let r = perform(0, &Job::Turn(vec![s("b.jpg")], true)).unwrap();
        assert!(!r.failed);
        assert_eq!(image::size(&s("b.jpg")).unwrap(), (100, 2000));
        perform(0, &r.undo.unwrap()).unwrap();
        assert!(!perform(0, &Job::Turn(vec![s("a.png")], false)).unwrap().failed);
        assert_eq!(image::size(&s("a.png")).unwrap(), (100, 2000));
        assert_eq!(image::size(&s("b.jpg")).unwrap(), (2000, 100));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn new_documents_and_pages() {
        unsafe { OleInitialize(None).unwrap() };
        let d = place();
        let s = |n: &str| d.join(n).to_string_lossy().into_owned();
        let page = |c: [u8; 4]| rancor_core::paper::Page { w: 200, h: 100, jpeg: image::jpeg(&image::Pixels { w: 200, h: 100, bgra: c.repeat(20_000) }).unwrap() };
        std::fs::write(s("a.pdf"), rancor_core::paper::pdf(&[page([0, 0, 200, 255]), page([200, 0, 0, 255])])).unwrap();
        let file = || (s("a.pdf"), String::new());
        let two = Book { files: vec![file(), file()], ..Default::default() };
        let r = perform(0, &Job::Paper(vec![(two, s("a.pdf"))])).unwrap();
        assert_eq!((r.made.clone(), r.failed), (vec![s("a 2.pdf")], false));
        assert_eq!(paper::pages(&r.made[0], ""), Ok(4));
        let r = perform(0, &Job::Split(s("a.pdf"), String::new(), false)).unwrap();
        assert_eq!((r.made, names(&d.join("a"))), (vec![s("a")], vec!["a 01.pdf".to_string(), "a 02.pdf".into()]));
        let r = perform(0, &Job::Split(s("a.pdf"), String::new(), true)).unwrap();
        assert_eq!((r.made, names(&d.join("a 2"))), (vec![s("a 2")], vec!["a 01.png".to_string(), "a 02.png".into()]));
        let red = image::load(&s("a 2\\a 01.png"), 0).unwrap();
        let mid = &red.bgra[((red.h / 2 * red.w + red.w / 2) * 4) as usize..][..4];
        assert!(mid[2] > 180 && mid[0] < 30, "{mid:?}");
        // Stopped: nothing is left of it.
        let r = perform_on(0, &Job::Split(s("a.pdf"), String::new(), true), &|v| v < 0.4).unwrap();
        assert!(r.stopped && !r.failed && !d.join("a 3").exists());
        std::fs::write(s("bad.pdf"), "no").unwrap();
        let r = perform(0, &Job::Split(s("bad.pdf"), String::new(), false)).unwrap();
        assert_eq!((r.failed, r.why), (true, Some(Why::Damaged)));
        // A job can be handed to another process.
        let j = Job::Paper(vec![(Book { files: vec![file()], lock: Some("ż".into()), ..Default::default() }, s("a.pdf"))]);
        assert_eq!(serde_json::from_str::<Job>(&serde_json::to_string(&j).unwrap()).unwrap(), j);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn there_and_back_again() {
        unsafe { OleInitialize(None).unwrap() };
        let d = place();
        let s = |n: &str| d.join(n).to_string_lossy().into_owned();
        std::fs::write(d.join("a.txt"), "one").unwrap();
        std::fs::write(d.join("@odd.txt"), "two").unwrap();
        let root = d.to_string_lossy().into_owned();
        let run = |j: Job| {
            let r = perform(0, &j).unwrap();
            assert!(!r.failed, "{j:?} {r:?}");
            r
        };

        let new = run(Job::NewFolder(root.clone(), "sub".into()));
        assert_eq!(new.made, [s("sub")]);
        let copy = run(Job::Copy(vec![s("a.txt")], s("sub")));
        assert_eq!(copy.made, [s(r"sub\a.txt")]);
        assert_eq!(copy.undo, Some(Job::Bin(vec![s(r"sub\a.txt")])));
        // A copy beside itself gets a name of its own.
        let twin = run(Job::Copy(vec![s("a.txt")], root.clone()));
        assert_eq!(names(&d).len(), 4, "{twin:?}");
        std::fs::remove_file(&twin.made[0]).unwrap();

        let named = run(Job::Rename(s("a.txt"), "ą.txt".into()));
        assert_eq!(named.made, [s("ą.txt")]);
        run(named.undo.unwrap());
        assert_eq!(names(&d), ["@odd.txt", "a.txt", "sub"]);

        let moved = run(Job::Move(vec![s("@odd.txt")], s("sub")));
        assert_eq!(names(&d.join("sub")), ["@odd.txt", "a.txt"]);
        run(moved.undo.unwrap());
        assert_eq!(names(&d), ["@odd.txt", "a.txt", "sub"]);

        let sack = run(Job::Gather(vec![s("@odd.txt"), s("a.txt")], s("both")));
        assert_eq!((sack.made, names(&d)), (vec![s("both")], vec!["both".to_string(), "sub".into()]));
        run(sack.undo.unwrap());
        assert_eq!(names(&d), ["@odd.txt", "a.txt", "sub"]);

        let zip = run(Job::Pack(vec![s("@odd.txt"), s("sub")], s("x.zip")));
        assert_eq!(zip.made, [s("x.zip")]);
        run(Job::Unpack(s("x.zip"), s("out")));
        assert_eq!(names(&d.join("out")), ["@odd.txt", "sub"]);
        assert_eq!(weigh(&[s("out")], |_, _| true), Some((6, 2)));
        assert!(perform(0, &Job::Pack(vec![s("a.txt")], s("x.zip"))).unwrap().failed);

        // Only what this test has made goes to the bin, and it comes out again.
        let gone = run(Job::Bin(vec![s("a.txt")]));
        assert!(!names(&d).contains(&"a.txt".into()));
        let there = bin().unwrap();
        let Some(Job::Restore(at)) = &gone.undo else { panic!("{gone:?}") };
        let i = there.iter().find(|i| i.path.eq_ignore_ascii_case(&at[0])).expect("in the bin");
        assert_eq!((i.name.as_str(), i.from.as_deref()), ("a.txt", Some(root.as_str())));
        assert_eq!(run(gone.undo.unwrap()).made, [s("a.txt")]);
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "one");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn found_again_by_its_number() {
        let d = place();
        let (a, b) = (d.join("one ü.txt"), d.join("two.txt"));
        std::fs::write(&a, "x").unwrap();
        let id = identity(&a.to_string_lossy()).unwrap();
        std::fs::rename(&a, &b).unwrap();
        let there = whereabouts(id, &a.to_string_lossy()).unwrap();
        assert!(there.to_lowercase().ends_with(r"\two.txt"), "{there}");
        assert_eq!(identity(&there), Some(id));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(whereabouts(id, &a.to_string_lossy()), None);
    }
    #[test]
    fn changes_are_noticed() {
        let d = place();
        let (tx, rx) = std::sync::mpsc::channel();
        let w = watch(&d.to_string_lossy(), move || {
            let _ = tx.send(());
        })
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        std::fs::write(d.join("new"), "").unwrap();
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        drop(w);
        // The thread lets go of the folder and of the channel.
        while rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok() {}
        std::fs::remove_dir_all(&d).unwrap();
        assert!(list(&d.to_string_lossy()).is_err());
    }
}

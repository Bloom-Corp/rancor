//! The room: a Linux of its own in WSL where agents can work without touching anything of the user. No drive of Windows is
//! in it but the folders the user has opened, no program of Windows can be started from it, and nobody in it is root.
use crate::util::{data_dir, thread};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Its name among the systems of WSL. The one the user starts with `wsl` stays what it was.
pub const NAME: &str = "rancor-room";
/// Goes up when what is put into it changes; then it is set up again over what is there.
pub const EDITION: u32 = 1;
const HIDDEN: u32 = 0x0800_0000;

fn ready_file() -> PathBuf {
    data_dir().join("room").join("ready")
}
/// Which edition of it is there, if any.
pub fn ready() -> Option<u32> {
    std::fs::read_to_string(ready_file()).ok()?.trim().parse().ok()
}
fn wsl() -> Command {
    let win = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut c = Command::new(win.join(r"System32\wsl.exe"));
    c.creation_flags(HIDDEN).env("WSL_UTF8", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    c
}
fn inside(user: &str) -> Command {
    let mut c = wsl();
    c.args(["-d", NAME, "-u", user, "--cd", "/", "--exec"]);
    c
}
/// Is WSL there at all? Windows comes with a `wsl.exe` that can do nothing but install it.
pub fn possible() -> bool {
    wsl().arg("--status").status().is_ok_and(|s| s.success())
}
/// Is it among the systems of WSL?
pub fn there() -> bool {
    let out = wsl().args(["--list", "--quiet"]).output().map(|o| String::from_utf8_lossy(&o.stdout).replace('\0', "")).unwrap_or_default();
    out.lines().any(|l| l.trim() == NAME)
}
fn script() -> String {
    include_str!("room/setup.sh")
        .replace("@room.py@", include_str!("room/room.py").trim_end())
        .replace("@openbox.xml@", include_str!("room/openbox.xml").trim_end())
        .replace("@chrome.sh@", include_str!("room/chrome.sh").trim_end())
        .replace('\r', "")
}

/// Make it, or bring it up to date. Takes minutes; `tell` hears how far it is, 0–100, and with what.
pub fn make(tell: impl Fn(u8, &str)) -> Result<(), String> {
    if !possible() {
        return Err("wsl".into());
    }
    let dir = data_dir().join("room");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if !there() {
        tell(2, "Ubuntu");
        let ok = wsl().args(["--install", "Ubuntu", "--name", NAME, "--location"]).arg(&dir).arg("--no-launch").status().is_ok_and(|s| s.success());
        if !ok || !there() {
            return Err("ubuntu".into());
        }
    }
    let mut c = inside("root").args(["bash", "-s"]).stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut to = c.stdin.take().ok_or("stdin")?;
    thread("room script", move || {
        let _ = to.write_all(script().as_bytes());
    });
    let mut last = String::new();
    for l in BufReader::new(c.stdout.take().ok_or("stdout")?).lines().map_while(Result::ok) {
        if let Some((n, what)) = l.strip_prefix(":: ").and_then(|l| l.split_once(' ')) {
            tell(n.parse().unwrap_or(0), what);
        }
        last = l;
    }
    if !c.wait().is_ok_and(|s| s.success()) {
        return Err(last);
    }
    // Its new rules count from the next start on.
    let _ = wsl().args(["--terminate", NAME]).status();
    std::fs::write(ready_file(), EDITION.to_string()).map_err(|e| e.to_string())
}
/// Away with it and with everything that is in it.
pub fn remove() -> bool {
    let _ = std::fs::remove_file(ready_file());
    if !there() {
        return true;
    }
    let ok = wsl().args(["--unregister", NAME]).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_dir_all(data_dir().join("room"));
    ok
}
/// Everything in it ends at once.
pub fn halt() {
    let _ = wsl().args(["--terminate", NAME]).status();
}
/// Hold everything still that these agents have started in there, or let it go on. The numbers are those of `Place::open`.
pub fn still(units: &[String], on: bool) {
    if !units.is_empty() {
        let _ = inside("root").args(["systemctl", if on { "freeze" } else { "thaw" }]).args(units.iter().map(|u| format!("rancor-{u}.scope"))).status();
    }
}
/// End what an agent has left behind in there.
pub fn end(unit: &str) {
    let _ = inside("root").args(["sh", "-c", "systemctl thaw \"$1\"; systemctl stop \"$1\"", "end", &format!("rancor-{}.scope", unit.trim_start_matches("rancor-"))]).status();
}
fn copies_file() -> PathBuf {
    data_dir().join("room").join("copies")
}
/// What agents can change in there, as it was at some moments: when, in seconds since 1970, and how large. The newest first.
/// This does not wake the room.
pub fn copies() -> Vec<(i64, u64)> {
    let t = std::fs::read_to_string(copies_file()).unwrap_or_default();
    t.lines().filter_map(|l| l.split_once(' ').and_then(|(a, b)| Some((a.parse().ok()?, b.trim().parse().ok()?)))).collect()
}
// Agents are nobody special in there, so all they can change is their home and /work. Folders of Windows are not part of it.
const COPIES: &str = r#"
set -u; d=/var/lib/rancor/copies; install -d -m 700 /var/lib/rancor $d; exec 9>$d/.lock; flock 9
keep() {
  t=$(mktemp -p $d); s=$(date +%s)
  tar -C / --one-file-system --exclude='home/agent/.cache' --exclude='home/agent/.npm' --exclude='home/agent/.t3/runtime' -cp home/agent work 2>/dev/null | gzip -1 > "$t"
  if gzip -t "$t" 2>/dev/null && [ -s "$t" ]; then touch -d @$s $d/last; mv "$t" $d/$s.tgz; else rm -f "$t"; return 1; fi
  ls -1 $d | grep '\.tgz$' | sort -rn | tail -n +6 | while read -r f; do rm -f "$d/$f"; done
}
list() { ls -1 $d | grep '\.tgz$' | sort -rn | while read -r f; do echo "${f%.tgz} $(stat -c %s "$d/$f")"; done; }
case "$1" in
  due)
    # Not under the hands of somebody who works there, and not when nothing has changed.
    [ -z "$(systemctl list-units --no-legend --plain 'rancor-*.scope')" ] || exit 3
    if [ -e $d/last ]; then
      # Short visits one after the other would push out the copies that are worth something.
      [ $(( $(date +%s) - $(stat -c %Y $d/last) )) -ge ${3:-600} ] || exit 3
      new=$(find /home/agent /work -xdev \( -path /home/agent/.cache -o -path /home/agent/.npm -o -path /home/agent/.t3/runtime \) -prune -o -newer $d/last -print -quit 2>/dev/null)
      [ -n "$new" ] || exit 3
    elif [ -z "$(find /work -mindepth 1 -print -quit)" ] && [ ! -e /home/agent/.config ]; then exit 3; fi
    keep || exit 1 ;;
  now) keep || exit 1 ;;
  back)
    [ -s "$d/$2.tgz" ] && gzip -t "$d/$2.tgz" || exit 1
    cp "$d/$2.tgz" $d/going; systemctl stop 'rancor-*.scope' 2>/dev/null
    keep; new=$(mktemp -d -p /var/lib/rancor)
    tar -C "$new" -xpzf $d/going && [ -d "$new/home/agent" ] || { rm -rf "$new" $d/going; exit 1; }
    while IFS=$'\t' read -r _ at; do umount -l "$at"; done < <(cat /run/rancor-shares 2>/dev/null); : > /run/rancor-shares
    pkill -KILL -u agent
    # A folder of Windows that is still open here would lose what is in it.
    if cut -d' ' -f5 /proc/self/mountinfo | grep -qE '^(/work|/home)(/|$)'; then rm -rf "$new" $d/going; exit 1; fi
    # Large, and fetched again if it were gone.
    [ -d /home/agent/.t3/runtime ] && mv /home/agent/.t3/runtime /home/agent/.cache/t3-runtime
    find /home/agent /work -xdev -mindepth 1 -maxdepth 1 ! -name .cache ! -name .npm -exec rm -rf --one-file-system --preserve-root=all {} +
    cp -a "$new/home/agent/." /home/agent/; [ -d "$new/work" ] && cp -a "$new/work/." /work/
    if [ -d /home/agent/.cache/t3-runtime ]; then runuser -u agent -- mkdir -p /home/agent/.t3; mv /home/agent/.cache/t3-runtime /home/agent/.t3/runtime; fi
    rm -rf "$new" $d/going; touch $d/last ;;
esac
list
"#;
fn copy(what: &str, which: i64) -> bool {
    copy_after(what, which, 600)
}
fn copy_after(what: &str, which: i64, wait: u32) -> bool {
    let Ok(out) = inside("root").args(["bash", "-c", COPIES, "copies", what, &which.to_string(), &wait.to_string()]).output() else { return false };
    if out.status.success() {
        let _ = std::fs::write(copies_file(), &out.stdout);
    }
    out.status.success()
}
/// Before a job starts: keep what is there, unless somebody is at work or nothing has changed since the last time.
pub fn keep_if_due() {
    copy("due", 0);
}
/// The same, for trying it out: also when the last one is only `wait` seconds old.
pub fn keep_after(wait: u32) {
    copy_after("due", 0, wait);
}
/// Keep what is there now.
pub fn keep() -> bool {
    copy("now", 0)
}
/// As it was then. Whoever is at work in there ends, and how it is now is kept too.
pub fn back(to: i64) -> bool {
    copy("back", to)
}

/// How much of the disk it takes.
pub fn size() -> u64 {
    std::fs::metadata(data_dir().join("room").join("ext4.vhdx")).map_or(0, |m| m.len())
}

/// What a folder of Windows is called in there.
pub fn place_of(folder: &str) -> String {
    let last = folder.trim_end_matches('\\').rsplit('\\').next().unwrap_or("");
    let bare: String = last.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    let bare = bare.trim_matches(['.', '-']);
    let sum = crate::util::sha256(folder.trim_end_matches('\\').to_lowercase().as_bytes());
    // Two folders with one name must not lie on each other.
    format!("/work/{}-{}", if bare.is_empty() { "folder" } else { bare }, sum.get(..4).unwrap_or("0"))
}
/// Open a folder of Windows in the room. It says where it is there.
pub fn share(folder: &str) -> Result<String, String> {
    let to = place_of(folder);
    let what = "mountpoint -q \"$2\" || { mkdir -p \"$2\" && mount -t drvfs \"$1\" \"$2\" -o metadata,uid=1000,gid=1000 && printf '%s\\t%s\\n' \"$1\" \"$2\" >> /run/rancor-shares; }";
    let ok = inside("root").args(["bash", "-c", what, "share", folder, &to]).status().is_ok_and(|s| s.success());
    if ok {
        Ok(to)
    } else {
        Err(format!("{folder} could not be opened in the room"))
    }
}
const UNSHARE: &str = r#"
touch /run/rancor-shares; k="${1,,}"; keep=""
while IFS=$'\t' read -r from at; do
  if [[ "${from,,}" == "$k" || "${from,,}" == "$k"\\* ]]; then umount -l "$at" && rmdir "$at"
  else keep+="$from"$'\t'"$at"$'\n'; fi
done < /run/rancor-shares
printf %s "$keep" > /run/rancor-shares
"#;
/// And shut it again, with everything below it that was opened by itself.
pub fn unshare(folder: &str) {
    let _ = inside("root").args(["bash", "-c", UNSHARE, "unshare", folder.trim_end_matches('\\')]).status();
}
/// Names of packages, and nothing that could be anything else.
pub fn sound(name: &str) -> bool {
    let b = name.as_bytes();
    (2..=80).contains(&b.len()) && b[0].is_ascii_alphanumeric() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+.-".contains(c)) && !name.ends_with(['-', '+'])
}
/// Add packages of Ubuntu. Nobody in the room may, so this comes from outside.
pub fn install(names: &[String]) -> Result<String, String> {
    if let Some(bad) = names.iter().find(|n| !sound(n)) {
        return Err(format!("\"{bad}\" is no name of a package"));
    }
    let what = "export DEBIAN_FRONTEND=noninteractive; { [ -n \"$(ls /var/lib/apt/lists/*Packages* 2>/dev/null)\" ] || apt-get update -q; apt-get install -y -q --no-install-recommends -- \"$@\" || { apt-get update -q && apt-get install -y -q --no-install-recommends -- \"$@\"; }; } 2>&1 | tail -n 4; exit ${PIPESTATUS[0]}";
    let out = inside("root").args(["bash", "-c", what, "install"]).args(names).output().map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(said)
    } else {
        Err(said)
    }
}

/// One agent's place in it. What it started there ends with this.
pub struct Place {
    child: Child,
    to: Option<ChildStdin>,
    from: Receiver<serde_json::Value>,
    n: u64,
    pub screen: u32,
    unit: String,
}
impl Place {
    /// `most`: how much memory everything in it may take, in GB.
    pub fn open(unit: &str, most: u8) -> Result<Place, String> {
        let unit = format!("rancor-{unit}");
        let mut c = inside("root");
        // The fence stands before anybody comes in, whatever WSL has put there since.
        c.args(["sh", "-c", "/opt/rancor/fence.sh >&2 && exec \"$@\"", "open"]);
        c.args(["systemd-run", "--quiet", "--scope", "--collect", "--unit", &unit]);
        // One agent cannot take everything from the others, or from Windows.
        c.args(["-p", &format!("MemoryMax={most}G"), "-p", "MemorySwapMax=1G", "-p", "TasksMax=800"]);
        // No group of root, and nothing in there can gain more than it starts with.
        c.args(["setpriv", "--reuid=agent", "--regid=agent", "--init-groups", "--no-new-privs", "--inh-caps=-all", "--bounding-set=-all"]);
        c.args(["env", "HOME=/home/agent", "USER=agent", "LOGNAME=agent", "python3", "/opt/rancor/room.py", "serve", &unit]);
        let mut child = c.stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let (tx, from) = channel();
        let out = child.stdout.take().ok_or("stdout")?;
        thread("room", move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&l) {
                    if tx.send(v).is_err() {
                        return;
                    }
                }
            }
        });
        let to = child.stdin.take();
        let mut p = Place { child, to, from, n: 0, screen: 0, unit };
        let hello = p.ask("hello", serde_json::json!({}), Duration::from_secs(40), || false)?;
        p.screen = hello["screen"].as_u64().unwrap_or(0) as u32;
        Ok(p)
    }
    fn say(&mut self, v: &serde_json::Value) -> bool {
        self.to.as_mut().is_some_and(|t| t.write_all(format!("{v}\n").as_bytes()).and_then(|_| t.flush()).is_ok())
    }
    /// `over`: nobody wants the answer any more.
    pub fn ask(&mut self, op: &str, mut with: serde_json::Value, most: Duration, over: impl Fn() -> bool) -> Result<serde_json::Value, String> {
        if over() {
            return Err("stopped".into());
        }
        self.n += 1;
        let n = self.n;
        with["id"] = n.into();
        with["op"] = op.into();
        if !self.say(&with) {
            return Err("the room is gone. Try again".into());
        }
        let since = Instant::now();
        let mut stopped: Option<Instant> = None;
        loop {
            match self.from.recv_timeout(Duration::from_millis(100)) {
                Ok(v) if v["id"] == n => return v["error"].as_str().map_or(Ok(v.clone()), |e| Err(e.into())),
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("the room is gone. Try again".into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if stopped.is_none() && over() {
                stopped = Some(Instant::now());
                self.say(&serde_json::json!({ "op": "stop" }));
            }
            // Nobody wants to hear it any more; if it comes late it is thrown away.
            if stopped.is_some_and(|s| s.elapsed() > Duration::from_millis(1500)) {
                return Err("stopped".into());
            }
            if since.elapsed() > most {
                return Err("the room does not answer".into());
            }
        }
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        // The end of its input is the sign to tidy up.
        self.to = None;
        let since = Instant::now();
        while self.alive() && since.elapsed() < Duration::from_millis(1500) {
            std::thread::sleep(Duration::from_millis(30));
        }
        if self.alive() {
            let _ = self.child.kill();
            end(&self.unit);
        }
    }
}

/// Small pictures of one screen, one whenever it is asked for one.
pub struct Peep {
    child: Child,
    to: ChildStdin,
    from: std::process::ChildStdout,
}
impl Peep {
    pub fn at(screen: u32) -> Option<Peep> {
        let mut child = inside("agent").args(["python3", "/opt/rancor/room.py", "glance", &screen.to_string()]).stdin(Stdio::piped()).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, child.stdout.take()?);
        Some(Peep { child, to, from })
    }
    /// A JPEG, or nothing any more.
    pub fn picture(&mut self) -> Option<Vec<u8>> {
        self.to.write_all(b"\n").and_then(|_| self.to.flush()).ok()?;
        let mut n = [0; 4];
        self.from.read_exact(&mut n).ok()?;
        let mut b = vec![0; (u32::from_le_bytes(n) as usize).min(4 << 20)];
        self.from.read_exact(&mut b).ok()?;
        (!b.is_empty()).then_some(b)
    }
}
impl Drop for Peep {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

pub type Tap = (Child, Box<dyn Read + Send>, Box<dyn Write + Send>);
/// The raw line to the picture of one screen: what comes out of it, and what goes in.
pub fn tap(screen: u32) -> Option<Tap> {
    let mut c = inside("agent").args(["python3", "/opt/rancor/room.py", "tap", &screen.to_string()]).stdin(Stdio::piped()).spawn().ok()?;
    let (r, w) = (c.stdout.take()?, c.stdin.take()?);
    Some((c, Box::new(r), Box::new(w)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_script_is_whole() {
        let s = script();
        assert!(!s.contains("\n@") && !s.contains('\r') && s.contains("def serve()") && s.contains("<openbox_config") && s.contains("--user-data-dir"));
        for end in ["\nROOM_PY\n", "\nROOM_XML\n", "\nROOM_SH\n"] {
            assert_eq!(s.matches(end).count(), 1, "{end}");
        }
    }
    #[test]
    fn folders_do_not_meet() {
        let (a, b) = (place_of(r"C:\a\my app"), place_of(r"D:\my app"));
        assert!(a.starts_with("/work/my-app-") && a != b, "{a} {b}");
        assert_eq!(place_of(r"C:\A\my app\"), place_of(r"c:\a\my app"));
        assert!(!place_of(r"C:\a\..").contains(".."));
    }
    #[test]
    fn only_packages_are_packages() {
        assert!(["ffmpeg", "g++-14", "libfoo2.0-dev"].iter().all(|n| sound(n)));
        assert!(["", "a", "-y", "a b", "a;b", "../x", "A", "a/b", "foo-", "$(x)", "vim+"].iter().all(|n| !sound(n)));
    }
}

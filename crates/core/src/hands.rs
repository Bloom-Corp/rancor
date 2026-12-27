//! What an agent gets to see of a window: a short list of words instead of a picture. And what it may do there.
//!
//! A window hands out a tree of buttons, fields and lists, made for screen readers. Most of it are boxes inside of
//! boxes. `tidy` throws those away, `say` writes down the rest, `news` only what is different after something was done.
use crate::search::fold;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum Role {
    /// A box that only holds others.
    #[default]
    Group,
    /// Nothing an agent needs, and neither is what is in it: scroll bars, the title bar.
    Skip,
    Button,
    Check,
    Radio,
    Field,
    Combo,
    List,
    Item,
    Menu,
    MenuItem,
    Tabs,
    Tab,
    Tree,
    Branch,
    Table,
    Row,
    Head,
    Link,
    Image,
    Text,
    Page,
    Slider,
    Progress,
    Dialog,
}
impl Role {
    fn word(self) -> &'static str {
        use Role::*;
        match self {
            Group => "group",
            Skip => "",
            Button => "button",
            Check => "check",
            Radio => "radio",
            Field => "field",
            Combo => "combo",
            List => "list",
            Item => "item",
            Menu => "menu",
            MenuItem => "menu item",
            Tabs => "tabs",
            Tab => "tab",
            Tree => "tree",
            Branch => "branch",
            Table => "table",
            Row => "row",
            Head => "column",
            Link => "link",
            Image => "image",
            Text => "",
            Page => "page",
            Slider => "slider",
            Progress => "progress",
            Dialog => "dialog",
        }
    }
    fn many(self) -> String {
        match self {
            Role::Branch => "branches".into(),
            Role::Combo => "combos".into(),
            r => format!("{}s", r.word()),
        }
    }
    /// What is written on it stands in small pieces inside of it.
    fn labelled(self) -> bool {
        use Role::*;
        matches!(self, Button | Check | Radio | Item | MenuItem | Tab | Branch | Row | Head | Link)
    }
    pub fn holds(self) -> bool {
        use Role::*;
        matches!(self, List | Menu | Tabs | Tree | Table | Page | Dialog)
    }
}

pub const OFF: u8 = 1;
pub const FOCUS: u8 = 2;
/// Ticked or chosen.
pub const ON: u8 = 4;
pub const OPEN: u8 = 8;
pub const SHUT: u8 = 16;
/// A password. Nothing of it is ever read.
pub const SECRET: u8 = 32;
/// There is more of the value than is here.
pub const MORE: u8 = 64;

/// One thing in a window. They come in the order they are read in, each with how deep it lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub depth: u16,
    /// What an agent calls it by. 0: nothing can be done with it.
    pub n: u32,
    pub role: Role,
    pub name: String,
    pub value: String,
    pub marks: u8,
}
impl Node {
    pub fn is(&self, m: u8) -> bool {
        self.marks & m != 0
    }
}

/// White space and signs nobody sees made into single blanks, and not longer than that.
pub fn trim(s: &str, most: usize) -> String {
    let mut out = String::new();
    let (mut n, mut gap) = (0, false);
    for c in s.chars() {
        // Pictures from the fonts of icons, and marks for the direction of writing.
        if matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{fffc}') {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            gap = n > 0;
            continue;
        }
        if n >= most {
            out.push('…');
            break;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
        n += 1;
    }
    out
}
fn folded(s: &str) -> String {
    s.chars().map(fold).collect()
}

/// Without the boxes, and without what is said twice.
pub fn tidy(all: &[Node]) -> Vec<Node> {
    let all: Vec<Node> = all.iter().map(|n| Node { name: trim(&n.name, 160), value: if n.is(SECRET) { String::new() } else { trim(&n.value, 240) }, ..n.clone() }).collect();
    let mut out: Vec<Node> = vec![];
    // Those kept that the next one may lie in: how deep each was, how deep it is now, its place in `out`.
    let mut above: Vec<(u16, u16, usize)> = vec![];
    let mut i = 0;
    while i < all.len() {
        let n = &all[i];
        let end = i + 1 + all[i + 1..].iter().take_while(|x| x.depth > n.depth).count();
        while above.last().is_some_and(|a| a.0 >= n.depth) {
            above.pop();
        }
        i += 1;
        if n.role == Role::Skip {
            i = end;
            continue;
        }
        let up = above.last().map(|a| a.2);
        let depth = above.last().map_or(0, |a| a.1 + 1);
        let mut n = n.clone();
        let inside = &all[i..end];
        if n.role.labelled() {
            let mut parts: Vec<&str> = vec![];
            for x in inside.iter().filter(|x| matches!(x.role, Role::Text | Role::Image) && !x.name.is_empty()) {
                if !parts.contains(&x.name.as_str()) {
                    parts.push(&x.name);
                }
            }
            // The rows of a list often have only the first of their columns as their name.
            let whole = parts.join(", ");
            if n.name.is_empty() || (matches!(n.role, Role::Row | Role::Item) && whole.len() > n.name.len()) {
                n.name = trim(&whole, 160);
            }
        }
        let keep = match n.role {
            Role::Text | Role::Image => {
                let said = |k: usize| folded(&out[k].name).contains(&folded(&n.name)) || out[k].value == n.name;
                let sign = n.role == Role::Image && n.n == 0 && n.name.len() < 3;
                !sign && !n.name.is_empty() && !up.is_some_and(said)
            }
            Role::Group => {
                let same = up.is_some_and(|k| out[k].name == n.name);
                (n.n > 0 && !n.name.is_empty()) || (!n.name.is_empty() && !same && inside.iter().filter(|x| x.role != Role::Group && x.role != Role::Skip).count() > 1)
            }
            r if r.holds() => !inside.is_empty() || n.n > 0,
            _ => true,
        };
        if !keep {
            continue;
        }
        above.push((all[i - 1].depth, depth, out.len()));
        n.depth = depth;
        out.push(n);
    }
    out
}

fn line(n: &Node, word: bool) -> String {
    let mut s = String::new();
    if n.role == Role::Text {
        return n.name.clone();
    }
    if word {
        s.push_str(n.role.word());
    }
    let gap = |s: &mut String| {
        if !s.is_empty() {
            s.push(' ');
        }
    };
    if !n.name.is_empty() {
        gap(&mut s);
        s.push_str(&n.name);
    }
    if n.n > 0 {
        gap(&mut s);
        s.push_str(&format!("#{}", n.n));
    }
    for (m, w) in [(OFF, "off"), (FOCUS, "focus"), (ON, "on"), (OPEN, "open"), (SHUT, "closed"), (SECRET, "password, not for agents")] {
        if n.is(m) {
            s.push_str(&format!(" [{w}]"));
        }
    }
    if !n.value.is_empty() && !n.is(SECRET) {
        s.push_str(&format!(" = {}{}", n.value, if n.is(MORE) { " (more: read it)" } else { "" }));
    }
    s
}

/// All of it, a line for each, and small things of one kind together in one.
pub fn say(v: &[Node]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let leaf = |i: usize| v.get(i + 1).is_none_or(|x| x.depth <= v[i].depth);
    let small = |i: usize| leaf(i) && v[i].value.is_empty() && v[i].name.chars().count() <= 48 && !matches!(v[i].role, Role::Text | Role::Row | Role::Group);
    let mut i = 0;
    while i < v.len() {
        let pad = " ".repeat(v[i].depth as usize);
        let first = i;
        let alike = |j: usize| j < v.len() && v[j].role == v[first].role && v[j].depth == v[first].depth;
        if v[i].role == Role::Text {
            // Pieces of one sentence.
            let mut s = v[i].name.clone();
            while alike(i + 1) && s.len() < 400 {
                i += 1;
                s.push(' ');
                s.push_str(&v[i].name);
            }
            out.push(pad + &s);
        } else if small(i) && alike(i + 1) && small(i + 1) {
            let mut s = format!("{}: {}", v[i].role.many(), line(&v[i], false));
            while alike(i + 1) && small(i + 1) && s.len() < 400 {
                i += 1;
                s += " | ";
                s.push_str(&line(&v[i], false));
            }
            out.push(pad + &s);
        } else {
            out.push(pad + &line(&v[i], true));
        }
        i += 1;
    }
    out
}

/// Only what has that in it, with what it lies in.
pub fn find(v: &[Node], what: &str) -> Vec<Node> {
    let what = folded(what);
    let has = |n: &Node| folded(&n.name).contains(&what) || (!n.is(SECRET) && folded(&n.value).contains(&what));
    let mut keep = vec![false; v.len()];
    let mut path: Vec<usize> = vec![];
    for (i, n) in v.iter().enumerate() {
        path.retain(|p| v[*p].depth < n.depth);
        if has(n) {
            keep[i] = true;
            path.iter().for_each(|p| keep[*p] = true);
        }
        path.push(i);
    }
    // And everything inside of a thing that was found, if that is little.
    for i in 0..v.len() {
        if keep[i] && has(&v[i]) {
            let n = v[i + 1..].iter().take_while(|x| x.depth > v[i].depth).count();
            if n <= 12 {
                keep[i + 1..=i + n].fill(true);
            }
        }
    }
    v.iter().zip(keep).filter(|(_, k)| *k).map(|(n, _)| n.clone()).collect()
}

/// One page of the lines, and what to say about the others.
pub fn page(lines: &[String], page: usize, most: usize) -> String {
    let mut pages: Vec<Vec<&str>> = vec![vec![]];
    let mut n = 0;
    for l in lines {
        if n + l.len() > most && n > 0 {
            pages.push(vec![]);
            n = 0;
        }
        n += l.len() + 1;
        pages.last_mut().unwrap().push(l);
    }
    let at = page.clamp(1, pages.len());
    let mut s = pages[at - 1].join("\n");
    if pages.len() > 1 {
        s.push_str(&format!("\n(page {at} of {}; \"find\" shows only what you look for)", pages.len()));
    }
    s
}

/// What is different now. `None`: so much that it is better to say all of it.
pub fn news(was: &[Node], now: &[Node]) -> Option<Vec<String>> {
    let key = |v: &[Node]| -> Vec<(u32, String)> { v.iter().map(|n| (n.n, line(n, true))).filter(|(_, l)| !l.is_empty()).collect() };
    let (a, b) = (key(was), key(now));
    let mut out = vec![];
    // Large windows would make this slow otherwise.
    let old: std::collections::HashMap<u32, &str> = a.iter().filter(|x| x.0 > 0).map(|x| (x.0, x.1.as_str())).collect();
    let new: std::collections::HashSet<u32> = b.iter().map(|x| x.0).collect();
    let (texts, now_texts): (std::collections::HashSet<&str>, std::collections::HashSet<&str>) =
        (a.iter().filter(|x| x.0 == 0).map(|x| x.1.as_str()).collect(), b.iter().filter(|x| x.0 == 0).map(|x| x.1.as_str()).collect());
    for (n, l) in &b {
        match n {
            0 if !texts.contains(l.as_str()) => out.push(format!("+ {l}")),
            0 => {}
            n => match old.get(n) {
                None => out.push(format!("+ {l}")),
                Some(x) if *x != l => out.push(format!("~ {l}")),
                Some(_) => {}
            },
        }
    }
    let gone: Vec<&str> = a.iter().filter(|(n, l)| if *n == 0 { !now_texts.contains(l.as_str()) } else { !new.contains(n) }).map(|x| x.1.as_str()).collect();
    if out.len() > 40 && out.len() * 2 > b.len() {
        return None;
    }
    if gone.len() > 6 {
        out.push(format!("- {} things are gone, among them: {}", gone.len(), trim(&gone[..3].join(" | "), 160)));
    } else {
        out.extend(gone.iter().map(|l| format!("- {l}")));
    }
    Some(out)
}

/// What an agent may do with a program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Never,
    /// The user is asked, each time an agent comes along with it.
    #[default]
    Ask,
    Look,
    Use,
}

/// Why something is asked about even in a program that may be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    /// A program or a script begins to run.
    Start,
    Send,
    Buy,
    Delete,
}
/// Would pressing something with that on it be hard to take back? In the languages most programs come in.
pub fn risk(name: &str) -> Option<Risk> {
    const SEND: &[&str] = &[
        "send",
        "reply",
        "post",
        "publish",
        "tweet",
        "submit",
        "share",
        "forward",
        "transfer",
        "wyslij",
        "odpowiedz",
        "opublikuj",
        "udostepnij",
        "przelej",
        "senden",
        "absenden",
        "veroffentlichen",
        "uberweisen",
        "teilen",
        "envoyer",
        "publier",
        "partager",
        "enviar",
        "publicar",
        "compartir",
        "compartilhar",
        "inviare",
        "invia",
        "pubblica",
        "verzenden",
        "skicka",
        "odeslat",
    ];
    const BUY: &[&str] = &[
        "buy",
        "pay",
        "purchase",
        "order",
        "checkout",
        "subscribe",
        "donate",
        "bid",
        "kup",
        "zaplac",
        "zamow",
        "kupuje",
        "place",
        "kaufen",
        "bezahlen",
        "bestellen",
        "abonnieren",
        "acheter",
        "payer",
        "commander",
        "comprar",
        "pagar",
        "acquista",
        "paga",
        "betaal",
        "kopa",
    ];
    const DELETE: &[&str] = &[
        "delete",
        "remove",
        "erase",
        "uninstall",
        "discard",
        "format",
        "reset",
        "wipe",
        "destroy",
        "usun",
        "skasuj",
        "odinstaluj",
        "oproznij",
        "wymaz",
        "odrzuc",
        "loschen",
        "entfernen",
        "deinstallieren",
        "verwerfen",
        "supprimer",
        "effacer",
        "eliminar",
        "borrar",
        "excluir",
        "elimina",
        "verwijderen",
        "radera",
        "smazat",
    ];
    let t = folded(name);
    // Only what is written on a button. A long text is something else, and has such words in it by chance.
    if t.chars().count() > 60 {
        return None;
    }
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let one = |all: &[&str]| w.iter().any(|x| all.contains(x));
    let both = |a: &str, b: &str| w.windows(2).any(|p| p == [a, b]);
    if one(DELETE) || both("dont", "save") || t.contains("don't save") || both("empty", "bin") || both("nie", "zapisuj") || ["削除", "删除", "удалить"].iter().any(|x| t.contains(x)) {
        return Some(Risk::Delete);
    }
    // "Place order", but not "place" alone; "sort order" and "order by" are no orders.
    let order = one(BUY) && (w != ["place"]) && !both("sort", "order") && !both("order", "by") && !both("in", "order");
    if order || ["購入", "购买", "支付", "купить", "оплатить"].iter().any(|x| t.contains(x)) {
        return Some(Risk::Buy);
    }
    (one(SEND) || ["送信", "发送", "отправить"].iter().any(|x| t.contains(x))).then_some(Risk::Send)
}

fn program(exe: &str) -> String {
    let f = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    f.strip_suffix(".exe").unwrap_or(&f).into()
}
/// Browsers: a page may send what was written when Enter is pressed.
fn browses(p: &str) -> bool {
    matches!(p, "chrome" | "msedge" | "firefox" | "brave" | "opera" | "vivaldi" | "arc" | "zen" | "chromium" | "librewolf" | "waterfox" | "comet" | "dia")
}
fn mails(p: &str) -> bool {
    matches!(p, "outlook" | "olk" | "thunderbird" | "hxoutlook" | "mailspring" | "em client" | "mailclient")
}
/// Something one looks for things with, or an address: Enter there sends nothing to anybody.
fn seeks(name: &str) -> bool {
    let t = folded(name);
    ["search", "address", "find", "filter", "szukaj", "adres", "filtr", "such", "recherch", "buscar", "cerca", "zoek"].iter().any(|x| t.contains(x))
}
/// What pressing a thing in that program may set off. `opens`: it is pressed twice, or it is one of a list.
pub fn press_risk(exe: &str, name: &str, opens: bool) -> Option<Risk> {
    if program(exe) == "explorer" {
        let t = folded(name);
        let first = t.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or("");
        let file = opens && !name.rsplit_once('.').is_some_and(|(_, e)| shows(&e.trim().to_lowercase()));
        if file || matches!(first, "open" | "run" | "install" | "mount" | "otworz" | "uruchom" | "zainstaluj" | "zamontuj") {
            return risk(name).or(Some(Risk::Start));
        }
    }
    risk(name)
}
/// What keys may set off there. `on`: what is written on the thing that has the keyboard, as far as it is known.
pub fn keys_risk(exe: &str, keys: &[Stroke], on: &str) -> Option<Risk> {
    let p = program(exe);
    let has = |f: &dyn Fn(&Stroke) -> bool| keys.iter().any(f);
    let enter = has(&|k| k.key == 0x0d && !k.shift);
    if (p == "explorer" || mails(&p)) && has(&|k| k.key == 0x2e || k.ctrl && k.key == 0x44) {
        return Some(Risk::Delete);
    }
    let sends = enter && (talks(exe) || browses(&p) && !seeks(on)) || mails(&p) && has(&|k| k.ctrl && k.key == 0x0d || k.alt && k.key == 0x53);
    let starts = enter && p == "explorer";
    // Enter and the space bar press what has the keyboard.
    let on = if enter || has(&|k| k.key == 0x20) { risk(on) } else { None };
    on.max(sends.then_some(Risk::Send)).max(starts.then_some(Risk::Start))
}
/// Never, whatever the user has said: where passwords are, and where Windows asks for the right to do things.
pub fn closed(exe: &str) -> bool {
    let p = program(exe);
    const ALL: &[&str] = &[
        "consent",
        "credentialuibroker",
        "logonui",
        "lockapp",
        "winlogon",
        "securityhealthui",
        "securityhealthsystray",
        "sechealthui",
        "1password",
        "bitwarden",
        "keepass",
        "keepassxc",
        "lastpass",
        "dashlane",
        "enpass",
        "protonpass",
        "proton pass",
        "nordpass",
        "roboform",
        "regedit",
        "mmc",
        "gpedit",
        "rancor",
    ];
    ALL.contains(&p.as_str())
}
/// Whoever may type there can do anything on this computer. Worth a word before it is allowed.
pub fn anything(exe: &str) -> bool {
    matches!(
        program(exe).as_str(),
        "explorer" | "windowsterminal" | "cmd" | "powershell" | "pwsh" | "conhost" | "openconsole" | "wezterm-gui" | "alacritty" | "mintty" | "wsl" | "putty" | "hyper" | "warp" | "tabby"
    )
}
/// Files with these endings do something when they are opened, instead of being shown.
pub fn runs(ending: &str) -> bool {
    const ALL: &[&str] = &[
        "exe",
        "com",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "hta",
        "msi",
        "msix",
        "appx",
        "msp",
        "msixbundle",
        "appinstaller",
        "reg",
        "scr",
        "cpl",
        "lnk",
        "url",
        "pif",
        "jar",
        "scf",
        "inf",
        "chm",
        "application",
        "gadget",
        "msc",
        "settingcontent-ms",
        "iso",
        "img",
        "vhd",
        "vhdx",
        "py",
        "pyw",
        "rb",
        "pl",
        "sh",
    ];
    ALL.contains(&ending)
}
/// Files that are only shown when they are opened. Whatever is not known here is for the user to open.
pub fn shows(ending: &str) -> bool {
    const ALL: &str = " txt md markdown log csv tsv json xml yaml yml toml ini cfg conf rtf tex srt vtt pdf epub mobi djvu doc docx odt pages xls xlsx ods numbers ppt pptx odp key \
        png jpg jpeg jfif gif webp bmp tif tiff svg heic heif avif jxl ico psd ai eps raw cr2 nef arw dng fig sketch xd blend excalidraw drawio \
        mp3 wav flac m4a ogg opus aac wma aiff mid midi mp4 mkv mov avi webm wmv m4v mpg mpeg \
        htm html css scss less ts tsx jsx vue svelte rs go c h cpp hpp cc cs java kt swift zig lua sql graphql proto diff patch ipynb lock zip 7z rar tar gz ics vcf eml stl obj gltf glb ";
    !ending.is_empty() && !ending.contains(' ') && ALL.contains(&format!(" {ending} ")) && !runs(ending)
}
/// Where Enter sends what was written.
pub fn talks(exe: &str) -> bool {
    matches!(
        program(exe).as_str(),
        "discord"
            | "slack"
            | "teams"
            | "ms-teams"
            | "whatsapp"
            | "telegram"
            | "signal"
            | "messenger"
            | "zoom"
            | "skype"
            | "element"
            | "viber"
            | "wechat"
            | "line"
            | "t3 code (nightly)"
            | "t3 code"
            | "claude"
            | "chatgpt"
    )
}

/// Keys as an agent writes them: "ctrl+s", "down*3 enter". Each is the code Windows has for it, with Ctrl, Alt and Shift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: u16,
}
pub fn strokes(s: &str) -> Result<Vec<Stroke>, String> {
    let mut out = vec![];
    for part in s.split_whitespace() {
        let (one, times) = match part.rsplit_once('*') {
            Some((k, n)) if !k.is_empty() && !n.is_empty() => (k, n.parse::<usize>().map_err(|_| format!("{part}: how often?"))?),
            _ => (part, 1),
        };
        let mut k = Stroke { ctrl: false, alt: false, shift: false, key: 0 };
        // The last plus of "ctrl++" is a key.
        let (with, last) = match one.strip_suffix('+') {
            Some(w) if w.is_empty() || w.ends_with('+') => (w.trim_end_matches('+'), "+"),
            _ => one.rsplit_once('+').unwrap_or(("", one)),
        };
        for m in with.split('+').filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "strg" => k.ctrl = true,
                "alt" | "option" => k.alt = true,
                "shift" => k.shift = true,
                "win" | "cmd" | "super" | "meta" => return Err("keys with Win belong to the user. Use the tools \"open\", \"place\" and \"computer\" instead".into()),
                m => return Err(format!("no such key: {m}")),
            }
        }
        k.key = code(last).ok_or_else(|| format!("no such key: {last}. To write text use \"type\""))?;
        if k.alt && matches!(k.key, 0x09 | 0x1b | 0x73) || k.ctrl && k.key == 0x1b || k.ctrl && k.alt && k.key == 0x2e {
            return Err(format!("{one} leaves the window. Use the tool \"place\" to change or close windows"));
        }
        out.extend(std::iter::repeat_n(k, times.min(100)));
        if out.len() > 400 {
            return Err("too many keys at once. To write text use \"type\"".into());
        }
    }
    if out.is_empty() {
        return Err("no keys".into());
    }
    Ok(out)
}
fn code(k: &str) -> Option<u16> {
    let l = k.to_ascii_lowercase();
    Some(match l.as_str() {
        "enter" | "return" => 0x0d,
        "esc" | "escape" => 0x1b,
        "tab" => 0x09,
        "space" => 0x20,
        "backspace" | "back" => 0x08,
        "delete" | "del" => 0x2e,
        "insert" | "ins" => 0x2d,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "menu" | "apps" => 0x5d,
        "+" | "plus" => 0xbb,
        "-" | "minus" => 0xbd,
        "," => 0xbc,
        "." => 0xbe,
        "/" => 0xbf,
        "`" => 0xc0,
        _ => {
            let c = l.chars().next()?;
            if l.len() == 1 && c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase() as u16
            } else {
                let n: u16 = l.strip_prefix('f')?.parse().ok()?;
                (1..=24).contains(&n).then_some(0x6f + n)?
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(depth: u16, n: u32, role: Role, name: &str) -> Node {
        Node { depth, n, role, name: name.into(), ..Default::default() }
    }
    fn window() -> Vec<Node> {
        use Role::*;
        vec![
            n(0, 0, Group, "Notes"),
            n(1, 0, Skip, "title bar"),
            n(2, 1, Button, "Close"),
            n(1, 0, Group, ""),
            n(2, 2, Button, "Save"),
            n(3, 0, Text, "Save"),
            n(2, 3, Button, ""),
            n(3, 0, Image, "\u{e10a}"),
            n(3, 0, Text, "Find"),
            Node { marks: OFF, ..n(2, 4, Button, "Undo") },
            n(1, 0, List, "Files"),
            n(2, 5, Item, "a.txt"),
            n(3, 0, Text, "a.txt"),
            Node { marks: ON, ..n(2, 6, Item, "b.txt") },
            Node { value: "hello".into(), marks: FOCUS, ..n(1, 7, Field, "Text") },
            Node { value: "hunter2".into(), marks: SECRET, ..n(1, 8, Field, "Password") },
            n(1, 0, Text, "Two"),
            n(1, 0, Text, "files"),
        ]
    }
    #[test]
    fn a_window_becomes_a_few_lines() {
        let l = say(&tidy(&window()));
        assert_eq!(
            l,
            [
                "group Notes",
                " buttons: Save #2 | Find #3 | Undo #4 [off]",
                " list Files",
                "  items: a.txt #5 | b.txt #6 [on]",
                " field Text #7 [focus] = hello",
                " field Password #8 [password, not for agents]",
                " Two files"
            ]
        );
    }
    #[test]
    fn a_password_is_never_said() {
        let v = tidy(&window());
        assert!(!say(&v).join("\n").contains("hunter2"));
        assert!(find(&v, "hunter2").is_empty());
        assert!(!news(&[], &v).unwrap_or_default().join("\n").contains("hunter2"));
    }
    #[test]
    fn only_what_is_looked_for() {
        assert_eq!(say(&find(&tidy(&window()), "B.TXT")), ["group Notes", " list Files", "  item b.txt #6 [on]"]);
        assert_eq!(say(&find(&tidy(&window()), "files")).len(), 4, "a list with what is in it, and the words at the end");
    }
    #[test]
    fn only_what_is_new() {
        let a = tidy(&window());
        let mut b = a.clone();
        assert_eq!(news(&a, &b), Some(vec![]));
        let i = b.iter().position(|x| x.n == 4).unwrap();
        b[i].marks = 0;
        b.retain(|x| x.n != 5);
        b.push(n(1, 9, Role::Button, "Yes"));
        assert_eq!(news(&a, &b).unwrap(), ["~ button Undo #4", "+ button Yes #9", "- item a.txt #5"]);
        let other: Vec<Node> = (100..200).map(|i| n(0, i, Role::Button, "x")).collect();
        assert_eq!(news(&a, &other), None, "another window altogether");
    }
    #[test]
    fn rows_say_all_their_columns() {
        let v = tidy(&[n(0, 1, Role::Row, "a.txt"), n(1, 0, Role::Text, "a.txt"), n(1, 0, Role::Text, "3 KB")]);
        assert_eq!(say(&v), ["row a.txt, 3 KB #1"]);
    }
    #[test]
    fn pages() {
        let l: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
        assert!(page(&l, 1, 1000).ends_with("line 9"));
        assert!(page(&l, 2, 30).starts_with("line 4\n") && page(&l, 2, 30).contains("page 2 of 3"));
        assert!(page(&l, 99, 30).starts_with("line 8"));
        assert_eq!(page(&[], 1, 30), "");
    }
    #[test]
    fn what_keys_set_off() {
        let k = |exe: &str, keys: &str, on: &str| keys_risk(exe, &strokes(keys).unwrap(), on);
        let (web, files, mail, note) = (r"C:\p\chrome.exe", r"C:\Windows\explorer.exe", "OUTLOOK.EXE", "notepad.exe");
        assert_eq!(k(web, "ctrl+enter", "Message"), Some(Risk::Send));
        assert_eq!(k(web, "enter", ""), Some(Risk::Send));
        assert_eq!(k(web, "enter", "Address and search bar"), None);
        assert_eq!(k(web, "shift+enter ctrl+a", "Message"), None);
        assert_eq!(k(web, "space", "Pay now"), Some(Risk::Buy));
        assert_eq!((k(files, "ctrl+d", ""), k(files, "delete", ""), k(files, "alt+d enter", "")), (Some(Risk::Delete), Some(Risk::Delete), Some(Risk::Start)));
        assert_eq!((k(mail, "enter", "Body"), k(mail, "ctrl+enter", "Body"), k(mail, "alt+s", "")), (None, Some(Risk::Send), Some(Risk::Send)));
        assert_eq!((k(note, "enter", "Text"), k(note, "enter", "Don't save"), k("discord.exe", "enter", "")), (None, Some(Risk::Delete), Some(Risk::Send)));
        assert_eq!((press_risk(files, "setup", true), press_risk(files, "a.pdf", true), press_risk(files, "a.pdf.exe", true)), (Some(Risk::Start), None, Some(Risk::Start)));
        assert_eq!((press_risk(files, "Open", false), press_risk(files, "New folder", false), press_risk(note, "Open", false)), (Some(Risk::Start), None, None));
        assert!(shows("pdf") && !shows("exe") && !shows("pyz") && !shows("diagcab") && !shows("") && !shows("py") && !shows("pdf png"));
    }
    #[test]
    fn what_is_hard_to_take_back() {
        for (t, r) in [
            ("Send", Risk::Send),
            ("Send (Ctrl+Enter)", Risk::Send),
            ("Wyślij", Risk::Send),
            ("Place order", Risk::Buy),
            ("Zapłać 20 zł", Risk::Buy),
            ("Delete", Risk::Delete),
            ("Don't save", Risk::Delete),
            ("Löschen", Risk::Delete),
            ("削除", Risk::Delete),
            ("Delete and send", Risk::Delete),
        ] {
            assert_eq!(risk(t), Some(r), "{t}");
        }
        for t in [
            "Save",
            "Sender",
            "Postcode",
            "Sort order",
            "Order by",
            "Cancel",
            "Place",
            "Next",
            "Paypal settings",
            "",
            "A long text that says somebody wanted to send something to somebody else one day",
        ] {
            assert_eq!(risk(t), None, "{t}");
        }
    }
    #[test]
    fn some_doors_stay_shut() {
        assert!(closed(r"C:\Windows\System32\consent.exe") && closed(r"C:\X\Bitwarden.EXE") && closed("rancor.exe"));
        assert!(!closed(r"C:\Windows\System32\notepad.exe"));
        assert!(anything(r"C:\Windows\System32\cmd.exe") && !anything("notepad.exe"));
        assert!(talks("Discord.exe"));
    }
    #[test]
    fn keys_as_they_are_written() {
        let s = |s: &str| strokes(s).unwrap();
        assert_eq!(s("ctrl+s"), [Stroke { ctrl: true, alt: false, shift: false, key: 0x53 }]);
        assert_eq!(s("down*3 Enter").iter().map(|k| k.key).collect::<Vec<_>>(), [0x28, 0x28, 0x28, 0x0d]);
        assert_eq!(s("ctrl++")[0], Stroke { ctrl: true, alt: false, shift: false, key: 0xbb });
        assert_eq!(s("F12")[0].key, 0x7b);
        assert_eq!(s("+")[0].key, 0xbb);
        for bad in ["", "win+r", "alt+tab", "ctrl+alt+del", "hello", "f99", "ctrl+", "a*x"] {
            assert!(strokes(bad).is_err(), "{bad}");
        }
        assert_eq!(s("a*100000").len(), 100);
    }
    #[test]
    fn nothing_odd_gets_through() {
        assert_eq!(trim("  a\r\n\tb \u{e10a}\u{200e}c  ", 80), "a b c");
        assert_eq!(trim("abcdef", 3), "abc…");
    }
}

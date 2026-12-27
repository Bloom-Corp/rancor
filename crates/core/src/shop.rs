//! What the App centre shows first: programs that many people look for. Only facts and our own words
//! about them; their pictures come from their own sites when they are asked for.

use crate::order::Order as _;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Web,
    Talk,
    Work,
    Create,
    Media,
    Code,
    Play,
    Tools,
}
impl Group {
    pub const ALL: [Group; 8] = [Group::Web, Group::Talk, Group::Work, Group::Create, Group::Media, Group::Code, Group::Play, Group::Tools];
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    /// Its name in the list of Windows' installer.
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub site: &'static str,
    /// What it is, in English and in Polish.
    pub about: (&'static str, &'static str),
}
use Group::*;
const fn p(id: &'static str, name: &'static str, group: Group, site: &'static str, en: &'static str, pl: &'static str) -> Pick {
    Pick { id, name, group, site, about: (en, pl) }
}
pub const PICKS: &[Pick] = &[
    p("Mozilla.Firefox", "Firefox", Web, "www.firefox.com", "A browser that does not belong to an advertising company", "Przeglądarka, która nie należy do firmy reklamowej"),
    p("Google.Chrome", "Chrome", Web, "www.google.com/chrome", "The browser most sites are tried in", "Przeglądarka, w której sprawdza się większość stron"),
    p("Brave.Brave", "Brave", Web, "brave.com", "Blocks advertisements without an extension", "Blokuje reklamy bez dodatków"),
    p("Vivaldi.Vivaldi", "Vivaldi", Web, "vivaldi.com", "A browser with a setting for everything", "Przeglądarka z ustawieniem na wszystko"),
    p("Zen-Team.Zen-Browser", "Zen", Web, "zen-browser.app", "A calm browser with its tabs at the side", "Spokojna przeglądarka z kartami z boku"),
    p("Discord.Discord", "Discord", Talk, "discord.com", "Voice, video and chat with friends", "Głos, wideo i czat ze znajomymi"),
    p("Telegram.TelegramDesktop", "Telegram", Talk, "telegram.org", "Quick messages on every device", "Szybkie wiadomości na każdym urządzeniu"),
    p("OpenWhisperSystems.Signal", "Signal", Talk, "signal.org", "Messages that nobody else can read", "Wiadomości, których nikt inny nie przeczyta"),
    p("SlackTechnologies.Slack", "Slack", Talk, "slack.com", "Channels for teams", "Kanały dla zespołów"),
    p("Zoom.Zoom", "Zoom", Talk, "www.zoom.com", "Calls with many people", "Rozmowy z wieloma osobami"),
    p("Mozilla.Thunderbird", "Thunderbird", Talk, "www.thunderbird.net", "Mail from all your accounts", "Poczta ze wszystkich kont"),
    p("Obsidian.Obsidian", "Obsidian", Work, "obsidian.md", "Notes that link to each other, kept as files", "Notatki połączone ze sobą, zapisane jako pliki"),
    p("Notion.Notion", "Notion", Work, "www.notion.com", "Pages and tables for teams", "Strony i tabele dla zespołów"),
    p("TheDocumentFoundation.LibreOffice", "LibreOffice", Work, "www.libreoffice.org", "Documents, sheets and slides, free of charge", "Dokumenty, arkusze i prezentacje za darmo"),
    p("SumatraPDF.SumatraPDF", "Sumatra PDF", Work, "www.sumatrapdfreader.org", "Opens PDF files and books at once", "Otwiera pliki PDF i książki od razu"),
    p("Bitwarden.Bitwarden", "Bitwarden", Work, "bitwarden.com", "Keeps your passwords on all devices", "Przechowuje hasła na wszystkich urządzeniach"),
    p("KeePassXCTeam.KeePassXC", "KeePassXC", Work, "keepassxc.org", "Keeps your passwords in one file of your own", "Przechowuje hasła w jednym twoim pliku"),
    p("DigitalScholar.Zotero", "Zotero", Work, "www.zotero.org", "Collects sources and writes the list of them", "Zbiera źródła i tworzy bibliografię"),
    p("Dropbox.Dropbox", "Dropbox", Work, "www.dropbox.com", "A folder that is the same everywhere", "Folder, który wszędzie jest taki sam"),
    p("GIMP.GIMP.3", "GIMP", Create, "www.gimp.org", "Edits photos in depth", "Zaawansowana edycja zdjęć"),
    p("Inkscape.Inkscape", "Inkscape", Create, "inkscape.org", "Draws with curves, for logos and print", "Rysuje krzywymi, do logo i druku"),
    p("KDE.Krita", "Krita", Create, "krita.org", "Painting with a pen", "Malowanie piórem"),
    p("BlenderFoundation.Blender", "Blender", Create, "www.blender.org", "Models, films and effects in three dimensions", "Modele, filmy i efekty w trzech wymiarach"),
    p("OBSProject.OBSStudio", "OBS Studio", Create, "obsproject.com", "Records and streams the screen", "Nagrywa i transmituje ekran"),
    p("KDE.Kdenlive", "Kdenlive", Create, "kdenlive.org", "Cuts films", "Montuje filmy"),
    p("Audacity.Audacity", "Audacity", Create, "www.audacityteam.org", "Records and cuts sound", "Nagrywa i tnie dźwięk"),
    p("Figma.Figma", "Figma", Create, "www.figma.com", "Designs drawn together", "Projekty rysowane wspólnie"),
    p("darktable.darktable", "darktable", Create, "www.darktable.org", "Develops raw photos", "Wywołuje zdjęcia RAW"),
    p("VideoLAN.VLC", "VLC", Media, "www.videolan.org", "Plays every film there is", "Odtwarza każdy film"),
    p("Spotify.Spotify", "Spotify", Media, "www.spotify.com", "Music and podcasts", "Muzyka i podcasty"),
    p("PeterPawlowski.foobar2000", "foobar2000", Media, "www.foobar2000.org", "A light player for your own music", "Lekki odtwarzacz własnej muzyki"),
    p("Plex.Plex", "Plex", Media, "www.plex.tv", "Your own films on every screen", "Twoje filmy na każdym ekranie"),
    p("calibre.calibre", "calibre", Media, "calibre-ebook.com", "Sorts and converts books", "Porządkuje i zamienia książki"),
    p("HandBrake.HandBrake", "HandBrake", Media, "handbrake.fr", "Makes films smaller", "Zmniejsza filmy"),
    p("Microsoft.VisualStudioCode", "Visual Studio Code", Code, "code.visualstudio.com", "The editor with an extension for everything", "Edytor z rozszerzeniem na wszystko"),
    p("Anysphere.Cursor", "Cursor", Code, "cursor.com", "An editor that writes along", "Edytor, który pisze razem z tobą"),
    p("ZedIndustries.Zed", "Zed", Code, "zed.dev", "A very fast editor", "Bardzo szybki edytor"),
    p("Git.Git", "Git", Code, "git-scm.com", "Keeps every version of your code", "Przechowuje każdą wersję kodu"),
    p("GitHub.GitHubDesktop", "GitHub Desktop", Code, "desktop.github.com", "Git without commands", "Git bez poleceń"),
    p("OpenJS.NodeJS.LTS", "Node.js", Code, "nodejs.org", "Runs JavaScript outside the browser", "Uruchamia JavaScript poza przeglądarką"),
    p("Docker.DockerDesktop", "Docker Desktop", Code, "www.docker.com", "Containers for your services", "Kontenery dla twoich usług"),
    p("JetBrains.Toolbox", "JetBrains Toolbox", Code, "www.jetbrains.com", "Installs the editors of JetBrains", "Instaluje edytory JetBrains"),
    p("Postman.Postman", "Postman", Code, "www.postman.com", "Tries out web services", "Sprawdza usługi sieciowe"),
    p("DBeaver.DBeaver.Community", "DBeaver", Code, "dbeaver.io", "Looks into any database", "Zagląda do każdej bazy danych"),
    p("Neovim.Neovim", "Neovim", Code, "neovim.io", "The editor for hands that stay on the keys", "Edytor dla dłoni, które nie schodzą z klawiszy"),
    p("Valve.Steam", "Steam", Play, "store.steampowered.com", "The largest shop for games", "Największy sklep z grami"),
    p("EpicGames.EpicGamesLauncher", "Epic Games", Play, "store.epicgames.com", "A free game every week", "Co tydzień darmowa gra"),
    p("GOG.Galaxy", "GOG Galaxy", Play, "www.gog.com", "Games without copy protection", "Gry bez zabezpieczeń"),
    p("ElectronicArts.EADesktop", "EA app", Play, "www.ea.com", "The games of Electronic Arts", "Gry Electronic Arts"),
    p("PrismLauncher.PrismLauncher", "Prism Launcher", Play, "prismlauncher.org", "Several Minecrafts side by side", "Kilka wersji Minecrafta obok siebie"),
    p("Libretro.RetroArch", "RetroArch", Play, "www.retroarch.com", "Old consoles on new screens", "Stare konsole na nowych ekranach"),
    p("7zip.7zip", "7-Zip", Tools, "www.7-zip.org", "Packs and unpacks everything", "Pakuje i rozpakowuje wszystko"),
    p("Microsoft.PowerToys", "PowerToys", Tools, "learn.microsoft.com", "Small tools from Microsoft", "Małe narzędzia od Microsoftu"),
    p("LocalSend.LocalSend", "LocalSend", Tools, "localsend.org", "Sends files to devices nearby", "Wysyła pliki do urządzeń w pobliżu"),
    p("ShareX.ShareX", "ShareX", Tools, "getsharex.com", "Pictures of the screen, with arrows and steps", "Zrzuty ekranu ze strzałkami i krokami"),
    p("qBittorrent.qBittorrent", "qBittorrent", Tools, "www.qbittorrent.org", "Torrents without advertisements", "Torrenty bez reklam"),
    p("WinDirStat.WinDirStat", "WinDirStat", Tools, "windirstat.net", "Shows what fills your disk", "Pokazuje, co zajmuje dysk"),
    p("Rufus.Rufus", "Rufus", Tools, "rufus.ie", "Makes USB sticks that start a computer", "Tworzy startowe pendrive'y"),
    p("Tailscale.Tailscale", "Tailscale", Tools, "tailscale.com", "Your devices in one private network", "Twoje urządzenia w jednej prywatnej sieci"),
    p("Proton.ProtonVPN", "Proton VPN", Tools, "protonvpn.com", "A private way out into the network", "Prywatna droga do sieci"),
];
pub fn pick(id: &str) -> Option<&'static Pick> {
    PICKS.iter().find(|p| p.id.eq_ignore_ascii_case(id))
}
/// The two or three that open the page of this day.
pub fn of_the_day(day: i64) -> [&'static Pick; 3] {
    // A step without a common divisor visits all of them before one comes back.
    let n = PICKS.len();
    let at = |i: usize| &PICKS[(day.rem_euclid(1 << 20) as usize * 3 + i) * 23 % n];
    [at(0), at(1), at(2)]
}
/// The names of an address without `www.`: `https://www.gimp.org/downloads` → `www.gimp.org`.
pub fn host(url: &str) -> Option<&str> {
    let s = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let s = s.split(['/', '?', '#']).next()?;
    (s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c))).then_some(s)
}
/// The addresses of the pictures a page names for itself, the best one first.
pub fn pictures(html: &str, site: &str) -> Vec<String> {
    let low = html.to_ascii_lowercase();
    let mut v: Vec<(u32, String)> = vec![];
    let mut at = 0;
    while let Some(i) = low[at..].find("<link") {
        let from = at + i;
        let to = low[from..].find('>').map_or(low.len(), |n| from + n);
        at = to;
        let value = |k: &str| {
            let t = &low[from..to];
            let i = t.match_indices(k).find(|(i, _)| t[..*i].ends_with(|c: char| c.is_ascii_whitespace() || "\"'".contains(c)))?.0 + k.len();
            let rest = html.get(from + i..to)?.trim_start();
            Some(match rest.chars().next()? {
                q @ ('"' | '\'') => rest[1..].split(q).next()?.to_string(),
                _ => rest.split([' ', '>']).next()?.to_string(),
            })
        };
        let rel = value("rel=").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = value("href=").filter(|h| !h.is_empty() && !h.starts_with("data:")) else { continue };
        let size = value("sizes=").and_then(|s| s.split(['x', 'X']).next()?.trim().parse::<u32>().ok());
        let kind = href.split('?').next().map(|h| h.rsplit('.').next().unwrap_or("").to_ascii_lowercase()).unwrap_or_default();
        let worth = match rel.as_str() {
            r if r.contains("apple-touch-icon") => size.unwrap_or(180) + 1000,
            // An old kind of file, but often with a large picture in it.
            "icon" | "shortcut icon" if kind == "png" || kind == "ico" => size.unwrap_or(49),
            _ => continue,
        };
        // Small ones look worse than a letter.
        if worth >= 48 {
            let url = match () {
                _ if href.starts_with("https://") => href,
                _ if href.starts_with("//") => format!("https:{href}"),
                _ if href.starts_with('/') => format!("https://{site}{href}"),
                _ if href.contains("://") => continue,
                _ => format!("https://{site}/{href}"),
            };
            v.push((worth, url));
        }
    }
    v.order_key(|p| std::cmp::Reverse(p.0));
    v.into_iter().map(|p| p.1).collect()
}
/// Whether a site belongs to one maker alone, so that its picture is the picture of the app.
pub fn own_site(host: &str) -> bool {
    !["github.com", "gitlab.com", "sourceforge.net", "github.io", "google.com", "microsoft.com", "apps.microsoft.com", "codeberg.org", "bitbucket.org"]
        .iter()
        .any(|h| host == *h || host.strip_suffix(h).is_some_and(|r| r.ends_with('.') && *h != "github.io"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_list_is_whole() {
        for (i, p) in PICKS.iter().enumerate() {
            assert!(PICKS[i + 1..].iter().all(|q| q.id != p.id), "{}", p.id);
            assert!(!p.about.0.ends_with('.') && !p.about.1.ends_with('.') && p.site.contains('.'), "{}", p.id);
        }
        assert!(Group::ALL.iter().all(|g| PICKS.iter().filter(|p| p.group == *g).count() >= 5));
        let mut seen: Vec<&str> = (0..PICKS.len() as i64 / 3).flat_map(of_the_day).map(|p| p.id).collect();
        seen.order();
        seen.dedup();
        assert!(seen.len() >= PICKS.len() - 3, "{}", seen.len());
    }
    #[test]
    fn sites() {
        assert_eq!(host("https://www.gimp.org/downloads"), Some("www.gimp.org"));
        assert_eq!(host("ftp://x"), None);
        let page = r#"<LINK rel="icon" href="/f.png" sizes="32x32"><link sizes="180x180" rel=apple-touch-icon href=//cdn.x.org/a.png><link rel="icon" sizes="192x192" href="big.png">"#;
        assert_eq!(pictures(page, "x.org"), ["https://cdn.x.org/a.png", "https://x.org/big.png"]);
        assert!(pictures("<link rel=\"stylesheet\" href=\"a.css\"", "x.org").is_empty());
        assert!(own_site("www.gimp.org") && !own_site("github.com") && !own_site("www.google.com") && own_site("tool.github.io"));
    }
}

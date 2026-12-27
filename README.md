# Rancor

A liquid-glass desktop shell for Windows 11. It replaces the taskbar, Start menu, Alt+Tab, quick settings and Notification Centre, and ships with its own file manager, previewer, screenshot studio and eleven small apps. Built as a single native Rust program, rendered through Windows' own compositor.

**[Visit the site](https://bloom-corp.github.io/rancor/)** · [Trailer](https://bloom-corp.github.io/rancor/#film) · [Download](../../releases/latest) · [Changelog](CHANGELOG.md)

[![Watch the 40-second trailer](site/img/film.jpg)](https://bloom-corp.github.io/rancor/#film)

![Rancor menu bar, dock and Notification Centre](docs/images/desk.jpg)

<sup>Desktop shots are rendered directly by Rancor using sample data (`rancor --render desk`).</sup>

## Install

Open *Terminal* or *PowerShell* and run:

```powershell
irm https://bloom-corp.github.io/rancor/install.ps1 | iex
```

The script downloads the latest release, checks its SHA-256 hash and installs it for your user account. You can [read the whole script](site/install.ps1) first — it's short.

To install manually:

1. Grab `rancor-setup.exe` (x64) or `rancor-setup-arm64.exe` (ARM) from the [latest release](../../releases/latest) and run it.
2. Rancor isn't signed yet, so Windows may warn that the publisher is unknown. Click *More info*, then *Run anyway*. To verify the download first, match the SHA-256 on the release page with `Get-FileHash rancor-setup.exe`.

Either route installs for your account only, with no administrator prompt; the one-line installer picks the right build for your processor automatically. Remove it anytime through *Installed apps* in Windows to restore the standard taskbar. Just want a peek? Download `rancor.exe` (x64) or `rancor-arm64.exe` (ARM) and launch it with `--try` to run it alongside your taskbar without taking any shortcuts.

Requires Windows 11 on x64 or ARM (the ARM build has not yet been tested by hand on a real ARM computer). At rest, it used under 0.2% of one core and 35 MB of memory (measured over 20 idle seconds on a Ryzen 5 5600H laptop, 26 December 2026).

## Highlights

- **Two layouts.** *Mac* pairs a top menu bar (showing the front app's menus) with a magnifying dock, fanning folders, live minimised windows and drag-and-drop. *Pill* floats a single row of islands around an expandable centre pill.
- **Live island.** Music, timers, downloads and your next event live inside the menu bar, opening into a file shelf and a mirror.
- **Phone integration.** An iPhone links over Bluetooth for notifications, calls, music and messages. Any phone can exchange files, photos and text over your local Wi-Fi in a browser. Both are off until enabled.
- **Window snapping & gestures.** Snap windows side by side with the mouse or Win + arrows, and save named layouts. Three-finger touchpad swipes reveal all windows, app windows or virtual desktops.
- **Instant search (`Win`).** Apps, files, windows, settings, maths, units, dates, clipboard items and the web — with contextual actions beside every result. Accepts natural phrasing too, like `make this smaller than 2 MB` or `quiet until 3`.
- **Window overview (`Win+Tab`).** Fans every open window live across the screen, with virtual desktops along the top.
- **Profiles (`Win+F1`–`F4`).** Swap your dock, look, open apps and quiet rules for work, gaming or coding. Press the same key to revert.
- **Pointer ring & drop shelf (`Win+Q`).** Hold Alt while dragging files to convert, shrink, rotate, zip or send them. Shake dragged files to summon a holding shelf. Win + right-click snaps any window straight where you point.
- **AI agents on your terms.** Claude Code, Codex and other MCP clients read windows as compact text and act inside apps you explicitly approve. The island tracks their progress, pauses before sending, buying or deleting, and `Win+Esc` halts all of them. Bigger jobs run inside a separate Linux room with a screen you can watch or take over. Off by default.
- **Local file tools.** Convert, trim, join or shrink video and audio; merge, split, reorder, sign, fill, lock or OCR PDFs; lift subjects, build contact sheets or blur faces and numbers — all on your PC, originals preserved.
- **Infinite board (`Win+Shift+B`).** An endless canvas for shapes, linked arrows, file cards and sketches in the open [Excalidraw](https://excalidraw.com) format.
- **Selection bar & keyboard clicking.** Selecting text in almost any app surfaces quick actions: copy, search, translate or save as a note. Press `Win+F` to place click labels on every control in the active window.
- **Eleven built-in apps.** App centre (install and update apps), a terminal powered by [Ghostty](https://ghostty.org), Photos sorted by date and place, Calendar with your accounts, a music and video Player, a persistent Text editor, a Clock whose alarms ring even while Rancor is closed, Calculator, Voice memos, Camera, and an opt-in Assistant.
- **Assistant with approval.** Off until you choose a model: Claude (API key or Claude Code), any OpenAI-compatible endpoint, or local Ollama. Finds files, answers questions and takes action — showing what it will do and waiting for your yes before changing anything.
- **Android & second PC.** Encrypted over your local network: reply to phone notifications, handle calls, move files, share one clipboard and glide one cursor and keyboard across two computers. Android requires the free [KDE Connect](https://kdeconnect.kde.org) app. Preferences, notes and lists can sync across machines through any folder you pick. All three device links (iPhone, Android and second PC) are new and barely tested on other people's hardware — feedback is very welcome.
- **Sandboxed add-ons.** Add widgets, ring slots or search keywords from a single script isolated from your files and the network. [Authoring guide](docs/ADDONS.md).
- **Folder rules.** Auto-bin old screenshots or sort Downloads by file type. Off by default, with previews before running and a week of undo.
- **Screen annotation (`Win+Shift+D`).** Sketch directly over anything on screen.
- **Notification Centre (`Win+N`).** Alerts stacked by app above customisable widgets for media, calendar, weather, batteries, world clocks, screen time, to-dos and more.
- **Screenshots (`Win+Shift+S`) & recordings (`Win+Shift+R`).** Capture regions, windows, full screens, OCR text or auto-scrolling long pages. Record with system audio, click zooms, key overlays and optional camera pip. Profiles can also keep the last 30 seconds of gameplay.
- **Floating window preview (`Win+Shift+P`).** Keep a small live window pinned in the corner.
- **Quick notes (`Win+Shift+N`).** Checklists, bullet lists and instant search over any window.
- **System shortcuts.** Take over `Win+R`, `E`, `I`, `X`, `W`, `P` and `Space` with Rancor panels, or leave any key to Windows. Shake the mouse to enlarge the pointer.
- **Files & Preview.** Icons, list and column views, tabs, colour tags, Space quick look and batch rename/convert/merge. Preview opens images, video, audio, PDFs, Markdown and code — complete with annotations, text copying (OCR) and video trimming.
- **Everyday utilities.** Clipboard history (`Win+V`), home dashboard, focus timer, live lyrics, headphone battery indicators and a unified settings app covering both Rancor and Windows with single-file backup.
- **Full desktop makeover.** Opt in to icon stacks, widgets, live wallpapers, a custom lock screen, sunrise/sunset themes, Activity Monitor, coloured window buttons, Alt as Command and reversible ad clean-up.
- **Seamless sign-in.** One toggle covers bar, desktop, folders, dialogs and lock screen. Displays your wallpaper behind ribbed glass at login and restores open windows afterward. Hold Shift at sign-in to bypass; two failed starts trigger bypass automatically.
- **Move to a new PC.** Pack folders, settings and your app list to restore elsewhere, or add Rancor to a Microsoft Windows installation USB stick.
- **Tunable glass & contrast themes.** Switch between Liquid, Frosted, Ribbed and Solid, from clear to tinted. Automated tests guarantee at least 4.5:1 text contrast at every clarity setting. With a Windows contrast theme enabled, Rancor switches automatically to theme colours with clear outlines and no translucency.
- **Keyboard-only use & screen readers.** Navigate Files, previews and the board with `Tab`, `Shift+Tab` or `F6` (even while typing), small apps with `Tab` (`F6` in Text, `Ctrl+F6` in Terminal), arrows, `Enter`/`Space`, `Esc` and the menu key/`Shift+F10`. Narrator and NVDA read panels, Files, previews and all eleven apps (text on PDF pages is not read yet).
- **Touch screens.** Swipe up or down with one finger to scroll (with momentum), drag sideways for files and sliders, tap to click, press and hold to right-click, use two fingers to pan and zoom pictures and boards, and drag icons on Rancor's desktop. Tested only with simulated touch so far, not yet by hand on a real touch screen.
- **Built-in help.** Plain-text notes in English and Polish covering every shortcut, setting, app and limit, available under *Settings → Help*, in Start search, and at [bloom-corp.github.io/rancor/help.html](https://bloom-corp.github.io/rancor/help.html).

| | |
|---|---|
| ![Light-mode universal search](docs/images/find.jpg) | ![Annotating an image inside Preview](docs/images/draw.png) |
| ![Rancor Files browser](docs/images/files.png) | Idle scenes draw zero frames. *Automatic* selects the right glass material for your hardware, dropping older laptops to Frosted. |

## Privacy & Network

Release builds ping GitHub a few times a day to check for updates. You see what changed and decide whether to install, defer or skip — nothing installs silently unless you opt in, and a switch turns checks off altogether. Self-built copies never check.

Everything else stays off until you enable it: weather, lyrics, calendars, GitHub contributions, European Central Bank currency rates and iPhone app icons (fetched from Apple). The links to an Android phone and a second PC are encrypted and stay inside your local network; your PC's name is visible there only while looking for a new device. The local Wi-Fi phone page runs unencrypted inside your own network behind a secret URL. The assistant sends what you write — and what you let it read — strictly to the model you chose and nowhere else. Add-ons reach only the addresses you agreed to, and agents stay off until you turn them on. The first time you cut out a subject or blur faces, Rancor asks before downloading two free models (30 MB total, from Hugging Face and GitHub); your image stays on your PC. The text-selection bar opens your browser only when you click Search or Translate. The App centre queries winget and developer sites only after you enable it. Calendar connects solely to the accounts and links you add. No accounts, no telemetry, no analytics. Settings and lists live in `%LOCALAPPDATA%\Rancor`.

## Agents

Turn agents on under *Settings → Agents* and click *Connect* beside Claude Code or Codex. Other MCP tools can use `rancor.exe --mcp` over standard input/output without opening a network port.

Anything an agent reads through Rancor is passed to that agent and its model provider; Rancor itself sends nothing anywhere. Guardrails and prompts govern actions performed through Rancor, whereas an agent's own Windows shell keeps whatever permissions you grant it. For full isolation, spin up the optional room: a separate Ubuntu WSL instance (~5 GB) without admin rights or access to your Windows drives. It has internet access and skips per-action prompts inside the room; only folders you explicitly mount are shared, and edits inside them are real.

Rancor snapshots the room before agents start so you can roll back to any of the last five states (use git for mounted Windows folders). [T3 Code](https://github.com/pingdotgg/t3code) also runs inside the room with Claude Code and Codex: press *Start*, then *Pair*, to attach it as a second machine. First launch downloads roughly 2 GB, and you sign in once.

## Known Limits

- Relies on undocumented Windows internals, so major OS updates may break features. `rancor --restore` always restores the taskbar, and crashes restore it automatically.
- Apps that draw custom menus (browsers, code editors and others) get shortcut-driven standard menus rather than native menu inspection.
- Windows retains `Win+L`, PIN sign-in and administrator prompts.
- Text-selection bars and click hints read app accessibility trees; some apps and most games omit them. Browsers may pause briefly on first use.
- Google and Outlook calendars are read-only. Video playback depends on codecs installed in Windows.
- *Safe to share* detects most faces and sensitive numbers, not every single one — review before sharing.
- Window restoration reopens apps and positions where each app supports remembering its own state.
- Adding Rancor to a Windows setup stick made with Microsoft's tool is new and hasn't been tried on a real new PC yet — keep an unmodified Microsoft stick handy.
- iPhone call audio stays on the phone; AirDrop communicates with Apple devices only.
- Run only one taskbar replacement at a time.

## Command-Line Options

```
rancor.exe              launch Rancor, or open settings if already running
rancor.exe --start      launch on sign-in (hold Shift to skip)
rancor.exe --try        run beside the Windows taskbar without hijacking keys
rancor.exe --install    install for your user with a shortcut
rancor.exe --quit       exit and restore the Windows taskbar
rancor.exe --restore    emergency taskbar restore
rancor.exe --files      open Files (optional folder path)
rancor.exe --preview    open a file in Preview
rancor.exe --draw       annotate an image
rancor.exe --board      open the board (optional file path)
rancor.exe --app clock  launch a built-in app: store, terminal, photos, calendar,
                        player, text, clock, calculator, voice, camera,
                        assistant
rancor.exe --mcp        start the MCP stdio server for agents
```

Dock controls: `Win+T` for keyboard focus, Ctrl+click to reveal in folder, Alt+click to hide the front app, Ctrl+Alt+click to hide everything else, Shift+click to open a new window, and scroll wheel to browse open windows.

## Building

Requires Rust, Git and Visual Studio C++ build tools. Run `bash tools/ghostty.sh` once in Git Bash to build Ghostty's `libghostty-vt` terminal engine from source (takes a few minutes). Then run `cargo build --release -p rancor-shell` and check `target\release`.
See [docs/DESIGN.md](docs/DESIGN.md) for architecture and [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines.

## Credits & Licence

**Rancor is a modified version of [Smooth](https://github.com/fursonek/smooth) by fursonek and contributors**, forked on 25 December 2026 from commit `b814982`. All subsequent changes live in [CHANGELOG.md](CHANGELOG.md) and git history. Rancor is not endorsed by Smooth's authors, and keeps its own name, icon, settings directory and shortcuts so both can coexist.

Licensed under [GNU GPL, version 3](LICENSE), matching Smooth. The `motion`, `shapes` and `compose` crates are MIT or Apache 2.0. Full third-party notices are in [docs/THIRD-PARTY.txt](docs/THIRD-PARTY.txt). Weather data courtesy of [Open-Meteo](https://open-meteo.com) (CC BY 4.0). Not affiliated with Microsoft or Apple.

# Rancor

A glass shell for Windows 11. It takes the place of the taskbar, the Start menu, Alt+Tab, the quick settings and the notification centre,
and brings its own files, preview and screenshots. One small native program written in Rust, drawn by the compositor Windows itself uses.

**[Have a look at it](https://bloom-corp.github.io/rancor/)** · [Trailer](https://bloom-corp.github.io/rancor/#film) · [Download](../../releases/latest) · [What has changed](CHANGELOG.md)

[![The trailer, 40 seconds](site/img/film.jpg)](https://bloom-corp.github.io/rancor/#film)

![A menu bar, a dock and the Notification Centre](docs/images/desk.jpg)

<sup>The pictures of the desktop are drawn by Rancor itself with made-up data (`rancor --render desk`).</sup>

## Install

Open *Terminal* or *PowerShell* and paste this line:

```powershell
irm https://bloom-corp.github.io/rancor/install.ps1 | iex
```

It fetches the latest release, compares it with its SHA-256 and installs it. [Read it first](site/install.ps1) if you like; it is short.

Or do it by hand:

1. Get `rancor-setup.exe` from the [latest release](../../releases/latest) and open it.
2. Windows may say that it does not know the publisher, because the file is not signed. Choose *More info*, then *Run anyway*. If you would rather
   check first, compare the SHA-256 shown next to the file on the release page with `Get-FileHash rancor-setup.exe`.

Either way it installs for you only and needs no administrator. To remove it, use *Installed apps* in Windows; the taskbar comes back. Just curious? Download
`rancor.exe` instead and start it with `--try`: it then stands next to the taskbar and takes no keys.

Needs Windows 11 on x64.

## What it does

- **Two styles.** *Mac* has a menu bar along the top, with the menus of the app in front, and a dock with magnification, folders that fan out, live
  minimised windows and drag and drop. *Pill* is one row of floating islands around a pill that grows into whatever you need.
- **An island** in the middle of the menu bar for what goes on: the song, a timer, a download, the next appointment. It opens into a shelf for
  files and a mirror.
- **Your phone.** An iPhone brings its notifications, calls, music and messages over Bluetooth (first version). Any phone sends and fetches files, photos
  and texts over your own Wi-Fi, in its browser. Both are off at first.
- **Windows side by side**, by the mouse or with Win and the arrow keys, and whole layouts under a name. Three fingers on the touchpad for all windows,
  those of an app, and the desktops.
- **Search** on Win: apps, files, windows, settings, sums, units, days, what you copied and the web, and next to each result everything that can be done with it.
  It takes plain words too: `make this smaller than 2 MB`, `quiet until 3`.
- **All windows at once** on Win+Tab, live, with your desktops at the top.
- **Profiles** for work, games and code on Win+F1 to F4: the dock, the look, what is open and who may interrupt. The same key puts everything back.
- **Tools around the pointer** on Win+Q. Hold Alt while you drag files to convert, shrink, turn, zip or send them; shake them and a small shelf comes to
  hold them. Win and the right button puts a window where you point.
- **Agents that may help.** Claude Code, Codex and others read your windows as short text and press and type in the programs you allow. The island shows where they are, asks before
  anything is sent, bought or deleted, and Win+Esc stops them all. For bigger jobs they get a Linux room of their own, with a screen you can watch and take over. Off at first.
- **Anything out of any file,** on your own computer: films and sounds converted, cut, joined, below a size; PDFs put together, taken apart, signed, filled in, locked, searchable;
  pictures cut out, on one sheet, or safe to share, with faces and numbers covered. The original always stays.
- **A board** on Win+Shift+B: an endless page for boxes, arrows, cards and pictures, in the open format of [Excalidraw](https://excalidraw.com).
- **A small bar at the text you mark,** in nearly every program: copy, search, translate, note. And **clicking without the mouse:** Win+F puts letters on everything that can be clicked.
- **Small programs of its own** in Start: an app centre that gets and updates your apps, a terminal on [Ghostty](https://ghostty.org)'s engine, photos by day and place, a calendar with your accounts,
  a player for music and films, a text editor that loses nothing, a clock whose alarms ring although Rancor is closed, a calculator, voice memos and a camera.
- **An assistant,** if you bring the model: Claude with your key or through Claude Code, anything that speaks like OpenAI, or one on your own computer with Ollama. It finds, explains and does things
  on this computer; whatever changes something waits for your yes.
- **Android and your other computer,** encrypted and inside your own network: notifications you can answer, calls, files, one clipboard, and one pointer and keyboard for two computers.
  The phone needs [KDE Connect](https://kdeconnect.kde.org). Your settings, notes and lists can be the same on every computer, through a folder you choose.
- **Add-ons:** a widget, a place in the ring or a word in the search from one small script, locked away from your files and the net. [How to write one](docs/ADDONS.md).
- **Rules for folders:** old screenshots go to the bin, downloads into folders by kind. Off at first; each shows what it would do, and a week can be undone.
- **Drawing on the screen** on Win+Shift+D, over everything.
- **Notification Centre** on Win+N: one pile per program, and widgets for music, calendar, weather, batteries, world clock, screen time, to-dos and more.
- **Screenshots** on Win+Shift+S: an area, a window, the screen, the text on it, or a long page that scrolls by itself. **Recordings** on Win+Shift+R, with
  the sound of the computer, that come closer where you clicked, with your keys and your camera in them if you like. A profile can keep the last 30 seconds of a game.
- **A window in the corner** on Win+Shift+P: a small live picture above everything else.
- **Quick notes** on Win+Shift+N, with lists, boxes to tick and a search.
- **The other Windows keys too:** Win+R, E, I, X, W, P and Space open Rancor's own panels, and each can stay with Windows. Shake the mouse and the pointer
  grows.
- **Files** with icons, list, columns, tabs, coloured tags and a quick look on Space, that rename, turn, shrink and join many at once.
  **Preview** for pictures, film, sound, PDF, Markdown and code, with a pen, arrows, text, crop and blur. It lets you copy the words in a picture and trim a film.
- **What you copied** on Win+V, a home panel, a timer with focus, lyrics, headphone batteries, and a settings app for Rancor and Windows alike, from Wi-Fi to printers and updates, which saves
  everything to one file.
- **More of Windows, if you want it:** a desktop with stacks, widgets and moving wallpapers, a lock screen, themes that change with the sun, an activity
  monitor, red, yellow and green window buttons, Alt as the command key, and a clean-up of ads that can be undone.
- **Rancor from the first moment,** if you want it: one switch for all of it, your wallpaper instead of a taskbar that comes and goes after signing in, and everything open again where it was.
  Hold Shift while signing in and it stays out; after two failed starts it does so by itself.
- **To a new computer:** pack your folders, settings and the list of your apps, and get them back there. Or let Rancor add itself to Microsoft's own setup stick.
- **Glass to your taste**, from liquid to frosted to ribbed to one plain colour, and from clear to tinted. However clear, text on it keeps a contrast of at least
  4.5 : 1; a test makes sure.

| | |
|---|---|
| ![Search in the light look](docs/images/find.jpg) | ![Drawing on a picture in Preview](docs/images/draw.png) |
| ![Files](docs/images/files.png) | When nothing moves, nothing is drawn. *Automatic* picks the glass by what the computer can do, so an older laptop gets the frosted kind. |

## What goes online

Copies from the release page ask GitHub a few times a day whether there is a new version. You see what is new and choose: install, later, or skip. New ones install
by themselves only if you say so, and you can switch it all off. A copy you built yourself never asks. Everything else is off until you turn it on: weather, lyrics, calendars, GitHub contributions, currency
rates from the European Central Bank, and pictures of the apps on your iPhone, which come from Apple. The first time you cut something out of a picture, Rancor asks
whether it may fetch two free models for it (30 MB, from Hugging Face and GitHub); the picture itself stays here. The bar at marked text opens your browser when you press search or translate, and only then sends the text there. The App centre asks winget for its list, and the makers' sites for their pictures, only after you switched it on there. The calendar talks to the servers of the accounts and links you add, and to nobody else.
The page for the phone is reachable only in your own network, under a secret address, and is not encrypted. There is no
account and nothing is measured or reported. Settings and lists stay in `%LOCALAPPDATA%\Rancor`.

## Agents

Switch them on in the settings under Agents and press Connect next to Claude Code or Codex. For others there are a few lines to copy: `rancor.exe --mcp` speaks
[MCP](https://modelcontextprotocol.io) over its input and output, and opens no port.

What an agent reads through Rancor goes to that agent, and so to whoever runs its model. Rancor itself sends nothing anywhere. Its questions and limits hold for what is done through Rancor.
An agent that runs on Windows and has a shell of its own can do there whatever you let that shell do. If you want a fence around it, give it the room: a separate Ubuntu in WSL,
about 5 GB, without administrator rights and without your drives. It has the internet, and inside nothing is asked: what an agent sends from there is sent. The folders you
open in it are really yours, so what is changed there is changed.

Before agents start to work in the room, Rancor keeps a copy of what they can change in it, and you can go back to one of the last five. Folders of Windows are not in it; use git for those.
[T3 Code](https://github.com/pingdotgg/t3code) can run in the room too, with Claude Code and Codex: press Start, then Pair, and the T3 Code on Windows has it as a second computer.
Its first start fetches about 2 GB, and you sign in to your agents there once.

## Known limits

- It works with parts of Windows that Microsoft does not document, so a large update of Windows can break something. `rancor --restore` always brings the
  taskbar back, and if Rancor ends by itself, that happens on its own.
- Browsers, editors and many others draw their own menus, which nobody else can read. For those Rancor knows the usual menus and presses the keys.
- A few things stay with Windows: Win+L, the sign-in with its PIN, and the prompts of the administrator.
- The bar at marked text and the letters on buttons ask a program what is in it, as screen readers do. A few programs and most games do not answer. In a browser the first time takes a moment longer.
- Google and Outlook calendars can only be read. Films play if Windows has what their format needs.
- *Safe to share* finds most faces and numbers, not all of them.
- What was open comes back as far as each app remembers it. Rancor starts the app and puts its window in place; the page or the document is up to the app.
- The setup stick is new and has not been tried on a real new computer yet. Keep a second stick as Microsoft made it.
- The sound of a call on the iPhone cannot come to the computer, and AirDrop only speaks to Apple devices.
- Only one program should replace the taskbar at a time.

## Options

```
rancor.exe              start, or open the settings of the running copy
rancor.exe --start      the same after signing in: with Shift held down it stays out
rancor.exe --try        beside the Windows taskbar, no keys taken
rancor.exe --install    copy it to your programs, with a shortcut
rancor.exe --quit       end it, the taskbar comes back
rancor.exe --restore    bring the taskbar back if all else fails
rancor.exe --files      a window of Files; a folder can follow
rancor.exe --preview    a file in Preview
rancor.exe --draw       draw on a picture
rancor.exe --board      the board; a file can follow
rancor.exe --app clock  one of the small programs: store, terminal, photos, calendar,
                        player, text, clock, calculator, voice, camera,
                        assistant
rancor.exe --mcp        what an agent talks to
```

In the dock: Win+T for the keyboard, Ctrl+click shows an app in its folder, Alt+click hides the app in front, Ctrl+Alt+click all
others, Shift+click opens another window, and the wheel shows its windows.

## Building

Rust, Git and the Visual Studio C++ build tools. Run `bash tools/ghostty.sh` once in Git Bash: it builds the engine of the terminal, Ghostty's libghostty-vt, from its published source and takes a few minutes. After that `cargo build --release -p rancor-shell`, and look in `target\release`.
[docs/DESIGN.md](docs/DESIGN.md) explains how it works, [CONTRIBUTING.md](CONTRIBUTING.md) how to change it.

## Where it comes from

**Rancor is a modified version of [Smooth](https://github.com/fursonek/smooth) by fursonek and contributors**, forked on
25 December 2026 from commit `b814982`. What has changed since is in [CHANGELOG.md](CHANGELOG.md) and in the history of this
repository. It is not endorsed by the authors of Smooth. It has its own name, icon, settings folder and shortcuts, so both can be installed.

[GNU GPL, version 3](LICENSE), like Smooth. `motion`, `shapes` and `compose` are under MIT or Apache 2.0. What else is inside, and under which licence,
is in [docs/THIRD-PARTY.txt](docs/THIRD-PARTY.txt). Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0. Not affiliated with Microsoft or Apple.

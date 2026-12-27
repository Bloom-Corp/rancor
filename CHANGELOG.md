# Changelog

Each version section below doubles as its release notes when Rancor offers an update. Versions through 0.4.0 are the history of [Smooth](https://github.com/fursonek/smooth), the project Rancor grew out of.

## 0.15.1

### Better

- Rancor draws the bar before hiding the Windows taskbar and reserving space at the screen edges, so it appears sooner. On one mid-range laptop (measured with a screen recorder when starting by hand, not at a real sign-in), the bar began to appear after about 0.3 seconds instead of 0.9, and finished after about 0.8 seconds instead of 1.5; timings will vary by computer.
- During startup, Rancor now reserves space for the bar and dock once instead of several times in a row; previously it reacted to its own message asking other apps to re-send their tray icons. Real Windows Explorer restarts are still handled as before.

## 0.15.0

### New

- **Help inside the app and on the site.** Short plain-text notes on shortcuts, settings, built-in apps, privacy and limits, available in English and Polish under *Settings → Help*, in Start search, and online at https://bloom-corp.github.io/rancor/help.html.
- **Everything by keyboard.** Navigate Files, previews and the board with Tab, Shift+Tab or F6 (even while typing), move inside groups and sliders with arrows, press with Enter or Space, close with Esc and open menus with the menu key or Shift+F10. Small apps use Tab, Text uses F6 and Terminal uses Ctrl+F6.
- **Screen readers.** Narrator and NVDA read Rancor’s panels, Files, previews and all eleven built-in apps with names, states and notices. Text on PDF pages in Preview is not read yet.
- **Contrast themes.** When a Windows contrast theme is active, Rancor switches automatically to theme colours with clear outlines and no translucency.
- **Windows on ARM build.** Added a build for Windows on ARM computers, including the Terminal engine compiled for ARM. It has not been tested by hand on real ARM hardware yet.
- **Touch screens.** One finger scrolls vertically with momentum in Files, previews, small apps, panels and Settings, while sideways drags files and sliders. Tap clicks, long press right-clicks, two fingers pan and zoom pictures and boards, and one finger drags icons on Rancor’s desktop. Tested only with simulated touch so far, not yet by hand on a real touch screen.

### Better

- Files sent to a second computer now also arrive when that computer is on cable and Wi-Fi at the same time; previously the transfer could be refused because it called back from its other address.
- A phone or second computer that was away is found again more reliably: Rancor now calls up to three times, three seconds apart, instead of once, then stays quiet.
- Clearer, more natural wording across the app’s settings, menus and notices in both English and Polish.
- In the built-in Terminal, touchpad scrolling now moves programs such as editors and pagers at the right speed instead of counting every tiny step as a full notch.
- An open Files window now updates its colours right away after switching between light and dark mode.

## 0.14.0

### New

- **Assistant.** A built-in assistant that answers questions or handles tasks for you—finding and organising files, opening apps, setting a timer, or turning on quiet mode. It stays off until you choose a model: Claude (with your own API key or via Claude Code), any OpenAI-compatible server, or Ollama on your computer. Whenever it is about to change something, it shows what it plans to do and waits for your yes. Press Win+Esc to stop it.
- **Android phone link.** See and reply to notifications, check calls, media playback, and battery level, transfer files in both directions, share your clipboard, use your phone as a touchpad and keyboard, and ring it when it goes missing. This requires the free app KDE Connect on your phone. You confirm a matching code once on both devices; after that, everything travels encrypted over your local network.
- **Second computer link.** Push your pointer past the edge of the screen to carry on using another computer with the same keyboard and clipboard, and send files between them from Files, the ring, or the shelf. Press Ctrl+Alt+Esc to bring the pointer back.
- **Sync across computers.** Keep your settings, notes, and lists consistent across computers by pointing Rancor at a shared folder such as OneDrive. If you edit the same note in two places, both versions are kept; for other items, the newer change wins.
- **Add-ons.** Extend Rancor with a widget, a ring item, or a search keyword written as a single small script. Each add-on opens with a card listing what it asks for, and it can only do what is on that card and what you agree to. Add-ons run in their own separate process, walled off from your files and the network. Three examples come with the source code, and [docs/ADDONS.md](docs/ADDONS.md) covers how to write one.

Connecting Android phones, iPhones, and second computers is new and has seen very little testing on other people's devices so far. Please tell us how it goes on yours.

## 0.13.0

### New

- **Rancor everywhere.** One switch in the first tour and at the top of *Settings → General*: the bar, the keys, the desktop, folders, dialogs and the lock screen. Switched off, everything is as it was before.
- **Ribbed glass.** A fourth material next to Liquid Glass, Frosted and Solid: your wallpaper behind upright ribs that bend it, as in an old door. It is painted once, so it is light work for any computer.
- **From the first moment on.** Your wallpaper behind ribbed glass covers the screens after signing in until the bar and the dock are ready, so no other taskbar comes and goes. Under *Start with Windows*.
- **Open again what was open.** After a restart the same windows are in the same places. Games, setups and programs that run as administrator are left out.
- **A way out.** Hold Shift while signing in and Rancor stays out. If it does not get through its start twice in a row, it stays out by itself and says so.
- **Another computer.** Pack your folders, Rancor's settings and the list of your apps into one folder, and get them back on the other computer. The App centre shows what you had and gets all of it with one button.
- **A stick for a new computer.** Make one with Microsoft's own tool, and Rancor adds itself: after the first sign-in it is there. You still choose the disk, the Wi-Fi, your name and your PIN.

## 0.12.0

### New

- **Ten small programs of Rancor's own.** They are in Start and in the search, take their look from the settings, and start in a moment. Under *Settings → General* one switch
  takes them out of Start again.
  - **App centre:** find apps, get them, update all of them with one button and remove them. Windows' own installer (winget) does the work; it asks for nothing until you switch it on.
  - **Terminal:** tabs, search, PowerShell, the command prompt, every Linux you have and the agents' room. [Ghostty](https://ghostty.org)'s engine reads what programs write, so editors, git,
    tmux and agents such as Claude Code look as they should. Win+` brings one down from the top of the screen if you want that.
  - **Photos:** all your picture folders by day, month, year and place. 20,000 of them scroll without waiting. Places are looked up on your computer.
  - **Calendar:** day, week, month and year. Pull appointments to where they belong. iCloud, Nextcloud, Fastmail and other CalDAV accounts work in both directions, calendars from Google and
    Outlook can be read through their private link. Passwords are kept locked for your account.
  - **Player:** music and films from your folders, with albums, lists, a queue, words that come by themselves from files next to them, subtitles, and no gap between two songs.
  - **Text:** plain text, Markdown and code in tabs. A file of 10 MB is there at once. What you did not save is there again next time, also after a power cut.
  - **Clock:** alarms and timers that ring although Rancor is closed, and wake the computer if Windows allows it; world clock and stopwatch.
  - **Calculator:** sums, science, whole numbers for programmers, units and currencies.
  - **Voice memos:** the microphone, what the computer plays, or both. Cut them afterwards.
  - **Camera:** pictures and films, with a timer, a mirror and lines. It is only on while you can see its window.
- **The rest of the settings of Windows** in Rancor's settings: VPN, proxy and hotspot, updates, printers, accessibility, what programs may use, account and sign-in, language, date and region,
  where your screens stand, night light and HDR. *Everything in Windows* lists every page Windows has, so nothing is more than a click away.
- **"Open with" knows them.** Choose Photos, Player or Text in Windows for a kind of file, and they open it. Rancor changes no default by itself.

### Better

- In Polish, results have a comma where Polish has one, and countries have their Polish names.

## 0.11.0

### New

- **Anything out of any file, without uploading it.** Drop files on the ring, choose *Quick actions* in Files, or say it in the search. Everything is made on your
  computer, the original stays as it is, and each result can be undone.
  - **Films:** convert, get below a size you type, trim, crop, join, turn, slower or faster, a GIF, only the sound or none.
  - **Sounds:** MP3, M4A, WAV and FLAC, trim, join, smaller, faster without a higher voice.
  - **PDF:** put together, take apart, drag pages into another order, turn them, fill in forms, sign, a password, smaller, and scans whose text you can search.
    Your signature is drawn once and kept locked for your account.
  - **Pictures:** cut out what they are about, several on one sheet, read a QR code, WebP.
- **Safe to share.** Rancor covers faces, card numbers, phone numbers and keys in a picture before you send it. You see what is covered and can add to it or take it
  away. It cannot find everything, so have a look yourself.
- **The board** on Win+Shift+B: an endless page for boxes, arrows that stay attached, cards, drawings and pictures. Boards are kept in the open format of Excalidraw, so
  they open there as well, and files from there open here.
  - Draw a shape with the pen and hold still at the end: the rough box, oval, diamond or line gets neat.
  - Drop files and folders on it, or paste an address, and they become cards that open. Programs are only shown where they lie, so a board from somebody else
    cannot start anything.
  - Save it as a PDF or a picture, or send it to the phone.
  - Each profile has a board of its own, and in Dev each folder with code.
- **A small bar at the text you mark,** in browsers, editors, Office and most other programs: copy it, search it, translate it, keep it as a note. It never comes in fields
  for passwords, and *…* keeps it out of a program. It is on; you can switch it off under *Settings → Mouse and keyboard*.
- **Click without the mouse.** Win+F puts letters on everything that can be clicked in the window in front. Type them to click, with Shift for the other button.
- **Better recordings.** The film comes closer where you clicked, and every zoom can be moved or taken out afterwards. If you like, it shows the keys you press with Ctrl, Alt or Win, and
  you in a round picture in the corner.
- **The last 30 seconds.** A profile can keep them in memory while you play. Win+Shift+G makes a film of what just happened.
- **Rules for folders** under *Settings → Files and rules*: screenshots older than a week go to the bin, downloads into folders by kind, archives unpack themselves. All are off, each shows
  first what it would do, and what they did can be undone for a week.

### Better

- **Recordings have their true colours.** Dark grey came out black before.
- **WebP pictures open everywhere,** also on a Windows that does not know them.

## 0.10.0

### New

- **Agents can use this computer.** Claude Code, Codex and every other agent that knows MCP get the windows as short text and press, type and choose in them, without
  screenshots and without a service that costs extra. Most of it happens while the window stays where it is and your pointer stays yours. Off until you switch it on in
  the settings under Agents, where one button connects each of them.
- **You decide.** The first time an agent wants a program, the island asks: no, this time, or always. Before something is sent, bought or deleted it asks again. Passwords,
  sign-ins and the questions of Windows are out of reach.
- **Win+Esc stops all of them** at once, until you let them go on.
- **Files and settings with undo.** Agents move, copy, rename and zip files and change the volume, the brightness or the profile through Rancor, so it can be taken back. A
  list in the settings shows everything they did. It stays on your computer.
- **A room of their own.** On request Rancor sets up a separate Ubuntu in WSL. There every agent has a screen, a browser and a shell of its own and cannot see your disk, only
  the folders you open for it. Inside, it works without asking. Other Linux systems you have stay as they are.
- **Go back.** Rancor keeps a copy of the room before agents start to work in it. If they made a mess, choose a moment and it is as it was then.
- **T3 Code in the room.** One button starts it there with Claude Code and Codex, a second one pairs the T3 Code you have on Windows with it.
- **Watch and take over.** The island shows a live picture of where the agent works. Open its screen in a window, take over, do your part, and give it back.

## 0.9.0

### New

- **Profiles for work, games and code.** Win+F1 to F4 puts one on: its dock, its look, its windows and files, who may interrupt, how the computer behaves.
  The same key takes it off, and everything it changed goes back. A profile can also come by itself with a game, a second screen, a Wi-Fi or your
  working hours. Each has a panel: the day and who may interrupt, your games and the load, or your code, its branches and what waits on a port.
- **A ring of tools around the pointer** with Win+Q. Flick towards one, or press its letter. You choose what is in it.
- **Alt while you drag files** opens a ring for them: convert, make smaller, turn, zip, rename, move, copy, or send to the phone. Every one can be undone.
- **Shake what you drag** and a small shelf comes to the pointer. It keeps the files until you drag them out somewhere else.
- **Win and the right button** puts the window under the pointer in a half, a corner, a third, or on the next screen.
- **Say it in plain words** in the search: `make this smaller than 2 MB`, `quiet until 3`, `convert these to a pdf`, `stay awake for 2 hours`. It means the
  files you chose in Explorer or copied last.
- **Draw on the screen** with Win+Shift+D: arrows, boxes and notes over everything, which fade by themselves if you like.
- **Dim the rest:** everything but the window in front gets darker.
- **Clean the keyboard:** the keys sleep for two minutes. Both Shift keys or a click wake them.
- **What a program leaves behind.** After you uninstall one, Rancor looks for its old settings and caches. You choose what goes, and it goes to the Recycle Bin.

### Better

- **New versions ask first.** You see what was added and what was improved, and install it, put it off until tomorrow, or skip it. If you would rather not be asked, let
  them install by themselves; they wait until nobody is at the computer. Or switch it off altogether.
- **New versions are signed,** and Rancor installs none whose signature is not right.
- **Undo is easy to reach:** the island does not open over it any more.

## 0.8.0

### New

- **Quick notes** with Win+Shift+N: a panel over whatever you do, with a search, pins and lists. `- ` makes a point and `[] ` a box to tick. The
  search on Win finds your notes, and `note buy milk` writes one from there.
- **Scrolling screenshots.** Choose the long page in Win+Shift+S and an area, and Rancor scrolls and joins what it sees into one picture. Move the mouse or
  press Esc to stop; you keep what is there. Works with everything that scrolls under the wheel.
- **Shake to find the pointer.** Shake the mouse and the pointer grows until you see it.
- **More keys that belong to Rancor:** Win+R runs a program or opens a place and completes paths, Win+E opens Files, Win+I the settings, Win+X the
  tools of Windows, Win+W your widgets, Win+P what a second screen shows, Win+Space the next language of the keyboard. Each has a switch under
  *Settings → Shortcuts*.
- **Sticks and disks** show up in the island when you plug them in. Open or eject them there, in Files, or in *Settings → Storage*.
- **Installed apps** in the settings: find one and uninstall it.
- **All of Rancor in one file:** settings, to-dos, events, notes and layouts. Save it and bring it back, on this computer or another, under
  *Settings → General*.

### Better

- **The island is a part of the menu bar now:** the same glass, on the same line, and it grows out of it.
- **Rancor starts in half the time,** with a third less work for the processor, because it remembers the icons of your apps.

## 0.7.0

### New

- **Record the screen** with Win+Shift+R: an area, a window or all of it, with the sound of the computer and your microphone if you want. The time runs in
  the island, and so does the button to stop. The film lands in *Videos → Screen recordings*.
- **A window in the corner** with Win+Shift+P: a small live picture of it stays above everything else. Throw it to another corner, make it larger with
  the wheel, click to go back.
- **Search answers more:** `10 km in miles`, `72 f in c`, `days until 24 december`, `awake 2h`. It finds what you copied and every page of the settings.
  Currencies too, off at first, with the daily rates of the European Central Bank.
- **Text in pictures.** Open a picture in Preview, drag over the words, copy. It happens on your computer.
- **Trim a film** in Preview. The piece you keep becomes a new file, the old one stays.
- **Many files at once** in Files and on the desktop: rename them with numbers, turn pictures, make them JPEG, PNG or smaller, make one PDF of them, or put
  them into a new folder.
- **Stay awake** for an hour, for three, or until you say so. A cup in the bar shows it.
- **Microphone off** for every program with one press, with a sign in the bar.
- **Quiet every night,** between two times of your choice.

### Better

- Films fill the window of Preview, without black edges. The same goes for moving wallpapers.
- Four more buttons in the quick settings.

- **Settings have room to breathe.** The list of pages scrolls by itself, in two groups, with rows that are easy to hit.
- **One set of sizes everywhere:** the same letters, margins, corners, key signs and marked rows in every panel, menu and in Files.
- Menus have one line height, and no empty column where there are no signs. The Wi-Fi and Bluetooth panels are as long as their lists.
- The island: its rooms line up with what is below them, and its corners follow those of the cards inside.
- A weak Wi-Fi shows its missing arcs. Messages scroll through any number of people.

## 0.6.0

### New

- **An island in the menu bar.** It is part of the upper edge, like the notch of a MacBook, and shows what goes on: the song, a timer, a
  download, the next appointment, your AI agents. A second thing gets a small island of its own. Point at it and it opens, with a room for
  what goes on, a shelf for files you drop on it, and a mirror. The charger, Caps Lock, the volume and whoever listens or looks show up in it
  for a moment. Black or glass, notch or pill, under *Settings → Island*.
- **Your iPhone next to the computer** (first version, off at first). Over Bluetooth, with nothing installed on the phone: its
  notifications, calls to accept or decline, its music, its battery, and messages to read and to write. Turn it on and pair it under
  *Settings → iPhone*. The sound of a call stays on the phone. It has not met a real iPhone yet, so
  [tell us](https://github.com/Bloom-Corp/rancor/issues) how it goes with yours.
- **Files over Wi-Fi, with any phone** (off at first). Scan the square code and a page opens in the browser of the phone: photos, files and
  texts, both ways, inside your own network. Hold files over the island and drop them on *Send to the phone*.
- **Files instead of the Windows dialog** when a program wants to open or save something.
- **Windows side by side.** Pull a window to an edge, a corner or the bottom, or use Win and the arrow keys. Keep a set of windows under a name and
  bring it back later. A line around the window in front, other corners and matching title bars are there if you want them.
- **Red, yellow and green** over the buttons of the window in front, in the colour of its title bar. Off at first.
- **Three fingers on the touchpad:** up for all windows, down for those of the app, sideways for the desktops, and a pinch with four for Start.
- **Keys and wheel:** smooth scrolling in every program and Alt as the command key, both off at first, short words that become long texts, and emoji on Win+.
- **A desktop of its own**, off at first: icons that stay where they are, stacks, a quick look on Space, a glass menu, and a video as the wallpaper that
  rests while windows cover it. **Widgets** go on the desktop with or without it.
- **A lock screen**, off at first: the time, what plays and what comes next. When you move the mouse, Windows asks for the PIN as always.
- **Themes** keep the wallpaper, colours, pointer and sounds under a name, and can change at sunrise and sunset.
- **Activity Monitor**, and it can answer to Ctrl+Shift+Esc.
- **Clean-up** for the ads, suggestions and background things of Windows. Every switch goes back to exactly how it was.
- **Default apps** in one place, and folders from every program can open in Files.

### Better

- The dock leaves as soon as the pointer does, comes only when you go all the way to the edge, and its ends hold still while it grows.
- What needs an administrator asks once instead of every time.

All of this has its own switch, and quitting Rancor puts Windows back the way it was.

## 0.5.1

### New

- **A first minute worth having.** Three claws tear the old desktop open, the name falls into the gap, and the bar arrives on top. Then
  five short steps: the shape, the glass, what it may take over, and six keys to remember. Whatever you choose is on the screen at
  once. The claws close again when you are done. You can see it all again under *Settings → About → Welcome*.
- **One line to install it.** In PowerShell or Terminal: `irm https://bloom-corp.github.io/rancor/install.ps1 | iex`. It fetches the latest
  release from GitHub, checks it against its SHA-256 and sets it up for you only. The setup file is still there for everybody else.

### Better

- With *Reduce motion* in Windows the first minute fades instead of tearing.

## 0.5.0

The first version of Rancor.

### New

- A slim bar in one row along the top of the screen: short meters instead of rings, a battery you can read, and a wide pill with the
  song on one line, in the colour of its cover.
- A second style for the bar, under *Settings → Bar → Style*: **Mac**. A menu bar along the top with the app in front and menus for
  it, and a dock at the bottom that grows under the pointer, with a dot under what is open, badges, Downloads and the Recycle Bin.
  Its icons all have one shape, in colour or as clear glass. *Pill* stays as it was.
- **The menus of the app in front** in the menu bar. Classic programs show their own, with everything that is in them: submenus,
  ticks, and what cannot be chosen just now. Chrome, Edge, Firefox, VS Code, Terminal, Office, Discord, Spotify and more have
  menus made for them; anything else gets File, Edit and View. Left and right go from one to the next.
- **Notification Centre**, under the clock of the menu bar or with Win+N. What programs had to say lies in one pile per program, and
  below are widgets: music, calendar, weather, batteries, a world clock, screen time, to-dos, what you copied and the timer. *Edit
  widgets* puts them in your order.
- **Screenshots**, with Win+Shift+S or Print Screen. The screen stands still, menus and all, while you pull a box, point at a window
  or take all of it. Hold Space to carry the box along and Shift for a square; Enter takes the same box again. A window is taken whole even
  when something lies on it, and *In 5 s* leaves time to open something first. *Copy text* reads what is written there, on your own
  computer. The picture is copied, kept in *Pictures › Screenshots*, and waits in the bar to be dragged where it is wanted.
- **Drawing on pictures** in Preview: pen, highlighter, arrow, line, rectangle, oval, text, crop, and a blur for what is nobody's
  business. Everything drawn can still be moved, changed or undone. The original goes to the Recycle Bin when you save.
- A dock with all that belongs to it. Folders and files stand in it, and what is in a folder comes out as a fan, a grid or a list;
  its papers look out when it is pointed at. A minimised window flies into the dock and stays there as a small live picture, or goes
  into its app. The dock stands at the bottom, on the left or on the right. Pull its divider to resize it, pull things out to remove
  them, and drop files on an app, a folder, the bin or in between, where a gap opens for them. Recent apps stay for a while, a pale
  dot is for what runs without a window, and Win+T gives the dock the keyboard.
- *Settings* has become an app: Wi-Fi, Bluetooth, displays, sound, power, startup apps and more of Windows next to Rancor's own.
- **Files** and **Preview**, two apps in the same program. Files has icons, a list and columns next to each other, tabs,
  coloured tags that stay with a file when it is renamed or moved, search, undo, zip, drag and drop, and the space bar for a quick look. Preview shows pictures, film, sound, PDF, Markdown, code and text.
- **All windows at once**, with Win+Tab, from a corner of the screen, or for one app from its menu in the dock. The windows lift off
  from where they are and find a place next to each other, live. Click one, or use the arrows and Enter; Space takes a closer look,
  and the button on its corner closes it. At the top are the desktops: go to one, add one, drag a window onto one.
- The words of a song in the pill as they are sung. They come from [LRCLIB](https://lrclib.net), which is asked by title and artist,
  so this is off until you turn it on.
- The battery of headphones when they connect.
- Glass of three kinds: *Liquid Glass*, blurred as things move behind it; *Frosted*, which costs next to nothing; and one plain colour.
  *Automatic* goes by what the computer can do.
- Corners of the screen can do something: all windows, the desktop, search, the home panel, quick settings, or lock.
- A world clock. Name a city under *Settings → Weather and accounts*; the time comes from Windows, nobody is asked.
- Search has two sides: what was found, and next to it everything that can be done with the chosen one, with the keys for it.
  Ctrl+Shift+Enter runs as administrator, Ctrl+Enter shows the file in its folder, Shift+Enter opens another window and
  Ctrl+Shift+C copies the path. Pointing at a result chooses it, and an app that is open comes forward instead of starting again.
  Files that programs keep for themselves, such as `node_modules`, are left out, and searching the web is always within reach.
- Home is made of cards: the song, timer and focus, the latest of what was copied, to-dos and notifications, and the day. A card
  opens its list in place, Esc goes back, and the panel always fits the screen.
- A new kind of glass: a dark line outside, light gathered along the edge, and highlights that follow the light.
- The tint slider goes from nearly clear to nearly solid, and text stays readable all the way.
- Capsule tiles, light sliders and wide switches. The corners of panels follow what is in them.
- A name, an icon and a settings folder of its own.
- The first start asks which of the two styles you would like.
- `rancor-setup.exe` installs itself when it is opened. Copies from the release page look there for newer ones, and *Settings → About* has a switch
  for it.

### Lighter and faster

- When nothing moves, the screen rests. A long title used to go round for ever and the bars of the song never stood still, so
  Windows drew every frame of the screen for them. A title now passes by once, and again when pointed at.
- Far fewer wake-ups while idle, and about a fifth less memory after start.
- Menus are there as soon as the button is down. Keep it down, go on to a line and let go to choose it.
- Changing the style or the edge of the bar shows at once, and maximised windows no longer jump there and back.
- What is scrolled follows a finger on the touchpad at once, and gives a little at its ends.
- The icons of Start are there before it is opened, and panels open a little quicker.

### Better, from Smooth after 0.4.0

- Maximised windows no longer go under the bar.
- Icons in the notification area are kept, and can be used from the keyboard with Win+B.
- Pinned programs that did not open, now do. Monthly events show every date.

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.

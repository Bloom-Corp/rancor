# How Rancor works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
vt       what a terminal shows: a thin layer over Ghostty's libghostty-vt, linked in
js       runs the script of an add-on: a thin layer over QuickJS-ng, built from the source in it
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

The edge is four lines (`glass::edge`): a dark one outside, two soft bands inside where light gathers, and a highlight that runs from the
upper left to the lower right. They are strokes and not pictures, so they fit every shape and radius.

Before the tint, the light behind the glass goes through a tone curve (`Palette::tone`). It leaves dark places alone and holds bright ones
down (on light glass the other way round), so that clear glass shows more of what is behind and text can still be read. The curve is
worked out from the tint, for the worst case.

Four backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass), *ribbed* (the same picture, less blurred, behind upright ribs: each is a lens that squeezes five times its own width into itself, `Pixels::ribbed`) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `rancor --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

## From signing in to the desktop

Rancor starts through the `Run` key with `--start` (`shell/begin.rs`). It never replaces the shell of Windows: Explorer keeps running behind it, because apps from
the Store need it.

- **Whether to start.** With Shift held down it stays out that time and asks. `starts.txt` counts a start before anything else happens, and the count is taken away
  after twenty seconds, or when Windows ends properly. At two, the third start stays out, gives Windows its taskbar back and says so. A thread of its own ends
  a start that hangs, so the picture below cannot stay on the screen.
- **The picture.** If it is switched on, one window per screen with the wallpaper behind ribbed glass is the first thing that is made. It waits for the pictures in the dock, for at least 0.7 and at most five
  seconds, and then becomes the desktop.
- **No taskbar in between.** When Windows ends with that switch on, the taskbar is left hiding itself (`taskbar-stays.txt`), as it would otherwise be there again
  before we are. Windows normally keeps the programs of the `Run` key waiting for some seconds; two values in the registry take that away, and what they were is kept in `delay.txt`.
- **Open again.** `session.json` holds which windows are open and where, written when windows come and go, and once more when Windows ends, before the other programs hear of it.
  After the next sign-in each app is started once, with what it registered for a restart, and its windows are put where they were. Folders come back by their path. Games, setups and what runs as administrator do not.
- **Everywhere.** One switch turns on sixteen others. Which of them were off is written in `general.everywhere`, so switching it off puts back exactly those.

## To another computer

`shell/moving.rs`, `platform/moving.rs` and `core/answer.rs`. *Pack it* makes an ordinary folder, `Rancor move`: the settings, the folders of the user, and `move.json` with the apps winget knows. The list is written
last, so a box that is only half full is never taken for a whole one. Reading it, only the six folders and proper app names count, whatever else is in there. Copying never replaces a file, checks the room first, and leaves
files alone that are only in the cloud.

For a new computer the user makes a stick with Microsoft's tool. Rancor adds two things to it: itself, and an `autounattend.xml` that says yes to the licence, sets the language and the time zone,
and starts Rancor at the first sign-in. It chooses no disk, sets no password, and goes round none of the checks of Windows. An answer file of somebody else is left alone, and
taking Rancor off leaves the stick as Microsoft made it. Rancor hands out no image of Windows.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Rancor listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

- A corner of the screen that does something keeps two pixels of its own in the input window, so nothing has to follow the pointer.

## Dock

What stands in it and in which order is decided in `core/dock.rs`; where each thing is, on any side of the screen, in `shell/layout.rs`
(`Dock`, `cells`). A gap for files that are dragged in, and the gap that closes behind something pulled out, are entries of that same list.

- **Growing under the pointer** is a sum the compositor does (`compose/parts.rs`, `Lens`): the program passes on where the pointer is,
  and every icon finds its size and place by itself. Hits and names use the same sum, in `core`.
- **Minimised windows** are live pictures from the window manager. Windows asks the shell where a minimised window goes (`HSHELL_GETMINRECT`);
  the answer is the place in the dock, so its own animation flies there. The way a Mac squeezes them is not possible: the picture of a foreign
  window can be moved, cut and faded, but not bent.
- **A fan** follows a curve measured on a Mac: `x = 0.04 i + 0.0104 i²` steps to the right, and each thing leans as the curve does there.
  It is painted leaning, so it is sharp at rest, and turned back by the compositor only while it comes out. A click is turned back before it is
  compared with the straight box.
- **Folders** are watched, not polled. Their pictures are dropped as soon as no folder is open.
- **Apps without a window** are found by their processes, only every so often, and only for apps that are in the dock.

What Windows does not tell: progress on the icon of another program, and what another program would put into its menu in the dock.

## Menus of other programs

There are two kinds. A classic program has a menu that Windows keeps for it, and `GetMenu` gives it to everybody, so `platform/menus.rs` reads
the names without asking the program. Before one is opened the program gets `WM_INITMENUPOPUP`, as it would from a click, because that is when
many fill in or grey out things. This happens on a thread of its own with a limit of a quarter of a second: a program that hangs shows what it
had. What is chosen goes back as `WM_COMMAND` with the number of the line.

The others, which are most of the new ones, draw their menus themselves and tell nobody. For those `core/menus.txt` says which keys they answer
to, sorted into menus by program. UI Automation could read some of them, but only while they are open on the screen, and asking makes browsers
and everything built on them work for screen readers all the time, which costs them speed. A program that runs as administrator takes neither
messages nor keys from us, and Rancor says so.

## Notification Centre

`views/centre.rs` first makes a plan, a list of places and what stands there, and both the height of the panel and the painting come from that
plan, so they cannot disagree. Small widgets fill the gap next to the last small one even when a wide one comes between. The cards are the
same ones the home panel of the Pill style has. While widgets are put in order, nothing inside them can be pressed.

## All windows

- `mission.rs` makes one window per screen, right below the bar. It first shows exactly what is there: the live picture of the
  desktop window (`Progman`) and of every other window at its own place. Only when that has been on the screen for a frame does
  anything move, so nothing jumps. On the way back the chosen window comes to the front below the pictures.
- `compose/stage.rs` hands every flight to the compositor as a curve of cubic pieces taken from the spring. The program sleeps
  meanwhile. A flight that is interrupted goes on from where it is, with the speed it has.
- `core/mission.rs` decides the places. The windows are split into rows by their height on the desktop, sorted from the left, and
  the split that leaves them largest wins. When the strip of desktops opens they only move closer and keep their order.
- Pictures of other windows without square corners need `DwmpCreateSharedThumbnailVisual`, which is not documented. Without it
  Windows' own view opens instead.
- Virtual desktops (`platform/desks.rs`): only the question which desktop a window is on is documented. The rest uses interfaces of
  the shell, asked for by the id of the version we know. Windows changes the id with every change of the interface, so a version
  we do not know gives nothing, and then the shortcuts of Windows are pressed and windows cannot be moved. Explorer is another
  process, so all of it runs on a thread of its own, started when it is first wanted.

## Pictures of the screen

- `snap.rs` takes the pictures of all screens before it shows anything, so an open menu is in them, and lays each in a window over
  its own screen. What is chosen is cut out of that picture: it is what was seen, whatever has moved since. The dark around the box is four plain
  surfaces that the compositor cuts to size, so pulling paints nothing but the size.
- A window that nothing lies on is cut out of the same picture, glass and all. Another one is asked to paint itself (`PrintWindow`), which
  gets everything but what is seen through its glass.
- Saving, copying and reading text happen on a thread. The reading is done by `Windows.Media.Ocr`, which works on the computer itself, in
  the languages Windows is set to.
- The overlay has the keyboard while it is open. When it goes, whoever had it gets it back.
- A long page is made on a thread (`platform/roll.rs`): turn the wheel, wait until the picture rests, take it, and let `core/stitch.rs` find how far
  the rows have moved. It compares rows by a few sums, leaves out columns that never move (a wallpaper next to the page), and keeps a header or
  footer that stands still only once. If it loses the thread, it scrolls half as far. It ends when nothing moves any more, or when the user moves
  the mouse. The frame around the area is left out of the pictures by Windows itself.

## Finding the pointer

`platform/seek.rs` hears the raw movements of the mouse, no more than a hundred a second, and sleeps while it rests. `core/shake.rs` decides: a few quick
turns back and forth along one line, without a button held. The large pointer is a small window of ours that grows with a spring, while the real one is
made empty. The program that watches over Rancor gives the real one back, should Rancor end in between.

The same listener hears when text may have been marked, as Windows tells only one window of a program about the mouse: `letters::Marking` knows the pull and the double click.

## Marked text and letters

`platform/reader.rs` asks UI Automation, the way screen readers do, on a thread that sleeps until somebody asks. For marked text it goes from the thing with the keyboard upwards to the
first one that has text, and wants its selection. Nothing goes through the clipboard. A field for a password ends it at once, and so does a program on the list. What was marked must lie close to where the
mouse was, as it may have been marked long ago. A browser begins to describe its pages only when asked for the first time, so it is asked again for about a second. `textbar.rs` shows the bar; it goes
with the next key, click or turn of the wheel, and fades with the distance of the pointer.

For the letters it looks for everything that can be clicked with one question, as each answer costs a way into the other program: 130 ms in Edge for a page with 120 links in sight, 215 ms for 460. `core/letters.rs` makes
words of which none begins like another, throws out what lies on something else, and places the labels. Buttons and links are pressed without the pointer, everything else is clicked, and the pointer goes back.

## Notes

`core/notes.rs` is plain text with three marks at the start of a line: ☐, ☑ and •. The caret never stops in front of one. The page is laid out by
DirectWrite as a whole (`Shared::lay`), and the same layout answers where a click falls and where the caret stands, so they cannot disagree.
Undo keeps whole texts, one for each run of letters. Notes are written to `notes.json` a moment after the last key.

## Something new out of a file

`craft.rs` is the one list of what can be made of a file; ring, menus, search and preview all show it. Films, sounds and cutting out run in a process of their own, because a strange file may bring a decoder
down, and because they can be stopped that way. The result is written next to its place and only then gets its name.

`platform/remake.rs` reads and writes films with Media Foundation; the pictures stay on the graphics card. How good a film may be so that it fits below a size is worked out in `core/media.rs`, and if it still came
out too large it is made once more. `platform/paper.rs` changes PDFs with `lopdf` and leaves what is on a page alone. `paper::Signature` is locked with the key of the Windows account. Scans are read by the text recognition of
Windows, and the words lie invisibly on the page. `platform/cutout.rs` runs two small models with the machine learning of Windows; they are fetched once, after a question, and compared with their SHA-256.

## The board

`core/board.rs` reads and writes the format of Excalidraw. What a file says that Rancor does not know is kept, and what was not changed is written back as it was. `files/canvas.rs` paints square pieces of
the page and lets the compositor move and scale them, so moving about costs nothing even with thousands of things. Boards lie in *Documents → Boards* and save themselves.

A stroke of the pen that ends with the pen held still for half a second becomes what it was meant to be: `board::meant` measures how far it is from a line, a box, a
diamond and an oval, and leaves everything else alone. The stroke stays in the history, so one step back returns it.

Cards that open keep their address in the `link` of the format. `board::goal` decides where a link may lead: to a page, or to a file on a drive of this computer. Boards
come from other people as well, so network paths and every other kind of address lead nowhere, and what would run is shown in its folder instead of started. The title
bar says where a link leads before it is pressed.

While a profile is on, Win+Shift+B opens the board with its name (`shared_board` switches that off). For Dev it is the folder with code whose name is in the title of the
window in front, or else the first one.

## Films of the screen

The film itself never changes: clicks and the way of the pointer are noted beside it, and the zooms are made from that in the preview, where they can be moved. Keys and camera are windows on the screen (`filming.rs`), so they
are simply in the picture. Only keys with Ctrl, Alt or Win and the ones that write nothing are shown, never what is typed. The last 30 seconds are already encoded and lie in memory (`core/film.rs`, `Tape`); a whole picture every
second is where a film can begin.

## Rules for folders

`core/rules.rs` plans, `rules.rs` does it. A plan needs only the list of a folder, so what the settings show and what happens is the same thing. A watcher per folder sleeps until something changes, a timer waits for
the next file to be old enough. A file somebody has put back is left alone from then on.

## Drawing on a picture

`core/marks.rs` knows the marks, in pixels of the picture, and what they were before each change; undo swaps whole states, as there are
never many. `files/ink.rs` paints them on layers that hang on the picture and are moved and scaled with it: one with all marks at rest, and
one with the mark that is being changed, no larger than that mark. The file is painted once more in full size when it is saved, and only by
then replaces the old one. A blur is made of a few averages, at least 18 pixels each, so what was there cannot be worked out from it.

## Files and Preview

Both are windows of their own in a process of their own (`shell/files`), with the same painter and the same springs. Content that is higher
than the window is painted in bands, and only those near the view exist (`scroll.rs`). Everything slow, such as listing, sizes and pictures, is
done by workers, and what has been scrolled past is not painted any more.

A window always has one folder that the keyboard is in, whatever the view. In columns (`files/columns.rs`) that is one of them, and those to
its left and the one to its right only show their folders. When one of them is clicked, it trades places with the first: nothing is read
again, and the columns glide only as far as is needed to keep the chosen folder and what is in it in sight.

Tags live in `tags.json`, not in the files, so nothing is written into anybody's documents and it works on every disk. Beside the path is
the number the disk gave the file. When a file with a tag is not where it was, it is looked for by that number, so a tag survives
renaming and moving in other programs too, as long as the file stays on the same disk. Copies and files on other disks begin without.

## Small programs

App centre, Terminal, Photos, Calendar, Player, Text, Clock, Calculator, Voice memos, Camera and the Assistant are windows of a second process of the same program (`--app <name>`), shared by all that are
open and gone with the last one. The bar never waits for them, and they may fall without it. Terminal and Text share one of their own, so an update of the rest does not end what runs in them.

- **One frame.** `files/room.rs` owns the window, the side bar, the bar at the top, the scrolling page, menus, fields and keys. A program (`Body`) says what stands where, once, as a list
  (`sheet.rs`): it is painted from that list, and what can be clicked or read aloud is found in it. Only what can be seen is painted.
- **Terminal.** Windows' console engine (ConPTY, `platform/pty.rs`) runs the program, and Ghostty's engine turns its bytes into rows (`crates/vt`). Keys go back exactly as pressed for programs that ask
  for it. The history is packed after three quiet seconds. A program may put text on the clipboard only while its tab is the one in front. `tools/ghostty.sh` builds the engine from fixed
  sources whose SHA-256 it checks.
- **Photos.** Small pictures of everything lie in one file, mapped into memory. What can be seen is made first. The nearest city comes from a packed list of GeoNames in the program, never from the network.
- **Calendar.** A copy of every calendar lies on the disk; a change is shown at once, written down, and then sent with the server's own mark of the last version. If somebody else was faster, theirs counts,
  and you are told that yours was not taken. Passwords are sealed by Windows for the account.
- **Text.** The file is a list of lines with every step back; unsaved text goes to the disk a second after you stop. A file somebody else changed is never overwritten without a question.
- **Clock.** Windows' list of tasks starts us for an alarm and wakes the computer, so nothing of ours has to run and wait.
- **Player.** The next song is opened early and joined on. **Voice memos** lie on the disk as they are recorded and are made small afterwards. **Camera** switches the camera off when its window goes.
- **App centre.** Windows' winget does everything through its COM interface; we show what it says. Administrator questions are Windows' own.

## Settings of Windows

`platform/knobs/` has one file for each page: what Windows says now, and one function for each switch. What Windows keeps for itself (sign-in, adding an account, a VPN password) opens there. `EVERY` in
`views/windows.rs` is the list of all pages Windows has; the search finds them too, and a test makes sure each has a translation.

## Design

- **One accent.** Colour means that something is on, chosen or needs you. All the rest is text in three strengths on glass.
- **Lists are cards** with a line between rows, titles above them, and what a row does at its right end. Choices of up to four are a
  row of segments, longer ones are a menu.
- **Corners belong together:** what lies in something has its radius minus the distance to the edge.
- **A press answers at once,** in under a frame: it gets darker, it does not wait for the release. Menus open with the press.
- **Coming is slower than going.** What appears moves by the same small distance, however large it is, and what leaves never swings.
- **Nothing draws attention without a reason.** Icons hop when an app starts, wants something, or a download is there, and at no other time.
- **What has an end shows it.** Under a finger the content gives a little beyond it and draws back (`motion::Slack`).
- Everything can be reached with the keyboard, is named for screen readers, and arrives without movement when Windows is told to animate nothing.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Rancor has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Rancor ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Rancor does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Which repository to ask is put in while building, from `RANCOR_REPO`; the release
workflow sets it, and a copy built by hand has none and never asks. Rancor looks 40 seconds after it starts and every six hours, and shows a card
with what was added and improved. *Later* asks again the next day, *Skip* never for that version, and one that failed to install counts as skipped.
Only if the user says so does it install by itself: when nobody has been at the computer for a while, and not during a game, a film, a call or a
recording (`release::Memory::may`).

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `rancor.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken
download. Against somebody who can publish releases here there is a signature: `rancor.exe.sig`, ECDSA over P-256, of the version and the sum together, so an
old file cannot come back under a new number. The public key is in `core/release.rs` (a fork gives its own as `RANCOR_KEY`), `platform/sign.rs` checks it
with what Windows has for that, and a release without the file is not offered. The private key is on no server.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `rancor.new.exe`, and has to answer `--version` with `Rancor x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `rancor.old.exe`, the new one to `rancor.exe`.
3. `rancor.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `rancor.old.exe` once that is over.

The other file of a release, `rancor-setup.exe`, is the same program: by its name it knows that it should install itself. Files that a browser fetched
carry a mark, and a copy inherits it, so Windows would ask about Rancor at every start; installing takes the mark off the copy.

`site/install.ps1` does the same from one line in a terminal: it takes the setup of the latest release, compares its sum, and starts it with `--install`,
which asks nothing. What PowerShell fetches carries no mark, so Windows does not ask about the publisher there; the sum guards only against a broken download.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Rancor asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Rancor never sees a token.

## Profiles

A profile (`core/profile.rs`) says what should be different, and everything it does not mention stays. Before one goes on, the shell keeps how those things were;
when it goes off, exactly these go back, but not what the user has changed since. What was kept is on the disk, so after a crash or a power cut the next start still knows
what to put back. The power mode goes back whenever Rancor ends. One that came by itself also goes by itself, and one that was taken off by hand stays off until its reason comes anew.
Ports and repositories are looked at only while the panel is open. The branch comes from `git` itself, if there is one.

## Tools at the pointer

`ring.rs` is one window for four things: tools, files, places for a window, and the name of a file. The hook for the mouse exists only while the
Windows key is down. What is being dragged is not known before something is asked to take it, so for a moment there is a small window under the
pointer that says yes and never takes anything. What the ring does with files goes through `work`, which keeps how to undo it. The shelf (`basket.rs`) holds
paths, not files.

`core/plain.rs` understands a sentence in the search. It knows a few verbs, sizes, times and kinds of files, and says what it understood in the row, so nothing
happens that nobody meant. There is no model behind it and nothing goes online.

## Agents

An agent starts `rancor --mcp` (`shell/mcp.rs`) and speaks JSON with it. That program holds no power of its own: it calls the running Rancor over a named pipe
(`platform/wire.rs`), which only takes calls from a program in its own folder, and asks before each step. The rules are in `core/gate.rs`, the questions and the list of
what was done in `shell/hands.rs`. An answer waits 50 seconds at most, because agents give up on a call after a minute; then the agent is told to ask again.

- **Windows as text.** `platform/look.rs` reads a window the way a screen reader does, and `core/hands.rs` leaves out what says nothing. Everything that can be used has a number that stays the same.
  After a step only what changed is said. Pressing goes through the same interface, so the window need not be in front. Real keys are the last way: they wait until the user rests, and
  put the window and the pointer back.
- **Risk** is read from the name of a button: send, buy, delete, in several languages. It is looked at once more right before the press, because names change. It is a safety net and
  not a proof: a page can call a button anything.
- **A yes counts for what was shown.** The whole request belongs to the question, so the same words with other files are another question. Numbers of things belong to one window. Paths are
  followed to where they really lead before they are judged.
- **Win+Esc** raises an event both sides can see, so an agent stops between two keys and not only at the next question. What runs in the room is frozen, and goes on when the agents may.
- **Never:** password fields, sign-in and administrator windows, password managers, Rancor itself, folders of Windows, of keys and of programs' own data, and places from which things start by themselves.

The room (`platform/room.rs`) is a distribution of its own, `rancor-room`. No drive is mounted, programs of Windows cannot be started, what WSL shares between its systems is taken away
(`fence.sh`), and nobody inside can become root. Each agent gets a systemd scope with 2 GB and a virtual screen (Xvnc on a socket, no port), and all it started ends when it leaves.
Agents in the room run as the same user, so they are kept from Windows but not from each other. A folder opened for this time only is shut when the agent leaves.
`cargo run -p rancor-platform --example room` sets it up and tries the known ways out.

- **Copies.** Nobody in the room can change anything but the home of `agent` and `/work`, so a copy of the room is an archive of these two and takes a moment. One is kept when an agent comes into
  an empty room where something has changed since the last one. Going back empties both, and refuses as long as anything of Windows is still mounted there (`--example copies` tries that).
- **T3 Code** is one more agent with a place in the room: `rancor --t3`, started by the running Rancor and ended with it, so the stop key and the live picture work for it as well. It listens on
  the loopback only. Of what it says Rancor takes nothing but the pairing code, and writes the link itself.

## The assistant

`files/chat.rs` is the window, `shell/talker.rs` speaks with the model on a thread of its own, and `core/chat.rs` knows the three ways to say it: Anthropic's, the one many servers share, and
Ollama's. A fourth is the Claude Code that is already on the computer. Keys are sealed by Windows for the account and are only ever sent to the place they were entered for.

- **It has no hands of its own.** What it wants to do goes through the same door as any agent's wish (above): the same rules, the same questions, the same list, the same key that stops it. What reads
  is free to go where the rules allow; what changes something waits for a yes in the window, with all of it shown.
- **What it reads are not orders.** A page or a file comes to the model marked as something that was found, never as something the user said. That is a help and not a proof; the proof is that every
  step that changes anything still needs a yes.
- Talks stay on the computer and can be switched off. What a model runs into while it writes, such as a line that breaks, leaves what was there and says so.

## The same setup on every computer

`core/same.rs` and `shell/same.rs`. Every computer writes one file of its own into a folder the user chose, such as one of OneDrive, and reads those of the others, so two never write the same one.
Each thing carries when it was changed; the later change counts, and of a note that was changed in two places both are kept. What belongs to one computer stays there: screens, keys to
models, which devices it knows, what agents may do. Nothing runs until Windows says that the folder has changed.

## Add-ons

[ADDONS.md](ADDONS.md) says what they are for whoever writes one. `platform/cage.rs` starts the process: an AppContainer without a single right, a job with little memory and processor that may not
start others, and only one line in and one out. `crates/js` in it runs the script. `core/addon.rs` holds what may be asked for, and `shell/addons.rs` does it, or does not. Everything is decided
on our side of the line, so nothing in the cage has to be trusted. A widget says what it shows, not how, so none can look like a question of Windows.

## A phone and a second computer

`core/link.rs`, `platform/link` and `shell/friends.rs` speak the open protocol of [KDE Connect](https://kdeconnect.kde.org), version 8, written anew from how it behaves. So an Android phone needs no
app of ours, and two computers with Rancor use the same line.

- **Knowing each other.** Each makes a certificate once; its key never leaves Windows' key store. Both show a code made from both certificates and the time. After a yes on both sides only that certificate
  is let in. Nobody else gets an answer, except while the page is open and looks for new ones; then the name of the computer can be seen in the network.
- **What a device may do** is a switch each, looked at when something comes and not only when it is sent. Files go to Downloads under a name without a path, and never over another one.
- **One pointer.** A line one dot wide lies along the edge and costs nothing. When the pointer is pushed against it, two hooks take mouse and keys and send them over; they are gone as soon as it is
  back. The hooks run on a thread that does nothing else. Ctrl+Alt+Esc always brings it back, and so does a line that breaks. A pointer never leaves while a button is held, from a game, or from a locked screen.
- **Not here:** the sign-in screen and administrator windows of the other computer. Windows lets no program press there.

## What programs leave behind

Nothing in Windows says to whom a folder belongs, only its name does. `core/leftover.rs` compares it with the name, the maker and the file of the program that is
gone. Folders of Windows, of drivers and of makers are never offered, nor what another installed program could need; a name that is only similar is offered but not ticked.
It all goes to the Recycle Bin.

## The first minute

`intro.rs` is one window over the whole screen, below the windows of the bar. It comes up before the taskbar is hidden, so it is the real desktop that gets
torn. Three ellipses are clips for one picture of a world; they grow until nothing is left between them, and six pictures of letters fall in on
springs. The pictures were made once by the code behind the website and weigh 260 KB together. The compositor moves all of it.

While it is up, that world counts as the wallpaper: glass bends it, and colours taken from the wallpaper come from it. The questions are an ordinary panel
(`views/welcome.rs`), so every choice can be seen on the real bar at once. When the panel goes, for whatever reason, the claws close, the pictures are
dropped, and the old colours come back.

## Files

In `%LOCALAPPDATA%\Rancor` (or the folder in `RANCOR_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied |
| `files.json`, `tags.json`, `dock.json` | places and pins of Files; which file has which colours; apps used lately |
| `taskbar.txt` | there only while the taskbar is hidden |
| `taskbar-stays.txt`, `starts.txt`, `delay.txt` | what the start after signing in needs to know |
| `session.json` | what was open and where, if it is to be opened again |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, which one you have been told about, and those you skipped |
| `claude.json` | the last plan limits Claude Code reported |
| `addons` | the scripts of add-ons, and what each of them keeps |
| `link.cer` | who this computer is for its phone and other computers; the key to it is with Windows |
| `photos`, `calendar`, `player`, `shop`, `recordings`… | what the small programs keep: small pictures, copies of calendars, lists |
| `rules.json` | what the folder rules did in the last week, so that it can be undone |
| `models` | what cutting out needs, if you agreed to fetch it |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `rancor --try` starts beside the taskbar and takes no keys.
- `rancor --render <view> out.png [light] [pl] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `jots`, `run`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`, `live-ask`, `live-room`…
- `rancor --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `RANCOR_HOME` is the data folder. Two copies with different folders can run at once.
- `RANCOR_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `RANCOR_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard, makes no sound and never switches on the camera (`RANCOR_CAMERA=<film>` stands in for it).
- `cargo run -p rancor-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- A model of our own, an account with us, or a shop for add-ons. Whoever wants the assistant brings a model; whoever wants an add-on gets a file.
- Updates that install themselves without having been asked to: a shell should not restart in the middle of something.

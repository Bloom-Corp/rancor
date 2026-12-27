# How Rancor works

An architecture map of Rancor: its crates, core invariants, and design choices that are not obvious from reading the code alone.

## Rules

1. **The taskbar must always be recoverable.** Every code path touching the taskbar assumes the process may terminate on the very next line.
2. **Idle means idle.** The main loop blocks in `GetMessageW`. There is no frame tick, no polling for event-driven state, and anything that must be polled (such as CPU load) is polled only while visible on screen.
3. **The compositor drives motion.** Rancor sets target values; Windows' compositor animates them on its own thread at each monitor's refresh rate, so busy app code does not cause stutter.
4. **Windows-independent logic lives in `core`** and is covered by unit tests.
5. **No code inside other processes.** No injection, no in-process hooks, and no modified system files.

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

`compose` does not depend on `shell`, `platform` does not draw, and `core` contains no Windows code.

## One screen

Each monitor has a pair of full-screen windows:

- The **display** window has no redirection bitmap, owns the visual tree, and passes all pointer input through.
- The **input** window is invisible and shaped with a region covering only active islands and panels, so clicks outside them go straight to the windows underneath.

Using one pair per monitor—regardless of how many islands exist—lets a pill expand into a panel without resizing any window. Neither window appears in Alt+Tab, Win+Tab, or "show desktop".

Live window thumbnails from the window manager (`compose/thumbs.rs`) sit above painted content.

## Glass

A `Glass` combines a backdrop, tint, rim, shadow, and content. All five are bound via compositor expressions to a **single five-property set**: x, y, width, height, and corner radius. Springs animate those five properties, so layers stay locked together during transitions because none has its own independent geometry.

The rim (`glass::edge`) is drawn with four strokes rather than bitmaps: an outer dark edge, two soft inner bands where light collects, and a diagonal highlight from top-left to bottom-right. Because they are vector strokes, they adapt cleanly to any size and corner radius.

Before applying the tint, background light passes through a tone curve (`Palette::tone`) that preserves dark areas and compresses highlights (inverted for light glass). This lets clear glass show more behind it while keeping text legible. The curve is derived from the tint for the worst-case background.

There are four backdrop modes:
- *live* — blurs windows behind Rancor via the host backdrop brush.
- *wallpaper* — blurs the wallpaper once into a static bitmap (the cheapest glass-like mode).
- *ribbed* — uses the same wallpaper image with less blur behind vertical lens ribs, each compressing five times its own width into itself (`Pixels::ribbed`).
- *solid* — flat colour, also used when Windows disables transparency.

Because the live backdrop only samples what is behind the *window* (not other visuals inside the same window), menus that open over panels insert a second blur layer between backdrop and tint (`Glass::over`).

## Movement

`motion` models springs by angular frequency and damping, tracking the exact analytic state of every active spring. When an animation is interrupted, the next spring starts from the model's current position and velocity rather than querying the compositor, whose reported value lags by a frame.

Measured directly (contradicting Microsoft's documentation): the Windows spring animation `Period` parameter is `1/ω`, not the period of one oscillation.

Three independent layers keep motion decoupled:

- **Carriers** (`compose/play.rs`) move islands onto and off the screen edge. Delays ripple outward from the pointer; closer islands start smaller with less damping so they overshoot further, making the bar swell around the pointer. Interrupting a carrier reverses it from its current position.
- **App icons** use two visuals. The outer visual slides along the bar and magnifies under the pointer via an expression; the inner visual handles click squash and hop.
- **Button feedback** squeezes the highlight and spawns a clipped radial ripple at the click point, discarding it once finished.

To snap an animated property immediately, start a 1 ms animation (`glass::put`). Stopping the existing animation and assigning a value directly can fail intermittently because the compositor skips writes matching its cached target and ignores where an active animation left the property. For the same reason, starting a spring whose start and target values are equal is skipped.

When Windows disables animations, properties jump immediately and only brief fades remain.

## Painting

Views are immediate-mode functions `fn(&mut Ui)`. During a single pass, each view draws itself and records interactive regions (with action and accessible name) plus animated elements (progress bars, waveforms, carets, scrolling text). That record drives hit testing, keyboard focus, hover states, and screen-reader exposure—there is no separate widget tree to drift out of sync.

Change tracking uses topic bitmasks. Messages set topic bits, and surfaces repaint only if they subscribe to a dirty bit. Long lists are painted in strips around the visible viewport.

Direct2D renders into composition surfaces using WARP (Windows' software rasteriser). Surfaces are small and change infrequently, and on the development machine a hardware Direct2D driver alone pushed memory usage from 31 MB to 110 MB. Blurs, springs, and compositing still run on the GPU either way. Because the device can be lost at any time, every surface resource is rebuildable.

App icons are extracted straight from their source files. Using `IShellItemImageFactory` caches every requested icon at 256×256 inside the shell for the lifetime of the process, which consumed 48 MB for roughly 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

Window procedures only enqueue events; nothing mutates `App` re-entrantly, allowing a single mutable `App` without locks.

Four hard-won constraints:

- Block in `GetMessageW` with a timer rather than `MsgWaitForMultipleObjects`, because the compositor dispatches updates from inside `GetMessageW`.
- `GetMessageW` processes *sent* messages without returning, so enqueueing from one must be followed by a posted message to wake the loop.
- Keep the dispatcher queue controller alive for the full lifetime of its thread.
- Do not touch the compositor on a tick with no changes—any touch triggers a rendered frame.

Blocking or slow work (disk I/O, network, icons, audio, media) runs on worker threads and posts messages back.

## Keys

The low-level keyboard hook runs on a dedicated thread and executes only a small state machine (`platform/keys.rs`, unit-tested key by key). If the hook misses Windows' timeout, the OS silently removes it, so nothing else runs there. The state machine also reconciles its tracked modifier state against actual key state, since key-up events can vanish behind lock screens or UAC prompts. Every key-up is routed to the same target that received its key-down so keys like Ctrl never get stuck down globally.

## Handing on the keyboard

Because Start takes focus when opened, it owns the foreground right when launching an app. Windows grants foreground rights to the child process, but revokes them on the next key event—including releasing Enter. An already-running browser never received those rights at all, so its new window could appear on top without focus. Callers therefore invoke `App::expect`, which brings the first newly created window (or one flashing because foreground was denied) to the front. If focus moved elsewhere meanwhile, it stands down; if no window arrives, focus returns to whatever held it before Start.

## What was copied

`core/stash.rs` manages clipboard history and `shell/clips.rs` wires it into the app. Images are stored in their original format inside subdirectories named after the image so they keep meaningful filenames when dragged out and duplicates are never saved twice. Limits are 60 images and 150 other entries; pinned items do not count against either cap.

Pasting is staged rather than instantaneous: Rancor places the item on the clipboard, restores focus to the previous window, and sends Ctrl+V only after that window holds focus briefly and *all keys are released*. (A still-held Enter could repeat inside the target window and prematurely send a chat message.) If the window does not regain focus or runs elevated, Rancor leaves the item copied and reports that in the pill.

An image is classified as a screenshot if it comes from a screenshot tool or immediately follows a screenshot shortcut, making it animate from the pointer into the pill. While the Snipping Tool editor is focused, every stroke re-copies the image; Rancor replaces the previous entry instead of accumulating intermediates.

OLE drag-and-drop runs its own modal loop until mouse-up, so it executes on a dedicated thread (`shell/take.rs`) reading mouse state from the main thread to keep the bar responsive. Only copy semantics are advertised so external apps cannot remove items from history. Rancor renders the drag preview itself (Windows only draws one over cooperating targets and not in between), tilts it opposite the motion vector, and animates rejected screenshots back into the pill.

## Taskbar

1. `hide` records the taskbar's current state to `taskbar.txt`, enables auto-hide, and hides its windows. While `taskbar.txt` exists, there is pending state to restore.
2. A guard process waits for the main process to exit for any reason and restores the taskbar. It is spawned via a short-lived intermediate process so it sits outside the main process tree and survives "End process tree". If Explorer is not running yet, the guard retries for ten minutes.
3. If both processes die, the next startup (or `rancor --restore`) finds `taskbar.txt` and restores the taskbar.
4. When Explorer restarts, it broadcasts `TaskbarCreated`, prompting Rancor to hide the new taskbar again.

When always visible, the bar registers as a standard app bar so maximised windows stop at its edge. An auto-hiding bar reserves no work area. A short-lived helper invocation (`--strip`) retrieves the taskbar rectangle because Windows transfers that rectangle via cross-process shared memory and the first `Shell_TrayWnd` encountered in-process is Rancor's own.

## From signing in to the desktop

Rancor launches via the `Run` key with `--start` (`shell/begin.rs`). It never replaces Explorer as the Windows shell, because Store apps depend on Explorer running.

- **Startup safety.** Holding Shift at sign-in skips starting for that session and prompts the user. `starts.txt` increments before startup work begins and resets after 20 seconds or on clean shutdown. After two incomplete starts, the third run skips launch, restores the taskbar, and notifies the user. A watchdog thread aborts a hung startup so a splash overlay cannot remain stuck on screen.
- **Boot cover.** When enabled, Rancor immediately puts up a ribbed-glass wallpaper window on every monitor. It holds for at least 0.7 s and at most 5 s while dock icons load, then reveals the desktop.
- **Avoiding taskbar flicker.** On shutdown with this setting enabled, Windows' taskbar stays on auto-hide (`taskbar-stays.txt`) so it does not flash before Rancor launches. Two registry values also suppress Windows' default startup delay for `Run` entries; their original values are stored in `delay.txt`.
- **Session restore.** `session.json` tracks open windows and bounds as windows open/close, with a final flush on shutdown before other apps are notified. On next sign-in, each app launches once with its registered restart arguments and its windows are repositioned; Explorer folders reopen by path. Games, installers, and elevated apps are excluded.
- **Everywhere toggle.** One master switch enables sixteen other switches. It saves which ones were previously off in `general.everywhere` so turning it off restores only those.

## To another computer

Implemented in `shell/moving.rs`, `platform/moving.rs`, and `core/answer.rs`. *Pack it* writes a plain folder named `Rancor move` containing settings, user folders, and `move.json` (the list of apps known to winget). `move.json` is written last so an incomplete export is never treated as valid. On import, only the six user folders and valid app IDs are read regardless of any extra files present. Copies never overwrite existing files, check free space first, and skip cloud-only placeholders.

For clean Windows installs, the user creates installation media using Microsoft's tool. Rancor adds two files: itself and an `autounattend.xml` that accepts the licence, sets language and time zone, and launches Rancor at first sign-in. It never picks a disk, sets a password, or bypasses Windows hardware checks. Any existing third-party answer file is left untouched, and removing Rancor restores the drive to Microsoft's original layout. Rancor does not distribute Windows images.

## Hiding

On each monitor, the bar takes one of four visibility states (`Side` in `shell/overlay.rs`): full bar, pill only, centred panel only, or completely hidden. A pure function computes the state from whether the bar is suppressed (fullscreen window, user setting, or touching window), whether the pointer summoned it, whether a panel is open, and whether the pill has active status to show.

- Islands sit centred in a single row. When a pill appears alone, it centres itself and slides into its row position if the full bar joins it.
- In the hidden state, the window itself is hidden so the system can hand the screen directly to games and video.
- The input window keeps a 2-pixel trigger strip along the screen edge. Touching it lights the spot immediately and reveals the bar 30 ms later. It hides again once the pointer moves 80 units away.
- Fullscreen windows suppress the trigger strip so video controls remain usable and games with free-look mouse capture do not trigger the bar.
- Gaps between an island and the screen edge count as part of the island, making the summoned bar easier to hit.
- To detect windows approaching the edge, Rancor listens for move-end events globally and position changes only on the foreground window's thread (global position hooks fire for every moving object, including the cursor). A 2-second timer catches anything missed.
- Hot corners keep their own 2-pixel hit targets in the input window, avoiding continuous pointer polling.

## Dock

`core/dock.rs` controls dock items and ordering; `shell/layout.rs` (`Dock`, `cells`) computes geometry for any screen edge. Drop gaps for dragged files and closing gaps for removed items are represented as entries in the same list.

- **Magnification** is computed inside the compositor (`compose/parts.rs`, `Lens`): Rancor updates only the pointer coordinate, and each icon derives its own position and size. Hit testing and accessible names reuse the same formula from `core`.
- **Minimised windows** render as live DWM thumbnails. Responding to `HSHELL_GETMINRECT` returns the dock slot rectangle so Windows' minimise animation targets the dock. True macOS-style genie distortion is unavailable because foreign window thumbnails can only be moved, clipped, and faded—not warped.
- **Fan layout** follows a curve measured on macOS: `x = 0.04 i + 0.0104 i²` steps right, with each item tilted along the tangent. Items are painted pre-rotated so they remain crisp at rest, and un-rotated by the compositor only while animating open. Clicks are inverse-rotated before hit testing against the unrotated box.
- **Folders** use filesystem watchers rather than polling; their thumbnails are freed when no folder view is open.
- **Windowless apps** are matched by process list periodically, and only for apps pinned in the dock.

Windows does not expose other apps' taskbar progress bars or custom dock context-menu items.

## Menus of other programs

Two mechanisms cover external app menus:

1. **Classic Win32 menus.** Windows owns the menu structure, so `platform/menus.rs` reads it via `GetMenu` without asking the target app. Before displaying a submenu, Rancor sends `WM_INITMENUPOPUP` (just like a real click) so the app can populate or disable entries. That call runs on a worker thread with a 250 ms timeout so a hung app falls back to its previous menu state. Selecting an item posts `WM_COMMAND` with its command ID.
2. **Custom-drawn menus.** Most modern apps draw their own menus and expose nothing via Win32. `core/menus.txt` maps their menu structure to keyboard shortcuts per application. UI Automation could inspect some of them, but only while visibly open—and querying it forces browsers and apps built on them into persistent accessibility mode, slowing them down.

Elevated programs refuse both messages and synthesised keystrokes from Rancor; the UI tells the user when this happens.

## Notification Centre

`views/centre.rs` builds a layout plan first—a list of slots and items—then computes both panel height and rendering from that same plan so they cannot diverge. Small widgets backfill gaps next to prior small widgets even across an intervening wide widget. Cards are shared with the Pill style's home panel. Drag-reordering disables interaction inside widgets while active.

## All windows

- `mission.rs` creates one overlay window per monitor just below the bar. It first presents live thumbnails of the desktop (`Progman`) and every window in their exact current positions for one frame before animating anything, preventing visual pops. On exit, the chosen window rises underneath the thumbnails.
- `compose/stage.rs` bakes each spring trajectory into piecewise cubic curves for the compositor so the main process sleeps during motion. Interrupted flights continue from their current position and velocity.
- `core/mission.rs` computes placement by bucketing windows into rows by vertical position, sorting left-to-right, and picking the split that maximises window size. Opening the virtual desktop strip simply compacts the grid while preserving order.
- Rounded-corner thumbnails of foreign windows require the undocumented `DwmpCreateSharedThumbnailVisual`. If unavailable, Rancor falls back to Windows' native view.
- Virtual desktops (`platform/desks.rs`): only querying which desktop a window belongs to is documented. Everything else relies on shell COM interfaces identified by versioned GUIDs. Microsoft changes these GUIDs whenever interfaces change; unrecognised builds disable window moves and fall back to Windows keyboard shortcuts. Because calls talk to Explorer out-of-process, everything runs on a lazily started worker thread.

## Pictures of the screen

- `snap.rs` captures every monitor *before* showing any overlay so open menus are preserved, then places each capture over its monitor. Selections crop from that frozen bitmap rather than live screen state. The dimmed mask around the selection consists of four solid compositor surfaces resized during drag, avoiding repaints.
- An unobstructed window is cropped directly from the capture (including glass). Obscured windows are asked to paint via `PrintWindow`, which omits backdrop transparency.
- Saving, copying, and OCR run on worker threads. OCR uses `Windows.Media.Ocr` locally with Windows' installed languages.
- The capture overlay owns focus while open and restores focus to the prior window on exit.
- **Scrolling screenshots** run on a worker thread (`platform/roll.rs`): scroll the wheel, wait for the image to settle, capture, and pass to `core/stitch.rs` to detect vertical offset. Row matching compares compact row sums, ignores static columns (such as wallpaper flanking a document), and keeps fixed headers/footers only once. If alignment fails, step size halves. Capture stops when the image stops moving or the user moves the mouse. Windows excludes the selection border itself from the capture.

## Finding the pointer

`platform/seek.rs` reads raw mouse input, throttled to at most 100 events/second, and sleeps when idle. `core/shake.rs` triggers on rapid back-and-forth movement along a single axis with no buttons held. The enlarged cursor is a small Rancor window scaled by a spring while the system cursor is replaced with a blank one; the taskbar guard restores the real cursor if Rancor terminates abruptly.

Because Windows only delivers mouse events to a program's own windows, the same raw-input listener detects drag-selects and double-clicks that may have highlighted text (`letters::Marking`).

## Marked text and letters

`platform/reader.rs` queries UI Automation on an idle-sleeping worker thread. For marked text, it walks upward from the focused element to the first text-bearing ancestor and reads its selection without touching the clipboard. Password fields and apps on the exclusion list abort immediately. Selections far from the pointer are ignored to avoid stale highlights. Because browsers lazily initialise accessibility trees on first query, Rancor retries for roughly a second. `textbar.rs` renders the floating bar, dismissing it on the next key, click, or scroll, and fading it as the pointer moves away.

For hint letters, a single query fetches all clickable elements to minimise cross-process round trips (130 ms in Edge for 120 visible links; 215 ms for 460). `core/letters.rs` generates prefix-free codes, drops occluded items, and lays out labels. Buttons and links invoke via UI Automation without moving the cursor; other controls click and restore the pointer.

## Notes

`core/notes.rs` stores plain text with three line prefixes: `☐`, `☑`, and `•`. The caret is blocked from landing before a prefix. DirectWrite lays out the entire note once (`Shared::lay`), and both hit testing and caret placement query that same layout so they always agree. Undo stores whole-text snapshots grouped by typing runs. Changes flush to `notes.json` shortly after typing pauses.

## Something new out of a file

`craft.rs` defines the single catalogue of file conversions used across the ring, context menus, search, and Preview. Video, audio, and background-cutout jobs run in separate helper processes so a malformed file cannot crash the shell and cancellation can kill the process cleanly. Outputs are written to a temporary neighbour and atomically renamed on completion.

`platform/remake.rs` transcodes video with Media Foundation, keeping frames on the GPU. `core/media.rs` estimates bitrates for target file sizes and retries once if output exceeds the limit. `platform/paper.rs` edits PDFs with `lopdf` while preserving existing page content; `paper::Signature` is protected with the user's Windows account key. Scanned PDFs run through Windows OCR and embed invisible searchable text. `platform/cutout.rs` runs two small Windows ML models, downloaded only after prompting and verified by SHA-256.

## The board

`core/board.rs` reads and writes the Excalidraw format, preserving unknown fields and serialising untouched elements verbatim. `files/canvas.rs` tiles the canvas into squares shifted and scaled by the compositor, keeping pan/zoom fast even with thousands of items. Boards autosave in *Documents → Boards*.

Holding a pen stroke still for 500 ms snaps it to a recognised shape: `board::meant` tests closeness to a line, rectangle, diamond, or ellipse, leaving freehand strokes untouched. The original stroke stays in undo history so one undo reverts snapping.

Clickable cards store their target in Excalidraw's `link` field. `board::goal` restricts links to web URLs or files on local drives. Because boards can come from untrusted sources, network paths and other URI schemes are blocked, and executables open their containing folder instead of running. The title bar previews the destination before a click.

When a profile is active, Win+Shift+B opens that profile's board (unless `shared_board` disables it). Under the Dev profile, it matches the repository folder whose name appears in the active window's title, falling back to the first repo.

## Films of the screen

Recordings stay raw: pointer paths and clicks are logged alongside the video, and Preview applies (and lets you move or remove) zooms during playback. Key-press and webcam overlays (`filming.rs`) are ordinary on-screen windows captured directly into the video. Only modifier combos (Ctrl, Alt, Win) and non-printing keys appear—typed text is never shown. Replay buffers keep the last 30 seconds already encoded in memory (`core/film.rs`, `Tape`), with a keyframe every second for clean start points.

## Rules for folders

`core/rules.rs` generates action plans; `rules.rs` executes them. Planning only needs a directory listing, ensuring Settings previews match execution identically. One watcher per folder sleeps until files change, and a timer waits for the next file to cross its age threshold. Any file the user restores manually is skipped going forward.

## Drawing on a picture

`core/marks.rs` tracks annotations in image-pixel coordinates with whole-state undo snapshots (count is always small). `files/ink.rs` keeps two compositor-tracked layers: one cached layer for committed marks and one bounded to the currently dragged mark. Full-resolution rendering runs only on save, atomically replacing the original file. Blur redaction averages blocks at least 18 pixels wide so underlying content cannot be reconstructed.

## Files and Preview

Both run as separate windows in their own process (`shell/files`), sharing the shell's renderer and springs. Tall content is rendered in bands, instantiating only bands near the viewport (`scroll.rs`). Slow work (directory listing, folder sizes, thumbnails) runs on worker threads, skipping off-screen items.

Each window tracks a single active keyboard folder regardless of view mode. In column view (`files/columns.rs`), clicking an adjacent column swaps it with the active column without re-reading anything, scrolling just enough to keep the selection and its contents visible.

Tags live in `tags.json` rather than file metadata, keeping user files untouched across every filesystem. Each entry stores both the path and the filesystem file ID; if a tagged file goes missing, Rancor resolves it by ID so tags survive external renames and moves on the same volume. Copies and cross-volume moves start untagged.

## Small programs

The eleven built-in apps—App centre, Terminal, Photos, Calendar, Player, Text, Clock, Calculator, Voice memos, Camera, and Assistant—run inside a secondary process (`--app <name>`) shared across open apps and exiting when the last window closes. The bar never blocks on them, and a crash cannot take down the shell. Terminal and Text share a dedicated process of their own so updating the other apps does not kill running sessions.

- **Shared frame.** `files/room.rs` manages the window, sidebar, top bar, scrolling page, menus, fields, and keyboard input. Each app (`Body`) emits a flat display list (`sheet.rs`) used for rendering, hit testing, and screen readers; only visible items draw.
- **Terminal.** Hosts shells via ConPTY (`platform/pty.rs`) and parses output with Ghostty's engine (`crates/vt`). Key encoding preserves exact presses for programs requesting it. Scrollback compresses after three idle seconds. Apps may write the clipboard only while their tab is active. `tools/ghostty.sh` builds Ghostty from pinned sources verified by SHA-256.
- **Photos.** Stores thumbnails in a single memory-mapped file, generating visible items first. Nearest-city lookup uses a bundled GeoNames table offline—never the network.
- **Calendar.** Caches calendars locally; edits display immediately, persist locally, and upload with the server's version token. On conflict, the server copy wins and the user is notified that their edit was rejected. Credentials are sealed with Windows' per-account protection.
- **Text.** Represents files as a line list with full undo history. Unsaved changes flush one second after typing stops. External modifications are never overwritten silently.
- **Clock.** Alarms register with Windows Task Scheduler to wake the system when due, so Rancor does not need to stay running.
- **Player.** Pre-opens the next track for gapless transitions. **Voice memos** record raw to disk and compress afterward. **Camera** turns off the device as soon as its window closes.
- **App centre.** Drives winget via COM, displaying its output and delegating elevation prompts to Windows.

## Settings of Windows

`platform/knobs/` has one module per settings page with readers for current state and setters for each toggle. Windows-only flows (sign-in, adding accounts, VPN passwords) open Windows' own UI. `EVERY` in `views/windows.rs` lists every Windows settings page for search indexing, and a test verifies each entry has a translation.

## Design

- **One accent.** Colour indicates active state, selection, or attention. Everything else uses three text strengths over glass.
- **Cards for lists.** Rows separated by dividers, headings above, actions aligned right. Choices of up to four items use segmented controls; longer lists use menus.
- **Nested radii.** Inner elements subtract their inset from the outer corner radius.
- **Immediate press feedback.** Controls darken on press in under a frame rather than waiting for release; menus open on press.
- **Asymmetric motion.** Arrivals move a fixed small distance regardless of element size and take longer than exits; exits never bounce.
- **Earned motion.** Icons hop only when an app starts, requests attention, or finishes a download.
- **Bounded scrolling.** Touch scrolling stretches slightly past content edges and rebounds (`motion::Slack`).
- Everything is keyboard-accessible, named for screen readers, and skips motion when Windows disables animations.

## Moving windows

Dragging a preview out of the bar creates a floating card (`Overlay::haul`) that tracks the pointer without a spring across every monitor it overlaps. An outline indicates where the window will land; no outline means releasing is a no-op (over the bar, over its origin slot, or on the same monitor for a maximised window).

`wins::landing` computes the destination from current window bounds, and `wins::move_to` applies it. Normal windows preserve size adjusted for target monitor DPI, excluding invisible shadow borders. Maximised windows restore first because Windows otherwise keeps them pinned to their original monitor. Messages are posted, never sent, so a hung app cannot stall the bar.

Live thumbnails are repositioned in place rather than re-registered, preventing flicker during drags.

## Notification-area icons

Apps send tray icon messages to `Shell_TrayWnd`. Rancor places a window with that class in front of Explorer's, parses incoming messages, and forwards them untouched so Explorer stays synchronised and takes over seamlessly when Rancor exits. The wire format is undocumented; parsing derives from [ManagedShell](https://github.com/cairoshell/ManagedShell) (Apache-2.0) and handles arbitrary bytes without panicking.

## Limits and faces

Plan limits are read passively, never polled from external APIs. `core/usage.rs` normalises each source into a common account model: T3 Code caches in `~/.t3/caches` (limits only; other fields are ignored), Codex session logs, Claude Code status-line input, and custom files/endpoints. Matching accounts merge across sources, keeping the newer values. A T3 Code cache more than a day staler than the others is treated as stale and hidden. UI values show remaining quota unless Settings asks for used quota.

T3 Code agents are read from `userdata/statev2.sqlite`, opened read-only for the duration of a single query (3 ms on a 1.2 GB database) only after its WAL changes—because T3 Code replaces the file during compaction. Queries read only titles and states, never message bodies. `core/agents.rs` applies T3 Code's own state rules; unrecognised schemas behave as if no database exists.

Windows supplies notification text to third-party apps but omits notification images. Rancor reads the original payload from `wpndatabase.db` read-only using Windows' built-in SQLite whenever a new notification arrives, falling back to the app icon if that stops working.

## Uninstalling

Windows exposes installed apps and uninstaller entries separately with no direct link. `core/removal.rs` matches them by version-stripped name, icon executable, and install directory. Shared folders prove nothing, and ambiguous ties yield no match. Unmatched items fall back to *Installed apps* in Windows Settings.

Packaged apps are removed by Windows, Steam games by Steam, and other apps by their own uninstaller. Because many uninstallers run silently, Rancor prompts first using the uninstaller's display name (e.g., "Git" rather than the clicked "Git Bash"). Because uninstallers often copy themselves elsewhere and exit immediately, process exit does not mean completion; an app is treated as removed (and its pins dropped) only once its registry entry disappears.

## Updating

`shell/update.rs` manages updates and `core/release.rs` parses GitHub metadata. The target repository is compiled in from `RANCOR_REPO` by the release workflow; manual builds leave it empty and never check for updates. Rancor checks 40 seconds after launch and every six hours, presenting additions and improvements. *Later* postpones until the next day, *Skip* ignores that version permanently, and failed installs count as skipped. Auto-install runs only when opted in, after idle time, and never during games, video playback, calls, or recordings (`release::Memory::may`).

A release qualifies only if it is not a draft or prerelease, has a higher version number, and contains `rancor.exe` with a GitHub-computed SHA-256 digest. That digest guards against corrupted downloads and must match before execution. To defend against a compromised release account, `rancor.exe.sig` holds an ECDSA P-256 signature over the version and digest combined (preventing replay of old binaries under higher version numbers). The public key lives in `core/release.rs` (forks override it via `RANCOR_KEY`), verified via Windows crypto APIs in `platform/sign.rs`; unsigned releases are never offered. The private key is never stored on any server.

Because running executables cannot be overwritten, updates use renames:

1. Download to `rancor.new.exe` beside the binary and verify `--version` prints `Rancor x.y.z` matching the release. Architecture mismatches or antivirus removals abort here before touching the live binary.
2. Rename `rancor.exe` to `rancor.old.exe`, and `rancor.new.exe` to `rancor.exe`.
3. `rancor.old.exe --handover` waits for the old process to exit, launches the new binary, and monitors it for 20 seconds. If it crashes or fails to open windows, it reverts the names, restarts the old version, and reports the error.
4. Once handover succeeds, the new process deletes `rancor.old.exe`.

`rancor-setup.exe` is the same binary, recognising from its filename that it should install itself. Browser downloads carry a Zone.Identifier mark that would trigger warnings on every launch; installation strips that mark from the copied binary.

`site/install.ps1` provides a one-line terminal installer: it fetches the latest setup binary, verifies its SHA-256 digest, and runs it silently with `--install`. PowerShell downloads carry no browser mark; the digest protects only against corrupt downloads.

Two external contracts must never break because older versions depend on them: the release asset filename (`rancor.exe`) and the `--version` output format.

For private repositories where GitHub returns "not found", Rancor falls back to the `gh` CLI if installed; `gh` handles its own authentication and Rancor never sees a token.

## Profiles

A profile (`core/profile.rs`) overrides only the properties it specifies. Before activation, the shell snapshots prior values; on deactivation, it restores only those values—leaving anything the user modified manually in the meantime. Snapshots persist on disk so recovery works after a crash or power cut. Power mode always resets when Rancor exits. Automatically triggered profiles deactivate automatically when their trigger clears; manually deactivated ones stay off until the trigger recurs. Listening ports and git repositories are scanned only while the profile panel is open, calling `git` when present for branch names.

## Tools at the pointer

`ring.rs` uses one window for four modes: tools, file actions, window placement, and file naming. The mouse hook installs only while the Windows key is held. Because dragged content type is unknown until queried as a drop target, a tiny temporary window beneath the cursor accepts probes without taking ownership. File actions route through `work` for undo support. The shelf (`basket.rs`) stores file paths, not copies.

`core/plain.rs` parses plain-language search queries using a small set of verbs, sizes, times, and file types. It echoes its interpretation in the result row so unintended actions cannot happen silently. No AI model is involved and nothing leaves the computer.

## Agents

Agents spawn `rancor --mcp` (`shell/mcp.rs`) and communicate over JSON. The helper holds no privileges itself; it forwards requests over a named pipe (`platform/wire.rs`) that accepts connections only from executables in Rancor's own folder, asking permission before each action. Rules live in `core/gate.rs`; prompts and the action log live in `shell/hands.rs`. Prompts time out after 50 seconds (since most agents abort calls at 60 seconds) and instruct the agent to retry.

- **Windows as text.** `platform/look.rs` inspects windows via UI Automation and `core/hands.rs` strips noise. Interactive elements keep stable numeric IDs, and responses report only diffs after each action. Actions invoke through UI Automation so windows do not need focus. Synthesised keystrokes are a last resort, wait for user idle, and restore prior focus and cursor position.
- **Risk detection.** Flags sensitive button labels (send, buy, delete) in multiple languages, re-checking immediately before clicking in case labels change. This is a safety net, not a guarantee—webpages can label buttons anything.
- **Bound approvals.** Approvals include the full request, so identical text with different file targets triggers a fresh prompt. Element IDs are scoped to a single window, and file paths are canonicalised before policy checks.
- **Global stop (`Win+Esc`).** Sets a cross-side event so agents halt mid-action rather than at the next prompt. Room workloads freeze until resumed.
- **Hard exclusions.** Password fields, sign-in/UAC prompts, password managers, Rancor itself, Windows system folders, key directories, app-data folders, and autostart locations are always off-limits.

The agent room (`platform/room.rs`) is an isolated WSL distro named `rancor-room`. Windows drives are unmounted, Windows executable interop is disabled, WSL cross-distro sharing is stripped (`fence.sh`), and privilege escalation to root is blocked. Each agent receives a systemd scope capped at 2 GB and a socket-only Xvnc virtual display (no TCP port); exiting terminates everything it spawned. Agents inside the room share one user account, so they are isolated from Windows but not from each other. Temporarily shared folders close when the agent exits. `cargo run -p rancor-platform --example room` sets up the room and tests known escape vectors.

- **Snapshots.** Because agents can only modify `agent`'s home directory and `/work`, snapshots simply archive those two paths quickly. A snapshot is captured whenever an agent enters an empty room with changes since the previous snapshot. Restoring wipes both paths and refuses to proceed if any Windows mount remains (`--example copies` tests this).
- **T3 Code.** Runs inside the room via `rancor --t3`, launched and terminated by Rancor so `Win+Esc` and live thumbnails apply to it as well. It binds to loopback only. Rancor reads only the pairing code from its output and constructs the link itself.

## The assistant

`files/chat.rs` provides the window, `shell/talker.rs` talks to the model on a background thread, and `core/chat.rs` implements Anthropic's API, OpenAI-compatible servers, and Ollama, plus local Claude Code as a fourth option. API keys are sealed with Windows' per-account key protection and sent only to the endpoint they were entered for.

- **No separate privileges.** Every tool call routes through the same agent gate above—same policies, approval prompts, action log, and `Win+Esc` stop key. Read actions run where rules permit; write/mutating actions always pause for confirmation in the window with full arguments visible.
- **Untrusted content tagging.** Webpages and file contents are marked as retrieved data, not user instructions. This helps reduce prompt injection, though the actual enforcement guarantee is mandatory confirmation on every state-changing step.
- Conversations remain local and can be turned off. Mid-stream failures (such as dropped connections) preserve prior output and report the error.

## The same setup on every computer

`core/same.rs` and `shell/same.rs` sync across machines through any shared folder the user picks (such as OneDrive). Each computer writes its own separate file and reads peers' files so two machines never contend over one file. Every entry carries a modification timestamp: the newer timestamp wins, and notes edited on two machines preserve both versions. Machine-specific state stays local (displays, model API keys, paired devices, agent permissions). Sync runs only when Windows reports a folder change.

## Add-ons

See [ADDONS.md](ADDONS.md) for the authoring guide. `platform/cage.rs` launches each script inside an AppContainer with zero capabilities, inside a job object enforcing memory/CPU caps and disallowing child processes, communicating over a single stdin/stdout pipe pair running `crates/js`. `core/addon.rs` defines permitted requests and `shell/addons.rs` enforces them on Rancor's side—nothing inside the cage is trusted. Add-ons specify content rather than styling so none can spoof Windows prompts.

## A phone and a second computer

`core/link.rs`, `platform/link`, and `shell/friends.rs` implement version 8 of the open [KDE Connect](https://kdeconnect.kde.org) protocol from scratch based on observed behaviour. Android devices use the standard KDE Connect app, and paired Rancor PCs use the same protocol.

- **Pairing.** Each host generates a certificate once, keeping the private key inside Windows' key store. Pairing displays a verification code derived from both certificates and the timestamp. Once accepted on both sides, only that certificate is allowed to connect. All other peers are ignored except while actively discovering on the Settings page, when the computer's name is visible on the local network.
- **Permissions.** Each device capability has its own toggle, checked on incoming requests as well as outgoing ones. Incoming files land in Downloads under a stripped filename without overwriting existing files.
- **Shared pointer.** A 1-pixel edge strip sits idle at zero cost. Crossing it attaches mouse and keyboard hooks on a dedicated thread and forwards input until the pointer returns, at which point both hooks detach. Ctrl+Alt+Esc or a dropped connection always returns control. Pointer transfer is blocked while a mouse button is held, during games, or on locked screens.
- **Limitations.** Remote control cannot interact with the sign-in screen or elevated (UAC/admin) windows—Windows prohibits third-party input there.

## What programs leave behind

Windows does not record which folders belong to which uninstalled app, only folder names. `core/leftover.rs` matches remaining folders against the removed program's name, publisher, and executable. Windows system folders, driver directories, manufacturer folders, and anything potentially used by another installed app are excluded. Partial name matches are shown unchecked. Removal always moves items to the Recycle Bin.

## The first minute

`intro.rs` opens a full-screen window beneath the bar before hiding the taskbar, so the reveal tears apart the real desktop. Three elliptical clips reveal a world image as they expand, and six letter sprites drop in on springs. Assets are pre-rendered by the website build code (260 KB combined) and animated entirely by the compositor.

While active, that world image acts as the wallpaper for glass refraction and dynamic palette colours. Setup prompts use a normal panel (`views/welcome.rs`) so every selection updates the live bar immediately. Closing the panel—for any reason—closes the claws, releases the images, and restores prior colours.

## Files

Stored in `%LOCALAPPDATA%\Rancor` (or the directory set by `RANCOR_HOME`):

| File / folder | Purpose |
|---|---|
| `config.toml` | Settings; invalid values fall back individually, and unreadable files move to `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | User data |
| `stash` | Saved clipboard images |
| `files.json`, `tags.json`, `dock.json` | Files places and pins, file colour tags, and recently used apps |
| `taskbar.txt` | Present only while the taskbar is hidden |
| `taskbar-stays.txt`, `starts.txt`, `delay.txt` | State persisted across sign-in startup |
| `session.json` | Open windows and bounds for session restore |
| `timer.json` | Present only during an update: an active timer carried across handover |
| `update.json` | Last run version, notified version, and skipped versions |
| `claude.json` | Latest plan limits reported by Claude Code |
| `addons` | Add-on scripts and their persistent `rancor.keep` data |
| `link.cer` | Local device identity certificate for phones/PCs (private key stays in Windows' key store) |
| `photos`, `calendar`, `player`, `shop`, `recordings`… | Data for built-in apps (thumbnails, cached calendars, lists) |
| `rules.json` | Folder rule history from the past week for undo |
| `models` | Optional cutout models, downloaded after consent |
| `crash.txt` | Last panic trace, if any; never uploaded |

Every file writes to a temporary neighbour and swaps in atomically so a power cut leaves either the old or the new version intact.

## Screen readers

`crates/shell/src/uia.rs` exposes a snapshot-based UI Automation tree (`Snap`) built after repaints so queries never block on mutable UI state. The tree is lazy: `HEARD` stays false until an accessibility client requests the root provider, which dispatches `Ask::Look` to collect text and repaint once. Panels, Files, previews, and all eleven built-in apps (via `Body::aloud`) expose names, roles, states, and live status notices. Text on PDF pages inside Preview is not read yet.

## Keyboard alone

Two focus rings handle mouse-free navigation:

- `crates/shell/src/files/walk.rs` drives Files, previews, and the board. `Tab` steps through controls when not typing, `F6` works even while typing, arrows move within groups and adjust sliders, `Enter` or `Space` activates, `Esc` exits focus, and the menu key or `Shift+F10` opens the context menu.
- `crates/shell/src/files/room.rs` runs the ring for the eleven small apps. `Tab` and `F6` step focus; in Terminal and the drop-down terminal, `Ctrl+F6` is used so terminal programs keep `F6`.

## Touch screens

`crates/platform/src/touch.rs` turns Windows touch gestures into scroll and pinch events with zero idle cost. At the start of each touch, Windows sends `WM_GESTURENOTIFY` asking what is allowed at that spot:

- In Files, previews, boards, and small apps (`crates/shell/src/files/win.rs`), `Hold.fingers` supplies a `May` (`Pull`, `Roll`, or `Two`), defaulting to `May::Pull` on the desktop and `May::Roll` elsewhere.
- In panels and Settings (`crates/shell/src/win.rs`), `rolls` tracks scrollable rectangles, answering `May::Roll` inside them and `May::Pull` outside.

`WM_GESTURE` maps `GID_PAN` and `GID_ZOOM` into the same fractional wheel steps (`touch::steps`) and pinch events used by touchpads. Fractional remainders carry forward and exact multiples of 120 are nudged by 1 so scrolling tracks the finger immediately instead of triggering smooth-scroll notches.

## Contrast themes

`stark()` in `crates/platform/src/util.rs` queries `SPI_GETHIGHCONTRAST` and maps Windows' BGR `GetSysColor` values into `Stark`. `Palette::stark` in `crates/shapes/src/color.rs` builds a flat high-contrast palette (`stark: true`) using only theme colours, crisp outlines, and zero translucency, updating automatically when the Windows theme changes. To test without changing Windows settings, run with `RANCOR_TEST=1 RANCOR_CONTRAST=1` (Night sky) or `RANCOR_TEST=1 RANCOR_CONTRAST=light` (Desert).

## ARM builds

`tools/ghostty.sh arm64` compiles Ghostty's `libghostty-vt` for `aarch64` into `vendor/ghostty-vt-<version>-arm64`. The `arm` job in `.github/workflows/ci.yml` builds and tests natively on `windows-11-arm` and uploads `rancor-arm64`. `crates/core/src/release.rs` selects `rancor-arm64.exe` and `rancor-arm64.exe.sig` under `#[cfg(target_arch = "aarch64")]` (and `rancor.exe` / `rancor.exe.sig` on x64). `site/install.ps1` inspects `PROCESSOR_ARCHITECTURE` from the system environment key so the one-line installer picks the matching asset even under emulation.

## Help

`crates/core/src/help.txt` and `crates/core/src/help-pl.txt` are the single source of truth. `crates/core/build.rs` compresses and embeds both files into the binary; `crates/core/src/help.rs` loads and searches them, and its unit tests enforce matching section boundaries, topic counts, and `~ Page` references across both languages. `tools/help.js` generates `site/help.html` from `help.txt` and `site/help-intro.txt` when the site is published (`site/help.html` is not committed in git).

## Trying things

- `rancor --try` runs alongside the taskbar without seizing global hotkeys.
- `rancor --render <view> out.png [light] [pl] [scale=1.5] [wall=picture.jpg]` renders a view with mock data and no window: `bar`, `home`, `month`, `notes`, `jots`, `run`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`, `live-ask`, `live-room`…
- `rancor --render layers <folder> <view>…` exports layered assets (content without glass, standalone icons, and `layers.json` layout metadata). Views accept arguments such as `pill-volume:0.4` or `search:timer 10`. Website screenshots and the trailer are composited from these layers.
- `RANCOR_HOME` overrides the data directory, allowing parallel instances.
- `RANCOR_SCREEN=1` restricts Rancor to that 0-indexed monitor; `1,2` selects multiple. `RANCOR_TEST=1` disables focus/clipboard grabs, audio output, and camera activation (`RANCOR_CAMERA=<film>` feeds a substitute video).
- `cargo run -p rancor-platform --example probe -- <part>` dumps what the platform layer observes.

## Left out on purpose

- No bundled AI model, Rancor user account, or add-on store. Users bring their own model and share add-on files directly.
- No unprompted silent self-updates: a desktop shell should never restart out from under the user unasked.

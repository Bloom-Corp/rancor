#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// What only the pictures need is left over without them.
#![cfg_attr(not(feature = "pictures"), allow(dead_code))]
mod activity;
mod acts;
mod addons;
mod app;
mod basket;
mod begin;
mod big;
mod clean;
mod clips;
mod craft;
mod dim;
mod drop;
mod emoji;
mod files;
mod filming;
mod float;
mod friends;
mod guard;
mod hands;
mod icons;
mod input;
mod install;
mod intro;
mod jobs;
mod layout;
mod letters;
mod mcp;
mod mission;
mod more;
mod moving;
mod notes;
mod overlay;
mod phone;
mod pick;
mod profile;
#[cfg(feature = "pictures")]
mod render;
mod ring;
mod roll;
mod rules;
mod same;
mod saver;
mod screen;
mod search;
mod share;
mod sketch;
mod snap;
mod state;
mod surface;
mod take;
mod talker;
mod textbar;
mod theme;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use rancor_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "rancor [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --start       the same as nothing, but after signing in: with Shift held down it stays out
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --files [folder]   the files of this computer
  --preview file     look at a file without opening it
  --draw file        draw on a picture
  --board [file]     a page without edges to draw and plan on
  --app name [file]  one of the apps: store, photos, calendar, clock, calculator,
                     text, terminal, player, voice, camera, assistant
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --version";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if first == "--add-on" {
        // Before anything else: what runs here is not ours, and Windows lets it do next to nothing.
        return rancor_js::serve(std::io::BufReader::new(std::io::stdin()), std::io::stdout());
    }
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    rancor_core::i18n::set_polish(util::system_look().polish);
    // As Windows calls a screen saver: to show itself, in a small preview, or for its settings.
    match first.to_lowercase().as_str() {
        "/s" | "-s" => {
            // Nobody could read a message there.
            if let Err(e) = saver::run() {
                eprintln!("{e}");
            }
            return;
        }
        "/p" | "-p" => return,
        s if s.starts_with("/c") => return run(false, false),
        _ => {}
    }
    match first {
        "" if install::is_setup() => end(install::set_up()),
        "" | "--try" => run(first == "--try", false),
        "--start" => {
            if begin::may() {
                run(false, true)
            }
        }
        #[cfg(feature = "pictures")]
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--files" => end(files::start(files::What::Files, arg(1))),
        "--preview" => end(files::start(files::What::Preview, arg(1))),
        "--draw" => end(files::start(files::What::Draw, arg(1))),
        "--board" => end(files::start(files::What::Board, arg(1))),
        "--app" => end(files::start(files::What::App, &format!("{}\n{}", arg(1), arg(2)))),
        "--ask" => end(files::start(files::What::Ask, "")),
        "--desktop" => end(files::start(files::What::Desktop, "")),
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        taskbar::PLACE => taskbar::place(&args[1..]),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--mcp" => mcp::serve(arg(1)),
        "--t3" => mcp::t3(),
        "--screen" => end(screen::run(arg(1).parse().unwrap_or(0))),
        "--helper" => rancor_platform::helper::serve(arg(1), arg(2).parse().unwrap_or(0), arg(3)),
        rancor_platform::film::OPTION => std::process::exit(!rancor_platform::film::serve(&args[1..]) as i32),
        rancor_platform::remake::OPTION => std::process::exit(!rancor_platform::remake::serve(arg(1)) as i32),
        rancor_platform::cutout::OPTION => {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            std::process::exit(!rancor_platform::cutout::serve(arg(1), arg(2)) as i32)
        }
        "--restore" => rancor_platform::restore(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        // The stick for a new computer calls this at the first sign-in.
        "--moved-in" => end(install::move_in()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", rancor_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

/// `signed_in`: Windows has just started it, after the sign-in.
fn run(trial: bool, signed_in: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // On a new computer it may have been started already.
        if signed_in {
            return;
        }
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("RANCOR_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run {
        trial,
        signed_in: signed_in || trial && var("RANCOR_DAWN").is_some(),
        keys: var("RANCOR_KEYS").is_some(),
        hands_off: var("RANCOR_TEST").is_some(),
        pointer: var("RANCOR_TEST").is_some_and(|v| v == "pointer"),
        screens,
    };
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        if signed_in {
            rancor_platform::restore_rest();
        } else {
            rancor_platform::restore();
        }
        taskbar::stay(false);
        guard::start();
        rancor_platform::again::hear_first();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", rancor_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            rancor_platform::restore();
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            rancor_platform::restore();
            std::process::exit(guard::PANIC as i32);
        }
    }
}

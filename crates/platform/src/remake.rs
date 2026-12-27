//! Films and sounds made new: converted, cut, joined, cropped, turned, faster, smaller. The graphics card reads, scales
//! and writes the pictures; they never come into our memory, except for a GIF. All of it happens in a process of its own,
//! as with a film of the screen: whatever a strange file does to a decoder, it does not do it to the shell.
use crate::film::{device, pair};
use crate::image;
use crate::util::file_stem;
use rancor_core::media::{plan, seen, view, Facts, Kind, Order, Part, Plan, Stretch, RATE};
use std::cell::Cell;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::System::Variant::*;

/// The option of our program that does it.
pub const OPTION: &str = "--remake";
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const SEC: f64 = 1e7;

/// Why there is nothing new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Windows does not know this kind of film.
    Unknown,
    /// It cannot be made that small.
    Small,
    Stopped,
    Failed,
}
impl Why {
    fn word(self) -> &'static str {
        match self {
            Why::Unknown => "unknown",
            Why::Small => "small",
            Why::Stopped => "stopped",
            Why::Failed => "failed",
        }
    }
    fn of(s: &str) -> Why {
        [Why::Unknown, Why::Small, Why::Stopped].into_iter().find(|w| w.word() == s).unwrap_or(Why::Failed)
    }
}
impl From<Error> for Why {
    fn from(e: Error) -> Why {
        if std::env::var_os("RANCOR_TEST").is_some() {
            eprintln!("remake: {e}");
        }
        match e.code() {
            MF_E_UNSUPPORTED_BYTESTREAM_TYPE | MF_E_TOPO_CODEC_NOT_FOUND | MF_E_INVALIDMEDIATYPE | MF_E_UNSUPPORTED_FORMAT | MF_E_INVALID_FILE_FORMAT => Why::Unknown,
            _ => Why::Failed,
        }
    }
}

/// Do it and wait for it. `step` hears how far it is, 0 to 1, and answers whether it is to go on.
pub fn make(o: &Order, step: &dyn Fn(f32) -> bool) -> std::result::Result<(), Why> {
    match make_with(o, step, HARD) {
        // It fell over instead of saying why: once more without the help of the graphics driver.
        Err(None) => make_with(o, step, "soft").map_err(|w| w.unwrap_or(Why::Failed)),
        r => r.map_err(|w| w.unwrap_or(Why::Failed)),
    }
}
const HARD: &str = "hard";
/// Nothing for an answer: it did not live to give one.
fn make_with(o: &Order, step: &dyn Fn(f32) -> bool, how: &str) -> std::result::Result<(), Option<Why>> {
    let json = serde_json::to_string(o).map_err(|_| Some(Why::Failed))?;
    let mut child = std::env::current_exe()
        .and_then(|e| Command::new(e).args([OPTION, how]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn())
        .map_err(|_| Some(Why::Failed))?;
    let mut input = child.stdin.take();
    if let Some(i) = &mut input {
        let _ = writeln!(i, "{json}").and_then(|_| i.flush());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let out = child.stdout.take().unwrap();
    crate::util::thread("remake", move || {
        for l in BufReader::new(out).lines().map_while(|l| l.ok()) {
            if tx.send(l).is_err() {
                return;
            }
        }
    });
    let (mut said, mut now) = (String::new(), 0.0);
    loop {
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(l) => match l.parse::<f32>() {
                Ok(v) => now = v / 1000.0,
                Err(_) => said = l,
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        if input.is_some() && !step(now) {
            // The end of its input is the end of its work.
            input = None;
        }
    }
    let fine = child.wait().is_ok_and(|s| s.success());
    if fine && Path::new(&o.to).exists() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&o.to);
    Err(if input.is_none() { Some(Why::Stopped) } else { (!said.is_empty()).then(|| Why::of(&said)) })
}
/// The other side.
pub fn serve(how: &str) -> bool {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let Ok(o) = serde_json::from_str::<Order>(&line) else { return false };
    let stop = Arc::new(AtomicBool::new(false));
    let end = stop.clone();
    crate::util::thread("until", move || {
        let mut b = [0u8; 64];
        while std::io::stdin().read(&mut b).is_ok_and(|n| n > 0) {}
        end.store(true, Relaxed);
    });
    let hard = how == HARD;
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    let last = Cell::new(0);
    let tell = |v: f32| {
        let n = (v * 1000.0) as i32;
        if n != last.replace(n) {
            println!("{n}");
            let _ = std::io::stdout().flush();
        }
    };
    let r = with_mf(|| work(&o, &tell, &stop, hard));
    if let Err(w) = r {
        let _ = std::fs::remove_file(&o.to);
        println!("{}", w.word());
    }
    r.is_ok()
}
fn with_mf<T>(f: impl FnOnce() -> std::result::Result<T, Why>) -> std::result::Result<T, Why> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let r = f();
        let _ = MFShutdown();
        r
    }
}
/// What is known about it. Takes a moment, so not on the thread of the windows.
pub fn facts(path: &str) -> Option<Facts> {
    with_mf(|| Ok(Source::open(path, None, true, true)?.facts)).ok()
}

/// Works out how it is to be made, and does it, a second time if it came out too large.
fn work(o: &Order, tell: &dyn Fn(f32), stop: &AtomicBool, hard: bool) -> std::result::Result<(), Why> {
    let all: Vec<Facts> = o.parts.iter().map(|p| Source::open(&p.path, None, o.kind.pictures(), true).map(|s| s.facts)).collect::<Result<_>>()?;
    let speed = o.speed.clamp(0.25, 8.0);
    let mut parts = vec![];
    for (p, f) in o.parts.iter().zip(&all) {
        let until = if p.until > 0.0 { p.until.min(f.secs) } else { f.secs };
        if until - p.from > 0.02 {
            parts.push(Part { path: p.path.clone(), from: p.from.max(0.0), until });
        }
    }
    let long: f64 = parts.iter().map(|p| p.until - p.from).sum::<f64>() / speed as f64;
    let lead = match all.iter().find(|f| f.size.0 > 0) {
        Some(f) => *f,
        None if o.kind.pictures() => return Err(Why::Unknown),
        None => *all.first().ok_or(Why::Failed)?,
    };
    if parts.is_empty() {
        return Err(Why::Failed);
    }
    let lead = Facts { sound: all.iter().any(|f| f.sound), ..lead };
    let mut p = plan(o, &lead, long).ok_or(if !lead.sound && !o.kind.pictures() { Why::Unknown } else { Why::Small })?;
    let mut hard = hard;
    let mut tries = 0;
    loop {
        tries += 1;
        // Encoders of graphics cards fall over when there is too little to encode, and take the process along.
        hard &= p.size.0 >= 256 && p.size.1 >= 192;
        let job = Job { o, parts: &parts, plan: p, long, speed, tell, stop, hard };
        let r = if o.kind == Kind::Gif { job.gif() } else { job.film() };
        match r {
            Err(Why::Stopped) => return Err(Why::Stopped),
            // The encoder of the graphics card may have a bad day; the one of Windows is slower, but always there.
            Err(_) if hard && o.kind == Kind::Mp4 => {
                hard = false;
                continue;
            }
            Err(w) => return Err(w),
            Ok(()) => {}
        }
        let n = std::fs::metadata(&o.to).map_or(0, |m| m.len());
        if n == 0 {
            return Err(Why::Failed);
        }
        if o.below == 0 || n <= o.below {
            return Ok(());
        }
        if tries > 5 {
            return Err(Why::Small);
        }
        let over = o.below as f64 / n as f64 * 0.94;
        if o.kind == Kind::Gif {
            let k = over.sqrt();
            let side = |v: u32| ((v as f64 * k / 2.0) as u32 * 2).max(2);
            p.size = (side(p.size.0), side(p.size.1));
            if p.size.0.min(p.size.1) < 40 {
                return Err(Why::Small);
            }
        } else {
            let next = plan(&Order { below: (o.below as f64 * over.min(0.94f64.powi(tries))) as u64, ..o.clone() }, &lead, long).ok_or(Why::Small)?;
            p = Plan { video: next.video.min((p.video as f64 * over) as u32), ..next };
        }
        tell(0.0);
    }
}

/// How a film is stored, which is not always how it is seen.
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    /// The part of the stored picture that is meant to be seen.
    part: RECT,
    turn: u8,
    /// Dots that are wider than high.
    wide: f64,
    hd: bool,
}
struct Source {
    reader: IMFSourceReader,
    facts: Facts,
    look: Look,
    /// The sound needs work to have our rate: what comes in, and how much of it was used.
    rate: Option<Rate>,
}
impl Source {
    fn open(path: &str, man: Option<&IMFDXGIDeviceManager>, pictures: bool, sound: bool) -> Result<Source> {
        unsafe {
            let mut a = None;
            MFCreateAttributes(&mut a, 4)?;
            let a = a.unwrap();
            if let Some(m) = man {
                a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, m)?;
            }
            a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &a)?;
            reader.SetStreamSelection(ALL, false)?;
            let mut facts = Facts::default();
            if let Ok(v) = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) {
                facts.secs = PropVariantToUInt64(&v).unwrap_or(0) as f64 / SEC;
            }
            if facts.secs > 0.1 {
                facts.bits = (std::fs::metadata(path).map_or(0, |m| m.len()) as f64 * 8.0 / facts.secs).min(4e9) as u32;
            }
            let mut look = Look::default();
            // The picture on the cover of a song is not a film.
            let film = pictures && !matches!(rancor_core::listing::Kind::of(path, false), rancor_core::listing::Kind::Audio);
            if let Some(t) = film.then(|| reader.GetNativeMediaType(VIDEO, 0).ok()).flatten() {
                let two = |k: &GUID| t.GetUINT64(k).ok().map(|v| ((v >> 32) as u32, v as u32));
                let (w, h) = two(&MF_MT_FRAME_SIZE).unwrap_or_default();
                let mut area = MFVideoArea::default();
                let known = t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, std::slice::from_raw_parts_mut(&mut area as *mut _ as *mut u8, size_of::<MFVideoArea>()), None).is_ok();
                let (x, y) = (area.OffsetX.value as i32, area.OffsetY.value as i32);
                look.part = if known && area.Area.cx > 0 && area.Area.cy > 0 && x + area.Area.cx <= w as i32 && y + area.Area.cy <= h as i32 {
                    RECT { left: x, top: y, right: x + area.Area.cx, bottom: y + area.Area.cy }
                } else {
                    RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }
                };
                look.turn = (t.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) / 90 % 4) as u8;
                let dot = two(&MF_MT_PIXEL_ASPECT_RATIO).filter(|d| d.0 > 0 && d.1 > 0).unwrap_or((1, 1));
                look.wide = dot.0 as f64 / dot.1 as f64;
                look.hd = match t.GetUINT32(&MF_MT_YUV_MATRIX) {
                    Ok(m) => m == MFVideoTransferMatrix_BT709.0 as u32,
                    Err(_) => h > 576,
                };
                let (pw, ph) = ((look.part.right - look.part.left) as f64 * look.wide, (look.part.bottom - look.part.top) as f64);
                // It says how far it has to be turned back against the clock.
                facts.size = if look.turn % 2 == 1 { (ph as u32, pw as u32) } else { (pw as u32, ph as u32) };
                facts.fps = two(&MF_MT_FRAME_RATE).filter(|r| r.1 > 0).map_or(30.0, |r| r.0 as f32 / r.1 as f32);
                if man.is_some() {
                    reader.SetStreamSelection(VIDEO, true)?;
                    let want = MFCreateMediaType()?;
                    want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                    reader.SetCurrentMediaType(VIDEO, None, &want)?;
                }
            }
            let mut rate = None;
            if sound && reader.GetNativeMediaType(AUDIO, 0).is_ok() {
                reader.SetStreamSelection(AUDIO, true)?;
                let want = |hz: u32, ch: u32| -> Result<()> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
                    if hz > 0 {
                        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)?;
                        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, hz)?;
                        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, ch)?;
                        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, ch * 4)?;
                        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, hz * ch * 4)?;
                    }
                    reader.SetCurrentMediaType(AUDIO, None, &t)
                };
                facts.sound = want(RATE, 2).or_else(|_| want(0, 0)).is_ok();
                if facts.sound {
                    let t = reader.GetCurrentMediaType(AUDIO)?;
                    let (hz, ch) = (t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?);
                    rate = Some(Rate { hz, ch: ch.max(1) as usize, at: 0.0, last: [0.0; 2] });
                } else {
                    reader.SetStreamSelection(AUDIO, false)?;
                }
            }
            if facts.size.0 == 0 && !facts.sound {
                return Err(MF_E_UNSUPPORTED_FORMAT.into());
            }
            Ok(Source { reader, facts, look, rate })
        }
    }
    fn go(&self, secs: f64) -> Result<()> {
        if secs <= 0.0 {
            return Ok(());
        }
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((secs * SEC) as i64)) }
    }
    /// The next piece of it and its time in seconds, or nothing at the end.
    fn next(&self, what: u32) -> Result<Option<(f64, IMFSample)>> {
        loop {
            let (mut flags, mut at, mut s) = (0u32, 0i64, None);
            unsafe { self.reader.ReadSample(what, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s))? };
            if let Some(s) = s {
                return Ok(Some((at as f64 / SEC, s)));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
        }
    }
    /// The same for sound, as we want to have it.
    fn heard(&mut self) -> Result<Option<(f64, Vec<[f32; 2]>)>> {
        let Some((at, s)) = self.next(AUDIO)? else { return Ok(None) };
        let Some(r) = &mut self.rate else { return Ok(None) };
        unsafe {
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut n))?;
            let v = r.take(std::slice::from_raw_parts(p as *const f32, n as usize / 4));
            b.Unlock()?;
            Ok(Some((at, v)))
        }
    }
}
/// Sound of another rate, or of more or fewer channels.
struct Rate {
    hz: u32,
    ch: usize,
    at: f64,
    last: [f32; 2],
}
impl Rate {
    fn take(&mut self, v: &[f32]) -> Vec<[f32; 2]> {
        let two = |c: &[f32]| match c {
            [a] => [*a; 2],
            [a, b] => [*a, *b],
            // Left, right, middle, deep, behind: the middle belongs to both.
            [a, b, m, _, l, r, ..] => [(a + 0.7 * m + 0.5 * l) * 0.6, (b + 0.7 * m + 0.5 * r) * 0.6],
            c => [c[0], c[1]],
        };
        let all: Vec<[f32; 2]> = v.chunks_exact(self.ch).map(two).collect();
        if self.hz == RATE {
            return all;
        }
        let step = self.hz as f64 / RATE as f64;
        let mut out = Vec::with_capacity((all.len() as f64 / step) as usize + 1);
        while (self.at as usize) < all.len() {
            let i = self.at as usize;
            let k = (self.at - i as f64) as f32;
            let (a, b) = (if i == 0 { self.last } else { all[i - 1] }, all[i]);
            out.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
            self.at += step;
        }
        self.at -= all.len() as f64;
        self.last = *all.last().unwrap_or(&self.last);
        out
    }
}

/// The part of the graphics card that scales and turns pictures of a film.
struct Mill {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    video: ID3D11VideoDevice,
    run: ID3D11VideoContext,
    all: ID3D11VideoProcessorEnumerator,
    one: ID3D11VideoProcessor,
    /// For pictures that come from memory.
    up: std::cell::RefCell<Option<(ID3D11Texture2D, u32, u32)>>,
    out: (u32, u32),
    look: Look,
    /// What stays of what is seen, and how it is turned.
    crop: [f32; 4],
    turn: u8,
}
impl Mill {
    fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, s: &Source, o: &Order, out: (u32, u32), rgb: bool) -> Result<Mill> {
        unsafe {
            let (video, run): (ID3D11VideoDevice, ID3D11VideoContext) = (dev.cast()?, ctx.cast()?);
            let what = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                InputWidth: s.look.part.right as u32,
                InputHeight: s.look.part.bottom as u32,
                OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
                OutputWidth: out.0,
                OutputHeight: out.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
            };
            let all = video.CreateVideoProcessorEnumerator(&what)?;
            let one = video.CreateVideoProcessor(&all, 0)?;
            // Bits: 1 all values for red, green and blue are used otherwise, 2 the matrix, 4 the range of the film.
            let space = |hd: bool, rgb: bool| D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: if rgb { 0 } else { (hd as u32) << 2 | 1 << 4 } };
            run.VideoProcessorSetStreamColorSpace(&one, 0, &space(s.look.hd, false));
            run.VideoProcessorSetOutputColorSpace(&one, &space(true, rgb));
            run.VideoProcessorSetStreamFrameFormat(&one, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // What the driver finds beautiful is not what was filmed.
            run.VideoProcessorSetStreamAutoProcessingMode(&one, 0, false);
            let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { RGBA: D3D11_VIDEO_COLOR_RGBA { R: 0.0, G: 0.0, B: 0.0, A: 1.0 } } };
            run.VideoProcessorSetOutputBackgroundColor(&one, false, &black);
            let turn = (s.look.turn + o.turn) % 4;
            let quarters = [D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY, D3D11_VIDEO_PROCESSOR_ROTATION_90, D3D11_VIDEO_PROCESSOR_ROTATION_180, D3D11_VIDEO_PROCESSOR_ROTATION_270];
            run.VideoProcessorSetStreamRotation(&one, 0, turn != 0, quarters[turn as usize]);
            Ok(Mill { dev: dev.clone(), ctx: ctx.clone(), video, run, all, one, up: Default::default(), out, look: s.look, crop: o.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]), turn: o.turn % 4 })
        }
    }
    /// Which part of the stored picture that is, and where it goes. `v`: what is seen of what stays.
    fn places(&self, v: rancor_core::Rect) -> (RECT, RECT) {
        // Seen, before our own turning: undo that first.
        let back = |r: [f64; 4], turn: u8| match turn {
            1 => [r[1], 1.0 - r[0] - r[2], r[3], r[2]],
            2 => [1.0 - r[0] - r[2], 1.0 - r[1] - r[3], r[2], r[3]],
            3 => [1.0 - r[1] - r[3], r[0], r[3], r[2]],
            _ => r,
        };
        let v = back([v.x as f64, v.y as f64, v.w as f64, v.h as f64], self.turn);
        let c = self.crop.map(|v| v as f64);
        let r = back([c[0] + v[0] * c[2], c[1] + v[1] * c[3], c[2] * v[2], c[3] * v[3]], self.look.turn);
        let p = self.look.part;
        let (w, h) = ((p.right - p.left) as f64, (p.bottom - p.top) as f64);
        let from = RECT {
            left: p.left + (r[0] * w).round() as i32,
            top: p.top + (r[1] * h).round() as i32,
            right: (p.left + ((r[0] + r[2]) * w).round() as i32).min(p.right),
            bottom: (p.top + ((r[1] + r[3]) * h).round() as i32).min(p.bottom),
        };
        // As large as there is room, in the middle.
        let (mut a, mut b) = ((from.right - from.left) as f64 * self.look.wide, (from.bottom - from.top) as f64);
        if (self.look.turn + self.turn) % 2 == 1 {
            (a, b) = (b, a);
        }
        let k = (self.out.0 as f64 / a).min(self.out.1 as f64 / b);
        let fill = |v: f64, all: u32| if (v - all as f64).abs() < 6.0 { all as i32 } else { v as i32 / 2 * 2 };
        let (a, b) = (fill(a * k, self.out.0), fill(b * k, self.out.1));
        let (x, y) = ((self.out.0 as i32 - a) / 2, (self.out.1 as i32 - b) / 2);
        (from, RECT { left: x, top: y, right: x + a, bottom: y + b })
    }
    /// The picture in this sample, on the card.
    fn picture(&self, s: &IMFSample) -> Result<(ID3D11Texture2D, u32)> {
        unsafe {
            let b = s.GetBufferByIndex(0)?;
            if let Ok(d) = b.cast::<IMFDXGIBuffer>() {
                let mut p = std::ptr::null_mut();
                d.GetResource(&ID3D11Texture2D::IID, &mut p)?;
                return Ok((ID3D11Texture2D::from_raw(p), d.GetSubresourceIndex()?));
            }
            let b = s.ConvertToContiguousBuffer()?;
            let two: IMF2DBuffer = b.cast()?;
            let (mut p, mut row) = (std::ptr::null_mut(), 0);
            two.Lock2D(&mut p, &mut row)?;
            let n = b.GetCurrentLength()?;
            let h = n / row.unsigned_abs().max(1) * 2 / 3;
            let w = (row as u32).min(self.look.part.right as u32 + 1) / 2 * 2;
            let mut up = self.up.borrow_mut();
            if up.as_ref().is_none_or(|u| (u.1, u.2) != (w, h)) {
                let what = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BindFlags: D3D11_BIND_DECODER.0 as u32,
                    ..Default::default()
                };
                let mut t = None;
                self.dev.CreateTexture2D(&what, None, Some(&mut t))?;
                *up = t.map(|t| (t, w, h));
            }
            let t = up.as_ref().unwrap().0.clone();
            self.ctx.UpdateSubresource(&t, 0, None, p as *const _, row as u32, 0);
            two.Unlock2D()?;
            Ok((t, 0))
        }
    }
    fn draw(&self, s: &IMFSample, v: rancor_core::Rect, to: &ID3D11Texture2D, n: u32) -> Result<()> {
        unsafe {
            let (from, at) = self.picture(s)?;
            let way = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: at } },
            };
            let mut a = None;
            self.video.CreateVideoProcessorInputView(&from, &self.all, &way, Some(&mut a))?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            to.GetDesc(&mut d);
            let way = if d.ArraySize > 1 {
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: n, ArraySize: 1 } },
                }
            } else {
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
                }
            };
            let mut b = None;
            self.video.CreateVideoProcessorOutputView(to, &self.all, &way, Some(&mut b))?;
            let (src, dst) = self.places(v);
            self.run.VideoProcessorSetStreamSourceRect(&self.one, 0, true, Some(&src));
            self.run.VideoProcessorSetStreamDestRect(&self.one, 0, true, Some(&dst));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(a), ..Default::default() };
            let r = self.run.VideoProcessorBlt(&self.one, b.as_ref(), 0, &[std::ptr::read(&stream)]);
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            r
        }
    }
}

struct Job<'a> {
    o: &'a Order,
    parts: &'a [Part],
    plan: Plan,
    /// Seconds of the new one.
    long: f64,
    speed: f32,
    tell: &'a dyn Fn(f32),
    stop: &'a AtomicBool,
    /// The encoder of the graphics card may be used.
    hard: bool,
}
type Sure<T> = std::result::Result<T, Why>;

/// Where pictures and sound go.
struct Out {
    writer: IMFSinkWriter,
    frames: Option<IMFVideoSampleAllocatorEx>,
    video: u32,
    audio: Option<u32>,
    /// Samples written so far.
    heard: u64,
}
fn picture_kind(sub: &GUID, (w, h): (u32, u32), fps: f32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair((fps * 1000.0).round() as u32, 1000))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}
fn sound_kind(k: Kind, bits: u32) -> Result<IMFMediaType> {
    unsafe {
        let sub = match k {
            Kind::Mp3 => &MFAudioFormat_MP3,
            Kind::Flac => &MFAudioFormat_FLAC,
            Kind::Wav => &MFAudioFormat_PCM,
            _ => &MFAudioFormat_AAC,
        };
        if k == Kind::Wav {
            return pcm();
        }
        // Encoders take what is on their own list and nothing that only looks like it.
        let all = MFTranscodeGetAudioOutputAvailableTypes(sub, MFT_ENUM_FLAG_ALL.0 as u32, None)?;
        let mut best: Option<(u32, IMFMediaType)> = None;
        for i in 0..all.GetElementCount()? {
            let t: IMFMediaType = all.GetElement(i)?.cast()?;
            let n = |k: &GUID| t.GetUINT32(k).unwrap_or(0);
            let raw = k != Kind::Flac || n(&MF_MT_AUDIO_BITS_PER_SAMPLE) == 16;
            let plain = n(&MF_MT_AAC_PAYLOAD_TYPE) == 0 && (n(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION) == 0 || n(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION) == 0x29);
            if n(&MF_MT_AUDIO_SAMPLES_PER_SECOND) == RATE && n(&MF_MT_AUDIO_NUM_CHANNELS) == 2 && raw && plain {
                let off = (n(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND) * 8).abs_diff(bits);
                if best.as_ref().is_none_or(|b| off < b.0) {
                    best = Some((off, t));
                }
            }
        }
        best.map(|b| b.1).ok_or(MF_E_INVALIDMEDIATYPE.into())
    }
}
fn pcm() -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        Ok(t)
    }
}
impl Out {
    fn new(j: &Job, man: &IMFDXGIDeviceManager) -> Result<Out> {
        unsafe {
            let _ = std::fs::remove_file(&j.o.to);
            let mut a = None;
            MFCreateAttributes(&mut a, 4)?;
            let a = a.unwrap();
            let pictures = j.o.kind == Kind::Mp4;
            if pictures {
                a.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, man)?;
            }
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, j.hard as u32)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(&j.o.to), None, &a)?;
            let (mut video, mut frames) = (0, None);
            if pictures {
                let to = picture_kind(&MFVideoFormat_H264, j.plan.size, j.plan.fps)?;
                to.SetUINT32(&MF_MT_AVG_BITRATE, j.plan.video)?;
                to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                video = writer.AddStream(&to)?;
                let from = picture_kind(&MFVideoFormat_NV12, j.plan.size, j.plan.fps)?;
                writer.SetInputMediaType(video, &from, None)?;
                let mut p = std::ptr::null_mut();
                MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut p)?;
                let f = IMFVideoSampleAllocatorEx::from_raw(p);
                f.SetDirectXManager(man)?;
                let mut b = None;
                MFCreateAttributes(&mut b, 2)?;
                let b = b.unwrap();
                b.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32)?;
                b.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
                f.InitializeSampleAllocatorEx(4, 24, &b, &from)?;
                frames = Some(f);
            }
            let audio = if j.plan.audio > 0 {
                let n = writer.AddStream(&sound_kind(j.o.kind, j.plan.audio)?)?;
                writer.SetInputMediaType(n, &pcm()?, None)?;
                Some(n)
            } else {
                None
            };
            writer.BeginWriting()?;
            Ok(Out { writer, frames, video, audio, heard: 0 })
        }
    }
    fn picture(&self, m: &Mill, s: &IMFSample, v: rancor_core::Rect, at: f64, long: f64) -> Result<()> {
        unsafe {
            let f = self.frames.as_ref().unwrap();
            let mut tries = 0;
            let new = loop {
                match f.AllocateSample() {
                    Ok(s) => break s,
                    // The encoder still has all of them in its hands.
                    Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY && tries < 5000 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => return Err(e),
                }
            };
            let b = new.GetBufferByIndex(0)?;
            let d: IMFDXGIBuffer = b.cast()?;
            let mut p = std::ptr::null_mut();
            d.GetResource(&ID3D11Texture2D::IID, &mut p)?;
            m.draw(s, v, &ID3D11Texture2D::from_raw(p), d.GetSubresourceIndex()?)?;
            b.SetCurrentLength(m.out.0 * m.out.1 * 3 / 2)?;
            new.SetSampleTime((at * SEC) as i64)?;
            new.SetSampleDuration((long * SEC) as i64)?;
            self.writer.WriteSample(self.video, &new)
        }
    }
    fn sound(&mut self, v: &[[f32; 2]]) -> Result<()> {
        let Some(n) = self.audio.filter(|_| !v.is_empty()) else { return Ok(()) };
        unsafe {
            let bytes = v.len() as u32 * 4;
            let b = MFCreateMemoryBuffer(bytes)?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            let to = std::slice::from_raw_parts_mut(p as *mut [i16; 2], v.len());
            for (t, f) in to.iter_mut().zip(v) {
                *t = f.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
            b.Unlock()?;
            b.SetCurrentLength(bytes)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            let time = |n: u64| (n as i128 * 10_000_000 / RATE as i128) as i64;
            s.SetSampleTime(time(self.heard))?;
            self.heard += v.len() as u64;
            s.SetSampleDuration(time(v.len() as u64))?;
            self.writer.WriteSample(n, &s)
        }
    }
    /// Silence until there.
    fn quiet(&mut self, until: f64) -> Result<()> {
        if self.audio.is_none() {
            return Ok(());
        }
        let end = (until * RATE as f64).round() as u64;
        while self.heard < end {
            self.sound(&vec![[0.0; 2]; (end - self.heard).min(4800) as usize])?;
        }
        Ok(())
    }
}

impl Job<'_> {
    fn told(&self, at: f64) -> Sure<()> {
        if self.stop.load(Relaxed) {
            return Err(Why::Stopped);
        }
        (self.tell)((at / self.long.max(0.01)).clamp(0.0, 0.999) as f32);
        Ok(())
    }
    /// Every picture of a part in its place in time; `each` gets the picture, what is seen of it, and when.
    /// `other` is called in between, so that sound can keep up.
    fn pictures(&self, s: &Source, p: &Part, base: f64, each: &mut dyn FnMut(&IMFSample, rancor_core::Rect, f64) -> Sure<()>, other: &mut dyn FnMut(&Source, f64) -> Sure<()>) -> Sure<()> {
        let (speed, step) = (self.speed as f64, 1.0 / self.plan.fps as f64);
        let long = (p.until - p.from) / speed;
        // While something zooms there have to be pictures even where the film stands still.
        let steady = !self.o.zooms.is_empty() || self.o.kind == Kind::Gif;
        let mut held: Option<IMFSample> = None;
        let (mut n, mut last) = (0u64, -1.0f64);
        loop {
            let next = s.next(VIDEO)?;
            let t = next.as_ref().map_or(f64::MAX, |x| (x.0 - p.from) / speed);
            let end = t >= long;
            if steady {
                if let Some(h) = &held {
                    while (n as f64 * step) < t.min(long) - 1e-4 {
                        let at = n as f64 * step;
                        each(h, view(&self.o.zooms, p.from + at * speed), base + at)?;
                        n += 1;
                        other(s, base + at)?;
                    }
                }
            } else {
                // One that began before our beginning is what is seen there.
                if last < 0.0 && t > step * 0.5 {
                    if let Some(h) = &held {
                        each(h, view(&[], 0.0), base)?;
                        last = 0.0;
                    }
                }
                if !end && t >= 0.0 && (last < 0.0 || t - last > step * 0.75) {
                    each(&next.as_ref().unwrap().1, view(&[], 0.0), base + t)?;
                    last = t;
                    other(s, base + t)?;
                }
            }
            if end {
                return Ok(());
            }
            held = next.map(|x| x.1);
        }
    }
    fn film(&self) -> Sure<()> {
        let (dev, ctx) = device()?;
        let man = manager(&dev)?;
        let mut out = Out::new(self, &man)?;
        let mut base = 0.0;
        let step = 1.0 / self.plan.fps.max(1.0) as f64;
        for p in self.parts {
            let long = (p.until - p.from) / self.speed as f64;
            let pictures = self.o.kind == Kind::Mp4;
            // Sound has a reader of its own: neither has to wait for the other.
            let mut ear = if out.audio.is_some() { Source::open(&p.path, None, false, true).ok().filter(|s| s.facts.sound) } else { None };
            if let Some(e) = &ear {
                e.go(p.from)?;
            }
            let mut tune = Tune { stretch: Stretch::new(self.speed), at: 0, end: ((p.until - p.from) * RATE as f64).round() as i64, from: p.from, last: ((base + long) * RATE as f64).round() as u64 };
            if pictures {
                let s = Source::open(&p.path, Some(&man), true, false)?;
                if s.facts.size.0 > 0 {
                    s.go(p.from)?;
                    let m = Mill::new(&dev, &ctx, &s, self.o, self.plan.size, false)?;
                    let o = std::cell::RefCell::new(&mut out);
                    self.pictures(&s, p, base, &mut |s, v, at| Ok(o.borrow().picture(&m, s, v, at, step)?), &mut |_, at| {
                        self.told(at)?;
                        let mut o = o.borrow_mut();
                        while ear.is_some() && (o.heard as f64) < (at + 0.25) * RATE as f64 {
                            if !tune.more(ear.as_mut().unwrap(), &mut o)? {
                                ear = None;
                            }
                        }
                        Ok(())
                    })?;
                }
            }
            while let Some(e) = &mut ear {
                self.told(out.heard as f64 / RATE as f64)?;
                if !tune.more(e, &mut out)? {
                    break;
                }
            }
            base += long;
            out.quiet(base)?;
        }
        unsafe { out.writer.Finalize()? };
        Ok(())
    }
    fn gif(&self) -> Sure<()> {
        let (dev, ctx) = device()?;
        let man = manager(&dev)?;
        let (w, h) = self.plan.size;
        let eye = Eye::new(&dev, &ctx, (w, h))?;
        let mut gif = Gif::new(&self.o.to, w, h)?;
        let mut base = 0.0;
        for p in self.parts {
            let s = Source::open(&p.path, Some(&man), true, false)?;
            if s.facts.size.0 == 0 {
                continue;
            }
            s.go(p.from)?;
            let m = Mill::new(&dev, &ctx, &s, self.o, self.plan.size, true)?;
            self.pictures(&s, p, base, &mut |s, v, at| Ok(gif.picture(eye.see(&m, s, v)?, at)?), &mut |_, at| self.told(at))?;
            base += (p.until - p.from) / self.speed as f64;
        }
        Ok(gif.end(base)?)
    }
}
/// Pictures that come back from the card.
struct Eye {
    ctx: ID3D11DeviceContext,
    to: ID3D11Texture2D,
    back: ID3D11Texture2D,
    size: (u32, u32),
}
impl Eye {
    fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, size: (u32, u32)) -> Result<Eye> {
        let make = |usage, bind: i32, cpu: i32| -> Result<ID3D11Texture2D> {
            let what = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                BindFlags: bind as u32,
                CPUAccessFlags: cpu as u32,
                MiscFlags: 0,
            };
            let mut t = None;
            unsafe { dev.CreateTexture2D(&what, None, Some(&mut t))? };
            Ok(t.unwrap())
        };
        Ok(Eye { ctx: ctx.clone(), to: make(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0, 0)?, back: make(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0)?, size })
    }
    fn see(&self, m: &Mill, s: &IMFSample, v: rancor_core::Rect) -> Result<Vec<u8>> {
        m.draw(s, v, &self.to, 0)?;
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let mut px = Vec::with_capacity(w * h * 4);
        unsafe {
            self.ctx.CopyResource(&self.back, &self.to);
            let mut b = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.back, 0, D3D11_MAP_READ, 0, Some(&mut b))?;
            for y in 0..h {
                px.extend_from_slice(std::slice::from_raw_parts((b.pData as *const u8).add(y * b.RowPitch as usize), w * 4));
            }
            self.ctx.Unmap(&self.back, 0);
        }
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Ok(px)
    }
}
fn manager(dev: &ID3D11Device) -> Result<IMFDXGIDeviceManager> {
    unsafe {
        let (mut token, mut man) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut man)?;
        let man = man.unwrap();
        man.ResetDevice(dev, token)?;
        Ok(man)
    }
}
/// The sound of a part, on its way out.
struct Tune {
    stretch: Stretch,
    /// So much of the part has come in, and so long it is.
    at: i64,
    end: i64,
    from: f64,
    /// No more than this many samples of the whole new one when the part is over.
    last: u64,
}
impl Tune {
    /// `false`: that was all.
    fn more(&mut self, s: &mut Source, out: &mut Out) -> Sure<bool> {
        let next = s.heard()?;
        let over = next.is_none();
        let mut v = vec![];
        if let Some((t, piece)) = next {
            let at = ((t - self.from) * RATE as f64).round() as i64;
            // Clocks in files are not exact. A little off is not a gap.
            let gap = at - self.at;
            if gap > RATE as i64 / 25 {
                v.resize(gap.min(self.end - self.at).max(0) as usize, [0.0; 2]);
            }
            let skip = if gap < -(RATE as i64 / 25) || self.at == 0 { (-gap).clamp(0, piece.len() as i64) as usize } else { 0 };
            v.extend_from_slice(&piece[skip..]);
        }
        v.truncate((self.end - self.at).max(0) as usize);
        self.at += v.len() as i64;
        let end = over || self.at >= self.end;
        let mut ready = self.stretch.take(&v, end);
        ready.truncate(self.last.saturating_sub(out.heard) as usize);
        out.sound(&ready)?;
        Ok(!end)
    }
}

/// Pictures that move, for places that know nothing else.
struct Gif {
    wic: IWICImagingFactory,
    enc: IWICBitmapEncoder,
    size: (u32, u32),
    /// The last picture and when it came; it is written when the next one is there.
    last: Option<(Vec<u8>, f64)>,
    /// What was written before it, of which only the difference goes in.
    under: Option<Vec<u8>>,
    /// Hundredths of a second that were given out.
    given: u32,
}
impl Gif {
    fn new(path: &str, w: u32, h: u32) -> Result<Gif> {
        unsafe {
            let _ = std::fs::remove_file(path);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let s = wic.CreateStream()?;
            s.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null())?;
            enc.Initialize(&s, WICBitmapEncoderNoCache)?;
            // For ever and ever.
            let q = enc.GetMetadataQueryWriter()?;
            set(&q, w!("/appext/Application"), &blob(b"NETSCAPE2.0"))?;
            set(&q, w!("/appext/Data"), &blob(&[3, 1, 0, 0, 0]))?;
            let short = |v: u32| PROPVARIANT::from(v as u16);
            set(&q, w!("/logscrdesc/Width"), &short(w))?;
            set(&q, w!("/logscrdesc/Height"), &short(h))?;
            Ok(Gif { wic, enc, size: (w, h), last: None, under: None, given: 0 })
        }
    }
    fn picture(&mut self, px: Vec<u8>, at: f64) -> Result<()> {
        if self.last.as_ref().is_some_and(|l| same(&l.0, &px)) {
            return Ok(());
        }
        if let Some(l) = self.last.replace((px, at)) {
            self.write(l.0, at)?;
        }
        Ok(())
    }
    fn end(mut self, at: f64) -> Result<()> {
        if let Some(l) = self.last.take() {
            self.write(l.0, at)?;
        }
        unsafe { self.enc.Commit() }
    }
    fn write(&mut self, px: Vec<u8>, until: f64) -> Result<()> {
        let (w, h) = self.size;
        let mut px = px;
        let end = (until * 100.0).round() as u32;
        let long = end.saturating_sub(self.given).max(2);
        self.given += long;
        // Only the part that has changed.
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
        if let Some(u) = &self.under {
            (x0, y0, x1, y1) = (w, h, 0, 0);
            for (i, (a, b)) in px.as_chunks::<4>().0.iter().zip(u.as_chunks::<4>().0).enumerate() {
                if near(a, b) {
                    continue;
                }
                let (x, y) = (i as u32 % w, i as u32 / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
            if x1 <= x0 {
                (x0, y0, x1, y1) = (0, 0, 1, 1);
            }
            // What stays the same stays exactly the same, so that nothing flickers.
            for (a, b) in px.as_chunks_mut::<4>().0.iter_mut().zip(u.as_chunks::<4>().0) {
                if near(a, b) {
                    *a = *b;
                }
            }
        }
        unsafe {
            // A fixed pattern hides that there are only so many colours, and stays still where the picture does.
            const WAVE: [i32; 16] = [-8, 0, -6, 2, 4, -4, 6, -2, -5, 3, -7, 1, 7, -1, 5, -3];
            let mut dots = px.clone();
            for (i, p) in dots.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let by = WAVE[i % w as usize % 4 + i / w as usize % 4 * 4];
                p[..3].iter_mut().for_each(|v| *v = (*v as i32 + by).clamp(0, 255) as u8);
            }
            let all = self.wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, &dots)?;
            let part = self.wic.CreateBitmapClipper()?;
            part.Initialize(&all, &WICRect { X: x0 as i32, Y: y0 as i32, Width: (x1 - x0) as i32, Height: (y1 - y0) as i32 })?;
            let colours = self.wic.CreatePalette()?;
            colours.InitializeFromBitmap(&part, 256, false)?;
            let c = self.wic.CreateFormatConverter()?;
            c.Initialize(&part, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeNone, &colours, 0.0, WICBitmapPaletteTypeCustom)?;
            let mut f = None;
            self.enc.CreateNewFrame(&mut f, std::ptr::null_mut())?;
            let f = f.unwrap();
            f.Initialize(None)?;
            f.SetSize(x1 - x0, y1 - y0)?;
            f.SetPalette(&colours)?;
            let mut kind = GUID_WICPixelFormat8bppIndexed;
            f.SetPixelFormat(&mut kind)?;
            let q = f.GetMetadataQueryWriter()?;
            set(&q, w!("/grctlext/Delay"), &PROPVARIANT::from(long.min(60_000) as u16))?;
            set(&q, w!("/grctlext/Disposal"), &PROPVARIANT::from(1u8))?;
            set(&q, w!("/imgdesc/Left"), &PROPVARIANT::from(x0 as u16))?;
            set(&q, w!("/imgdesc/Top"), &PROPVARIANT::from(y0 as u16))?;
            f.WriteSource(&c, std::ptr::null())?;
            f.Commit()?;
        }
        self.under = Some(px);
        Ok(())
    }
}
fn near(a: &[u8; 4], b: &[u8; 4]) -> bool {
    (0..3).all(|i| a[i].abs_diff(b[i]) < 7)
}
fn same(a: &[u8], b: &[u8]) -> bool {
    a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).all(|(a, b)| near(a, b))
}
fn set(q: &IWICMetadataQueryWriter, name: PCWSTR, v: &PROPVARIANT) -> Result<()> {
    unsafe { q.SetMetadataByName(name, v) }
}
/// Bytes as WIC wants to be given them.
fn blob(b: &'static [u8]) -> PROPVARIANT {
    let mut v = PROPVARIANT::default();
    unsafe {
        let p = CoTaskMemAlloc(b.len()) as *mut u8;
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        let i = &mut v.Anonymous.Anonymous;
        i.vt = VARENUM(VT_VECTOR.0 | VT_UI1.0);
        i.Anonymous.caub = CAUB { cElems: b.len() as u32, pElems: p };
    }
    v
}

/// What the new one is called: beside the old one, with a name that is free.
pub fn beside(path: &str, kind: Kind) -> String {
    let old = Path::new(path);
    let dir = old.parent().unwrap_or(old);
    dir.join(rancor_core::listing::free_name(&file_stem(path), kind.ext(), |n| dir.join(n).exists())).to_string_lossy().into_owned()
}
/// A picture of the film at that moment, as it is seen.
pub fn still(path: &str, at: f64, most: u32) -> Option<image::Pixels> {
    with_mf(|| {
        let (dev, ctx) = device()?;
        let man = manager(&dev)?;
        let s = Source::open(path, Some(&man), true, false)?;
        if s.facts.size.0 == 0 {
            return Err(Why::Unknown);
        }
        s.go(at)?;
        let (w, h) = seen(s.facts.size, None, 0);
        let k = (most as f64 / w.max(h)).min(1.0);
        let size = ((w * k).max(2.0) as u32, (h * k).max(2.0) as u32);
        let m = Mill::new(&dev, &ctx, &s, &Order::default(), size, true)?;
        let mut last = None;
        while let Some((t, f)) = s.next(VIDEO)? {
            let past = t > at;
            if last.is_none() || !past {
                last = Some(f);
            }
            if past {
                break;
            }
        }
        let f = last.ok_or(Why::Failed)?;
        Ok(image::Pixels { w: size.0, h: size.1, bgra: Eye::new(&dev, &ctx, size)?.see(&m, &f, view(&[], 0.0))? })
    })
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 320;
    const H: usize = 240;

    fn at(name: &str) -> String {
        std::env::temp_dir().join(format!("rancor-remake-{}-{name}", std::process::id())).to_string_lossy().into_owned()
    }
    /// Three seconds, in the upper left corner light, in the others darker one after the other. For the first tenth of each
    /// second a bar in the middle is white and it beeps.
    fn sample(path: &str) -> Sure<()> {
        unsafe {
            let w = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None)?;
            let to = picture_kind(&MFVideoFormat_H264, (W as u32, H as u32), 30.0)?;
            to.SetUINT32(&MF_MT_AVG_BITRATE, 2_000_000)?;
            let v = w.AddStream(&to)?;
            w.SetInputMediaType(v, &picture_kind(&MFVideoFormat_NV12, (W as u32, H as u32), 30.0)?, None)?;
            let a = w.AddStream(&sound_kind(Kind::M4a, 160_000)?)?;
            w.SetInputMediaType(a, &pcm()?, None)?;
            w.BeginWriting()?;
            for n in 0..90usize {
                let on = n % 30 < 3;
                let mut px = vec![128u8; W * H * 3 / 2];
                for y in 0..H {
                    for x in 0..W {
                        let corner = [[190, 140], [90, 40]][y * 2 / H][x * 2 / W];
                        let bar = x.abs_diff(W / 2) < 30 && y.abs_diff(H / 2) < 40;
                        px[y * W + x] = if bar {
                            if on {
                                235
                            } else {
                                16
                            }
                        } else {
                            corner
                        };
                    }
                }
                let b = MFCreateMemoryBuffer(px.len() as u32)?;
                let mut p = std::ptr::null_mut();
                b.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(px.as_ptr(), p, px.len());
                b.Unlock()?;
                b.SetCurrentLength(px.len() as u32)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&b)?;
                s.SetSampleTime(n as i64 * 10_000_000 / 30)?;
                s.SetSampleDuration(10_000_000 / 30)?;
                w.WriteSample(v, &s)?;
                let sound: Vec<[i16; 2]> = (0..1600).map(|i| [if on { ((i as f32 * 0.13).sin() * 16000.0) as i16 } else { 0 }; 2]).collect();
                let b = MFCreateMemoryBuffer(6400)?;
                b.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(sound.as_ptr() as *const u8, p, 6400);
                b.Unlock()?;
                b.SetCurrentLength(6400)?;
                let s = MFCreateSample()?;
                s.AddBuffer(&b)?;
                s.SetSampleTime(n as i64 * 10_000_000 / 30)?;
                s.SetSampleDuration(10_000_000 / 30)?;
                w.WriteSample(a, &s)?;
            }
            w.Finalize()?;
            Ok(())
        }
    }
    struct Seen {
        facts: Facts,
        /// When the bar becomes white, and when a beep begins.
        flash: Vec<f64>,
        beep: Vec<f64>,
        /// How light the corners are in the first picture: upper left, upper right, lower left, lower right.
        corners: [u8; 4],
        pictures: usize,
    }
    fn watch(path: &str) -> Sure<Seen> {
        let (dev, ctx) = device()?;
        let man = manager(&dev)?;
        let mut out = Seen { facts: Facts::default(), flash: vec![], beep: vec![], corners: [0; 4], pictures: 0 };
        let film = Source::open(path, Some(&man), true, false);
        if let Ok(s) = film.as_ref().map_err(|_| ()).and_then(|s| if s.facts.size.0 > 0 { Ok(s) } else { Err(()) }) {
            out.facts = s.facts;
            let (w, h) = (s.facts.size.0 & !1, s.facts.size.1 & !1);
            let (m, eye) = (Mill::new(&dev, &ctx, s, &Order::default(), (w, h), true)?, Eye::new(&dev, &ctx, (w, h))?);
            let mut was = false;
            while let Some((t, f)) = s.next(VIDEO)? {
                let px = eye.see(&m, &f, view(&[], 0.0))?;
                let light = |x: u32, y: u32| px[((y * w + x) * 4 + 1) as usize];
                if out.pictures == 0 {
                    out.corners = [light(w / 10, h / 10), light(w * 9 / 10, h / 10), light(w / 10, h * 9 / 10), light(w * 9 / 10, h * 9 / 10)];
                }
                let on = light(w / 2, h / 2) > 128;
                if on && !was {
                    out.flash.push(t);
                }
                was = on;
                out.pictures += 1;
            }
        }
        if let Ok(mut s) = Source::open(path, None, false, true) {
            let (f, mut n) = (s.facts, 0u64);
            out.facts = Facts { sound: f.sound, secs: f.secs.max(out.facts.secs), ..out.facts };
            let mut loud = -1.0;
            while let Some((_, v)) = s.heard()? {
                for p in v {
                    let t = n as f64 / RATE as f64;
                    if p[0].abs() > 0.1 {
                        if t - loud > 0.1 || loud < 0.0 {
                            out.beep.push(t);
                        }
                        loud = t;
                    }
                    n += 1;
                }
            }
        }
        Ok(out)
    }
    fn close(a: &[f64], b: &[f64], by: f64) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < by)
    }
    #[test]
    fn everything_that_can_become_of_a_film() {
        let film = at("film.mp4");
        let turned = at("turned.mp4");
        let r = with_mf(|| {
            sample(&film)?;
            // A phone that was held upright notes it here and leaves the pictures as they are.
            let mut b = std::fs::read(&film).map_err(|_| Why::Failed)?;
            let i = b.windows(4).position(|w| w == b"tkhd").unwrap() + 4;
            let m = i + if b[i] == 1 { 52 } else { 40 };
            for (n, v) in [0u32, 0x10000, 0, 0xffff_0000, 0, 0, (H as u32) << 16, 0, 0x4000_0000].into_iter().enumerate() {
                b[m + n * 4..m + n * 4 + 4].copy_from_slice(&v.to_be_bytes());
            }
            std::fs::write(&turned, b).map_err(|_| Why::Failed)?;
            watch(&film)
        });
        // On a computer without a graphics card there is nobody to do it.
        let Ok(was) = r else { return eprintln!("no film: {:?}", r.err()) };
        assert_eq!((was.facts.size, was.pictures), ((320, 240), 90));
        assert!(close(&was.flash, &[0.0, 1.0, 2.0], 0.02) && close(&was.beep, &[0.0, 1.0, 2.0], 0.06), "{:?} {:?}", was.flash, was.beep);
        let c = was.corners;
        assert!(c[0] > c[1] && c[1] > c[2] && c[2] > c[3], "{c:?}");

        let go = AtomicBool::new(false);
        let one = |name: &str, o: Order| {
            let to = at(name);
            let o = Order { to: to.clone(), parts: if o.parts.is_empty() { vec![Part::whole(&film)] } else { o.parts.clone() }, ..o };
            let r = with_mf(|| {
                work(&o, &|_| (), &go, true)?;
                watch(&to)
            });
            let n = std::fs::metadata(&to).map_or(0, |m| m.len());
            if let Ok(d) = std::env::var("RANCOR_FILM") {
                let _ = std::fs::copy(&to, Path::new(&d).join(name));
            }
            let _ = std::fs::remove_file(&to);
            (r.unwrap_or_else(|e| panic!("{name}: {e:?}")), n)
        };
        std::thread::scope(|s| {
            let alike = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 14);
            let one = &one;
            let part = |path: &str, from, until| Part { path: path.into(), from, until };
            let (film, turned) = (&film, &turned);
            s.spawn(move || {
                let (v, _) = one("again.mp4", Order::default());
                assert_eq!(v.facts.size, (320, 240));
                assert!(alike(v.corners, c), "the colours have changed: {:?} {c:?}", v.corners);
                assert!(close(&v.flash, &[0.0, 1.0, 2.0], 0.04) && close(&v.beep, &[0.0, 1.0, 2.0], 0.06), "{:?} {:?}", v.flash, v.beep);
            });
            s.spawn(move || {
                let (v, _) = one("cut.mp4", Order { parts: vec![part(film, 0.5, 2.5), part(film, 1.9, 3.0)], ..Default::default() });
                assert!((v.facts.secs - 3.1).abs() < 0.15, "{:?}", v.facts);
                assert!(close(&v.flash, &[0.5, 1.5, 2.1], 0.05) && close(&v.beep, &[0.5, 1.5, 2.1], 0.07), "{:?} {:?}", v.flash, v.beep);
            });
            s.spawn(move || {
                let (v, _) = one("fast.mp4", Order { speed: 2.0, ..Default::default() });
                assert!(close(&v.flash, &[0.0, 0.5, 1.0], 0.05) && close(&v.beep, &[0.0, 0.5, 1.0], 0.08), "{:?} {:?}", v.flash, v.beep);
            });
            s.spawn(move || {
                let (v, _) = one("upright.mp4", Order { parts: vec![part(turned, 0.0, 0.5)], ..Default::default() });
                assert_eq!(v.facts.size, (240, 320));
                assert!(alike(v.corners, [c[2], c[0], c[3], c[1]]), "{:?} {c:?}", v.corners);
                let (v, _) = one("turned.mp4", Order { parts: vec![part(film, 0.0, 0.5)], turn: 3, crop: Some([0.0, 0.0, 1.0, 0.5]), mute: true, ..Default::default() });
                assert_eq!((v.facts.size, v.facts.sound), ((120, 320), false));
                assert!(alike(v.corners, [c[1], c[1], c[0], c[0]]), "{:?} {c:?}", v.corners);
            });
            s.spawn(move || {
                let (v, n) = one("small.mp4", Order { below: 90_000, ..Default::default() });
                assert!(n <= 90_000 && v.pictures > 20 && v.beep.len() == 3, "{n}");
                let (v, n) = one("moves.gif", Order { kind: Kind::Gif, ..Default::default() });
                assert!(n > 1000 && v.facts.size == (320, 240) || v.pictures == 0, "{n}");
            });
            s.spawn(move || {
                for k in [Kind::M4a, Kind::Mp3, Kind::Wav, Kind::Flac] {
                    let (v, n) = one(&format!("sound.{}", k.ext()), Order { kind: k, parts: vec![part(film, 0.9, 0.0)], ..Default::default() });
                    assert!(n > 10_000 && close(&v.beep, &[0.1, 1.1], 0.08), "{k:?} {:?} {n}", v.beep);
                }
            });
            s.spawn(move || {
                let z = rancor_core::media::Zoom { from: -9.0, until: 9.0, x: 0.0, y: 0.0, by: 4.0 };
                let (v, _) = one("near.mp4", Order { zooms: vec![z], ..Default::default() });
                assert!(alike(v.corners, [c[0]; 4]), "{:?}", v.corners);
            });
        });
        let o = Order { parts: vec![Part::whole(&film)], to: at("no.mp4"), below: 25_000, ..Default::default() };
        assert_eq!(with_mf(|| work(&o, &|_| (), &go, true)), Err(Why::Small));
        go.store(true, Relaxed);
        assert_eq!(with_mf(|| work(&Order { below: 0, ..o }, &|_| (), &go, true)), Err(Why::Stopped));
        let p = still(&film, 1.02, 160).unwrap();
        assert_eq!((p.w, p.h), (160, 120));
        assert!(p.bgra[(60 * 160 + 80) * 4] > 200);
        for f in [film, turned] {
            let _ = std::fs::remove_file(f);
        }
    }
}

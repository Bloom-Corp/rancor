//! A film of the screen, a part of it or one window, with what is heard. The pictures stay on the graphics card all the way
//! into the encoder; a thread of its own hands them over.
use crate::util::hwnd;
use rancor_core::film::{bits, even, frame, Row, Tape, PICTURES, RATE};
use rancor_core::{rect, Rect};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What is to be seen in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    /// A part of a screen, in its pixels.
    Screen(isize, Rect),
    Window(isize),
}
#[derive(Clone, Debug)]
pub struct Order {
    pub of: Of,
    pub path: String,
    /// What the computer plays, and what the microphone hears.
    pub sound: bool,
    pub mic: bool,
    pub pointer: bool,
    /// Note where is clicked, beside the film.
    pub clicks: bool,
}

/// The option of our program that makes a film. That happens in a process of its own: the encoder is a part of the
/// graphics driver, and whatever goes wrong in there must not take the shell along. Its memory is gone with it, too.
pub const OPTION: &str = "--film";

/// It goes on for as long as this lives. The file is complete a moment later, even if we are gone by then.
pub struct Film(Option<ChildStdin>);
impl Drop for Film {
    fn drop(&mut self) {
        // It takes the end of its input for the end of the film.
        drop(self.0.take());
    }
}
/// Begin. `began` is called with the first picture, which takes a moment. `done` hears how it ended, once the file is
/// complete; without an error there is a film.
pub fn start(o: Order, began: impl FnOnce() + Send + 'static, done: impl FnOnce(std::result::Result<(), String>) + Send + 'static) -> Film {
    let made = std::env::current_exe().and_then(|e| {
        let mut c = Command::new(e);
        c.arg(OPTION).args(o.words()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()
    });
    let mut child = match made {
        Ok(c) => c,
        Err(e) => {
            done(Err(e.to_string()));
            return Film(None);
        }
    };
    let film = Film(child.stdin.take());
    crate::util::thread("film", move || {
        let mut began = Some(began);
        let mut said = String::new();
        for l in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
            if l == BEGUN {
                if let Some(f) = began.take() {
                    f();
                }
            } else {
                said = l;
            }
        }
        let fine = child.wait().is_ok_and(|s| s.success());
        if !fine {
            // Half a film cannot be played.
            let _ = std::fs::remove_file(&o.path);
        }
        done(if fine { Ok(()) } else { Err(said) });
    });
    film
}
const BEGUN: &str = "begun";
impl Order {
    fn words(&self) -> Vec<String> {
        let (kind, id, r) = match self.of {
            Of::Screen(m, r) => ("screen", m, r),
            Of::Window(h) => ("window", h, Rect::default()),
        };
        let on = |b: bool| (b as u8).to_string();
        vec![kind.into(), id.to_string(), r.x.to_string(), r.y.to_string(), r.w.to_string(), r.h.to_string(), on(self.sound), on(self.mic), on(self.pointer), on(self.clicks), self.path.clone()]
    }
    fn of(words: &[String]) -> Option<Order> {
        let n = |i: usize| words.get(i)?.parse::<f32>().ok();
        let id = words.get(1)?.parse().ok()?;
        let of = match words.first()?.as_str() {
            "screen" => Of::Screen(id, rect(n(2)?, n(3)?, n(4)?, n(5)?)),
            "window" => Of::Window(id),
            _ => return None,
        };
        Some(Order { of, sound: n(6)? > 0.0, mic: n(7)? > 0.0, pointer: n(8)? > 0.0, clicks: n(9)? > 0.0, path: words.get(10)?.clone() })
    }
}
/// The last moments of a screen, kept in the memory of a process of their own for as long as this lives, and never on the
/// disk unless somebody asks for them.
pub struct Replay(Option<ChildStdin>);
pub enum Kept {
    Saved(String),
    Failed(String),
    /// It has ended, by itself or because it was dropped.
    Over,
}
impl Replay {
    /// Begin to keep them. `tell` hears what becomes of them.
    pub fn new(screen: isize, sound: bool, tell: impl Fn(Kept) + Send + 'static) -> Replay {
        let o = Order { of: Of::Screen(screen, rect(0.0, 0.0, 1e5, 1e5)), path: MEMORY.into(), sound, mic: false, pointer: true, clicks: false };
        let made = std::env::current_exe().and_then(|e| {
            let mut c = Command::new(e);
            c.arg(OPTION).args(o.words()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()
        });
        let Ok(mut child) = made else {
            tell(Kept::Over);
            return Replay(None);
        };
        let r = Replay(child.stdin.take());
        crate::util::thread("replay", move || {
            for l in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
                match l.split_once(' ') {
                    Some(("saved", p)) => tell(Kept::Saved(p.into())),
                    Some(("failed", why)) => tell(Kept::Failed(why.into())),
                    _ => {}
                }
            }
            let _ = child.wait();
            tell(Kept::Over);
        });
        r
    }
    /// Write down what there is. The keeping goes on.
    pub fn save(&mut self, path: &str) -> bool {
        self.0.as_mut().is_some_and(|i| writeln!(i, "{path}").and_then(|_| i.flush()).is_ok())
    }
}
/// The place of a film that stays in memory.
const MEMORY: &str = ":memory:";

/// The other side: make the film these words ask for, until the input ends. `false`: there is none.
pub fn serve(words: &[String]) -> bool {
    let Some(o) = Order::of(words) else { return false };
    let stop = Arc::new(AtomicBool::new(false));
    let end = stop.clone();
    let tape = (o.path == MEMORY).then(|| Arc::new(Mutex::new(Tape::default())));
    let keep = tape.clone();
    crate::util::thread("until", move || {
        for l in std::io::stdin().lines().map_while(|l| l.ok()) {
            let Some(t) = &keep else { continue };
            let t = t.lock().unwrap().clone();
            match develop(&t, &l) {
                Ok(()) => println!("saved {l}"),
                Err(e) => {
                    let _ = std::fs::remove_file(&l);
                    println!("failed {}", e.message().lines().next().unwrap_or_default());
                }
            }
            let _ = std::io::stdout().flush();
        }
        end.store(true, Relaxed);
    });
    // Pictures should not have to wait for whoever is busy.
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
    let r = record(&o, tape, &stop, || {
        println!("{BEGUN}");
        let _ = std::io::stdout().flush();
    });
    if let Err(e) = &r {
        println!("{}", e.message().lines().next().unwrap_or_default());
    }
    r.is_ok()
}
fn record(o: &Order, tape: Option<Arc<Mutex<Tape>>>, stop: &AtomicBool, began: impl FnOnce()) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let r = make(o, tape, stop, began);
        let _ = MFShutdown();
        r
    }
}

/// The time in units of 100 ns, on the clock that pictures and sound are stamped with.
pub(crate) fn clock() -> i64 {
    let (mut t, mut f) = (0, 0);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * 10_000_000 / f.max(1) as i128) as i64
}

pub(crate) fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    unsafe {
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        let make = |kind, flags| {
            let (mut d, mut c) = (None, None);
            D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
            Ok::<_, Error>((d.unwrap(), c.unwrap()))
        };
        let (d, c) = make(D3D_DRIVER_TYPE_HARDWARE, flags).or_else(|_| make(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT))?;
        // The encoder uses it from threads of its own.
        let _ = c.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        Ok((d, c))
    }
}

pub(crate) fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// Hears every picture once it is encoded.
#[implement(IMFSampleGrabberSinkCallback)]
struct Keeper(Arc<Mutex<Tape>>);
#[allow(non_snake_case)]
impl IMFSampleGrabberSinkCallback_Impl for Keeper_Impl {
    fn OnSetPresentationClock(&self, _: Ref<IMFPresentationClock>) -> Result<()> {
        Ok(())
    }
    fn OnProcessSample(&self, _: *const GUID, _: u32, at: i64, _: i64, p: *const u8, n: u32) -> Result<()> {
        if !p.is_null() {
            let v = unsafe { std::slice::from_raw_parts(p, n as usize) };
            self.0.lock().unwrap().picture(at, v);
        }
        Ok(())
    }
    fn OnShutdown(&self) -> Result<()> {
        Ok(())
    }
}
#[allow(non_snake_case)]
impl IMFClockStateSink_Impl for Keeper_Impl {
    fn OnClockStart(&self, _: i64, _: i64) -> Result<()> {
        Ok(())
    }
    fn OnClockStop(&self, _: i64) -> Result<()> {
        Ok(())
    }
    fn OnClockPause(&self, _: i64) -> Result<()> {
        Ok(())
    }
    fn OnClockRestart(&self, _: i64) -> Result<()> {
        Ok(())
    }
    fn OnClockSetRate(&self, _: i64, _: f32) -> Result<()> {
        Ok(())
    }
}
/// Pictures of this size, encoded or not.
fn film_type(sub: &GUID, w: u32, h: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(PICTURES, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        if *sub == MFVideoFormat_H264 {
            t.SetUINT32(&MF_MT_AVG_BITRATE, bits(w, h))?;
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        } else {
            // Without this everything dark comes out black.
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0 as u32)?;
        }
        Ok(t)
    }
}
fn sound_type(sub: &GUID, bytes: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
        Ok(t)
    }
}
/// A place for sound in a film.
pub(crate) fn add_sound(out: &IMFSinkWriter) -> Result<u32> {
    unsafe {
        let n = out.AddStream(&sound_type(&MFAudioFormat_AAC, 24_000)?)?;
        let from = sound_type(&MFAudioFormat_PCM, RATE as u32 * 4)?;
        from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        out.SetInputMediaType(n, &from, None)?;
        Ok(n)
    }
}
fn sample(v: &[u8]) -> Result<IMFSample> {
    unsafe {
        let b = MFCreateMemoryBuffer(v.len() as u32)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        b.Unlock()?;
        b.SetCurrentLength(v.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        Ok(s)
    }
}
/// A piece of sound; `at` counts samples.
pub(crate) fn write_sound(out: &IMFSinkWriter, n: u32, at: i64, v: &[i16]) -> Result<()> {
    unsafe {
        let s = sample(std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2))?;
        s.SetSampleTime(at * 10_000_000 / RATE)?;
        s.SetSampleDuration(v.len() as i64 / 2 * 10_000_000 / RATE)?;
        out.WriteSample(n, &s)
    }
}
/// What was kept in memory becomes a film. The pictures are written as they are.
fn develop(t: &Tape, path: &str) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Some(head) = t.head() else { return Err(MF_E_NOT_FOUND.into()) };
        if let Some(dir) = std::path::Path::new(path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let out = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None)?;
        let kind = film_type(&MFVideoFormat_H264, t.size.0, t.size.1)?;
        kind.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &head)?;
        let video = out.AddStream(&kind)?;
        out.SetInputMediaType(video, &kind, None)?;
        let audio = if t.sounds.is_empty() { None } else { Some(add_sound(&out)?) };
        out.BeginWriting()?;
        let begin = t.pictures.front().map_or(0, |p| p.at);
        let first = (begin as i128 * RATE as i128 / 10_000_000) as i64;
        let mut sounds = t.sounds.iter().peekable();
        for (i, p) in t.pictures.iter().enumerate() {
            while let (Some(n), Some((at, v))) = (audio, sounds.next_if(|s| (s.0 - first) * 10_000_000 / RATE <= p.at - begin)) {
                // The first piece may have begun before the first picture.
                let late = ((first - at).max(0) as usize * 2).min(v.len());
                if late < v.len() {
                    write_sound(&out, n, (at - first).max(0), &v[late..])?;
                }
            }
            let s = sample(&p.bytes)?;
            s.SetSampleTime(p.at - begin)?;
            let next = t.pictures.get(i + 1).map_or(p.at + 10_000_000 / PICTURES as i64, |n| n.at);
            s.SetSampleDuration((next - p.at).max(1))?;
            s.SetUINT32(&MFSampleExtension_CleanPoint, p.whole as u32)?;
            out.WriteSample(video, &s)?;
        }
        out.Finalize()
    }
}

struct Writer {
    out: IMFSinkWriter,
    tape: Option<Arc<Mutex<Tape>>>,
    frames: IMFVideoSampleAllocatorEx,
    video: u32,
    audio: Option<u32>,
    size: (u32, u32),
}
impl Writer {
    fn new(path: &str, tape: Option<Arc<Mutex<Tape>>>, dev: &ID3D11Device, w: u32, h: u32, sound: bool) -> Result<Writer> {
        unsafe {
            let (mut token, mut man) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut man)?;
            let man = man.unwrap();
            man.ResetDevice(dev, token)?;
            let mut a = None;
            MFCreateAttributes(&mut a, 4)?;
            let a = a.unwrap();
            a.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &man)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            // The pictures come when they come; waiting here would only lose the next ones.
            a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let to = film_type(&MFVideoFormat_H264, w, h)?;
            let from = film_type(&MFVideoFormat_ARGB32, w, h)?;
            let mut audio = None;
            let (out, video) = if let Some(t) = &tape {
                t.lock().unwrap().size = (w, h);
                let ear: IMFSampleGrabberSinkCallback = Keeper(t.clone()).into();
                let it = MFCreateSampleGrabberSinkActivate(&to, &ear)?;
                it.SetUINT32(&MF_SAMPLEGRABBERSINK_IGNORE_CLOCK, 1)?;
                let sink: IMFMediaSink = it.ActivateObject()?;
                let out = MFCreateSinkWriterFromMediaSink(&sink, &a)?;
                // A film can only begin with a whole picture, so there is one every second.
                let mut how = None;
                MFCreateAttributes(&mut how, 1)?;
                let how = how.unwrap();
                how.SetUINT32(&CODECAPI_AVEncMPVGOPSize, PICTURES)?;
                out.SetInputMediaType(0, &from, &how)?;
                (out, 0)
            } else {
                let out = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &a)?;
                let video = out.AddStream(&to)?;
                out.SetInputMediaType(video, &from, None)?;
                if sound {
                    audio = Some(add_sound(&out)?);
                }
                (out, video)
            };

            let mut p = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut p)?;
            let frames = IMFVideoSampleAllocatorEx::from_raw(p);
            frames.SetDirectXManager(&man)?;
            let mut b = None;
            MFCreateAttributes(&mut b, 2)?;
            let b = b.unwrap();
            b.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32)?;
            b.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
            frames.InitializeSampleAllocatorEx(4, 16, &b, &from)?;
            out.BeginWriting()?;
            Ok(Writer { out, tape, frames, video, audio, size: (w, h) })
        }
    }
    /// What is kept in memory can only begin with a whole picture. The encoder counts pictures, not seconds, and there are
    /// few while nothing moves; so it is told when.
    fn whole(&self) {
        if self.tape.is_some() {
            unsafe {
                let mut p = std::ptr::null_mut();
                if self.out.GetServiceForStream(self.video, &GUID::zeroed(), &ICodecAPI::IID, &mut p).is_ok() && !p.is_null() {
                    let _ = ICodecAPI::from_raw(p).SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
                }
            }
        }
    }
    /// One more picture. `false`: the encoder still has its hands full, and this one is left out.
    fn picture(&self, c: &ID3D11DeviceContext, still: &ID3D11Texture2D, at: i64) -> Result<bool> {
        unsafe {
            let s = match self.frames.AllocateSample() {
                Ok(s) => s,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(false),
                Err(e) => return Err(e),
            };
            let b = s.GetBufferByIndex(0)?;
            let d: IMFDXGIBuffer = b.cast()?;
            let mut p = std::ptr::null_mut();
            d.GetResource(&ID3D11Texture2D::IID, &mut p)?;
            let to = ID3D11Texture2D::from_raw(p);
            c.CopySubresourceRegion(&to, d.GetSubresourceIndex()?, 0, 0, 0, still, 0, None);
            b.SetCurrentLength(self.size.0 * self.size.1 * 4)?;
            s.SetSampleTime(at)?;
            s.SetSampleDuration(10_000_000 / PICTURES as i64)?;
            self.out.WriteSample(self.video, &s)?;
            Ok(true)
        }
    }
    fn sound(&self, at: i64, v: &[i16]) -> Result<()> {
        if v.is_empty() {
            return Ok(());
        }
        if let Some(t) = &self.tape {
            t.lock().unwrap().sound(at, v);
        } else if let Some(n) = self.audio {
            return write_sound(&self.out, n, at, v);
        }
        Ok(())
    }
}

/// Something to listen to.
pub(crate) struct Ear {
    client: IAudioClient,
    cap: IAudioCaptureClient,
}
impl Ear {
    pub(crate) fn new(mic: bool) -> Result<Ear> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = all.GetDefaultAudioEndpoint(if mic { eCapture } else { eRender }, eConsole)?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            // 3: numbers with a point.
            let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
            let how = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if mic { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, 10_000_000, 0, &f, None)?;
            let cap = client.GetService()?;
            client.Start()?;
            Ok(Ear { client, cap })
        }
    }
    /// Everything that was heard since. Fails when its device is gone.
    pub(crate) fn listen(&self, place: usize, begin: i64, row: &mut Row) -> Result<()> {
        unsafe {
            while self.cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                self.cap.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut at))?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !p.is_null() {
                    let v = std::slice::from_raw_parts(p as *const [f32; 2], n as usize);
                    row.add(place, ((at as i64 - begin) as i128 * RATE as i128 / 10_000_000) as i64, v);
                }
                self.cap.ReleaseBuffer(n)?;
            }
            Ok(())
        }
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// Can this version of Windows do it?
pub fn can() -> bool {
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

unsafe fn make(o: &Order, tape: Option<Arc<Mutex<Tape>>>, stop: &AtomicBool, began: impl FnOnce()) -> Result<()> {
    unsafe {
        let from = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = match o.of {
            Of::Screen(m, _) => from.CreateForMonitor(HMONITOR(m as _))?,
            Of::Window(h) => from.CreateForWindow(hwnd(h))?,
        };
        let all = item.Size()?;
        let screen = (all.Width as f32, all.Height as f32);
        let part = even(
            match o.of {
                Of::Screen(_, r) => r,
                Of::Window(_) => rect(0.0, 0.0, screen.0, screen.1),
            },
            screen,
        );
        let (w, h) = (part.w as u32, part.h as u32);
        let (dev, c) = device()?;
        // The film may be larger than that; then it lies in the middle of it.
        let (fw, fh) = frame(w, h);
        let (left, top) = ((fw - w) / 2, (fh - h) / 2);
        // What is shown now. The encoder gets copies of it, also when nothing has changed for a while.
        let what = D3D11_TEXTURE2D_DESC {
            Width: fw,
            Height: fh,
            MipLevels: 1,
            ArraySize: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut still = None;
        dev.CreateTexture2D(&what, None, Some(&mut still))?;
        let still = still.unwrap();
        let mut face = None;
        dev.CreateRenderTargetView(&still, None, Some(&mut face))?;
        let clear = || c.ClearRenderTargetView(face.as_ref().unwrap(), &[0.0, 0.0, 0.0, 1.0]);
        clear();

        let mut ears: Vec<Option<Ear>> = [(o.sound, false), (o.mic, true)].into_iter().filter(|e| e.0).map(|e| Ear::new(e.1).ok()).collect();
        let heard = ears.iter().any(|e| e.is_some());
        let out = Writer::new(&o.path, tape, &dev, fw, fh, heard)?;
        let mut row = Row::new(ears.len());

        let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, all)?;
        let (tx, rx) = channel();
        let tx2 = std::sync::Mutex::new(tx.clone());
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            let _ = tx2.lock().unwrap().send(true);
            Ok(())
        }))?;
        // The window was closed, or the screen is gone.
        let tx = std::sync::Mutex::new(tx);
        item.Closed(&TypedEventHandler::new(move |_, _| {
            let _ = tx.lock().unwrap().send(false);
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(o.pointer);
        // Older versions of Windows insist on their yellow frame.
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000_000 / PICTURES as i64 });
        let hand = o.clicks.then(|| Hand::new(o.of));
        session.StartCapture()?;

        let step = 10_000_000 / PICTURES as i64;
        let mut size = all;
        let mut begin = 0;
        let mut began = Some(began);
        let from = std::time::Instant::now();
        // When the last picture was handed over.
        let mut last = -1i64;
        // When the next whole one is due, for what is kept in memory.
        let mut whole = 0;
        let mut open = true;
        let result = loop {
            let stopped = stop.load(Relaxed) || !open;
            match if stopped && begin != 0 { Err(RecvTimeoutError::Timeout) } else { rx.recv_timeout(Duration::from_millis(50)) } {
                Ok(true) => {
                    while let Ok(more) = rx.try_recv() {
                        open &= more;
                    }
                }
                Ok(false) | Err(RecvTimeoutError::Disconnected) => open = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let mut newest = None;
            while let Ok(f) = pool.TryGetNextFrame() {
                newest = Some(f);
            }
            let mut news = false;
            if let Some(f) = newest {
                let now: SizeInt32 = f.ContentSize()?;
                let t: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                let mut d = D3D11_TEXTURE2D_DESC::default();
                t.GetDesc(&mut d);
                if begin == 0 {
                    begin = clock();
                    if let Some(f) = began.take() {
                        f();
                    }
                }
                if now != size {
                    // It has another size: what is outside of the film is cut off, and what is missing is black.
                    clear();
                }
                let (x, y) = (part.x as u32, part.y as u32);
                let right = (x + w).min(d.Width).min(now.Width.max(1) as u32);
                let low = (y + h).min(d.Height).min(now.Height.max(1) as u32);
                if right > x && low > y {
                    c.CopySubresourceRegion(&still, 0, left, top, 0, &t, 0, Some(&D3D11_BOX { left: x, top: y, front: 0, right, bottom: low, back: 1 }));
                }
                let _ = f.Close();
                if now != size {
                    size = now;
                    pool.Recreate(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, now)?;
                }
                news = true;
            }
            if begin == 0 {
                // Whoever stops at once still gets the one picture there is.
                if stopped && (!open || from.elapsed() > Duration::from_secs(3)) {
                    break Err(E_ABORT.into());
                }
                continue;
            }
            let t = clock() - begin;
            // A player needs something to show now and then, even if nothing moves; and at the end, so that it is as long as it was.
            let due = news && t - last >= step * 3 / 4 || t - last > 2_500_000 || stopped;
            if due && t > last {
                if t >= whole {
                    out.whole();
                    whole = t + 10_000_000;
                }
                match out.picture(&c, &still, t) {
                    Ok(true) => last = t,
                    Ok(false) => {}
                    Err(e) => break Err(e),
                }
            }
            if heard {
                for (n, e) in ears.iter_mut().enumerate() {
                    if e.as_ref().is_some_and(|x| x.listen(n, begin, &mut row).is_err()) {
                        *e = None;
                    }
                }
                // Sound arrives a little after it was heard.
                let late = if stopped { 0 } else { 2_000_000 };
                let (at, v) = row.take(((t - late).max(0) as i128 * RATE as i128 / 10_000_000) as i64);
                if let Err(e) = out.sound(at, &v) {
                    break Err(e);
                }
            }
            if stopped {
                break Ok(());
            }
        };
        let _ = session.Close();
        let _ = pool.Close();
        drop(ears);
        result.and_then(|_| out.out.Finalize())?;
        if let Some(h) = hand {
            let all: Vec<Click> = h
                .all()
                .into_iter()
                .filter(|c| c.0 >= begin && part.contains(c.1, c.2))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|(t, x, y)| ((t - begin) as f64 / 1e7, (x - part.x + left as f32) / fw as f32, (y - part.y + top as f32) / fh as f32))
                .collect();
            note_clicks(&o.path, &all);
        }
        Ok(())
    }
}

/// Notes where is clicked, for as long as it lives: the time, and the place in what is filmed, in pixels.
struct Hand {
    all: Arc<Mutex<Vec<(i64, f32, f32)>>>,
    thread: u32,
}
impl Hand {
    fn new(of: Of) -> Hand {
        let all = Arc::new(Mutex::new(vec![]));
        let (note, (tx, rx)) = (all.clone(), channel());
        crate::util::thread("clicks", move || unsafe {
            let _ = tx.send(GetCurrentThreadId());
            let Ok(win) = CreateWindowExW(Default::default(), w!("Static"), w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
            // The mouse, also while somebody else is in front.
            let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: win };
            let _ = RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32);
            let main = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { RI_MOUSE_RIGHT_BUTTON_DOWN } else { RI_MOUSE_LEFT_BUTTON_DOWN };
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_INPUT {
                    let (mut d, mut n) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
                    let got = GetRawInputData(HRAWINPUT(m.lParam.0 as _), RID_INPUT, Some(&mut d as *mut _ as _), &mut n, size_of::<RAWINPUTHEADER>() as u32);
                    if got != u32::MAX && d.header.dwType == RIM_TYPEMOUSE.0 && d.data.mouse.Anonymous.Anonymous.usButtonFlags as u32 & main != 0 {
                        let (mut p, now) = (POINT::default(), clock());
                        let _ = GetCursorPos(&mut p);
                        let from = match of {
                            Of::Screen(id, _) => crate::util::monitors().into_iter().find(|s| s.id == id).map(|s| (s.x as f32, s.y as f32)),
                            Of::Window(h) => crate::wins::seen(h).map(|r| (r.x, r.y)),
                        };
                        if let Some((x, y)) = from {
                            note.lock().unwrap().push((now, p.x as f32 - x, p.y as f32 - y));
                        }
                    }
                }
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(win);
        });
        Hand { all, thread: rx.recv().unwrap_or(0) }
    }
    fn all(&self) -> Vec<(i64, f32, f32)> {
        self.all.lock().unwrap().clone()
    }
}
impl Drop for Hand {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Where was clicked while it was filmed is kept with the file itself, in a place of its own. It goes where the file
/// goes on this computer, and is not there any more once it was sent to somebody.
fn beside(path: &str) -> String {
    format!("{path}:rancor.clicks")
}
/// When, in seconds, and where, as parts of the picture.
pub type Click = (f64, f32, f32);
pub fn note_clicks(path: &str, v: &[Click]) {
    if let (false, Ok(b)) = (v.is_empty(), serde_json::to_vec(v)) {
        let _ = std::fs::write(beside(path), b);
    }
}
pub fn clicks(path: &str) -> Vec<Click> {
    std::fs::read(beside(path)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Write the part of a film between two moments, in seconds, as a film of its own.
pub fn cut(path: &str, to: &std::path::Path, from: f32, until: f32) -> Result<()> {
    use windows::Foundation::TimeSpan;
    use windows::Media::MediaProperties::MediaEncodingProfile;
    use windows::Media::Transcoding::MediaTranscoder;
    use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else { return Err(E_INVALIDARG.into()) };
    let time = |s: f32| TimeSpan { Duration: (s as f64 * 1e7) as i64 };
    let film = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let new = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.join()?.CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::FailIfExists)?.join()?;
    let work = || {
        let t = MediaTranscoder::new()?;
        t.SetTrimStartTime(time(from))?;
        t.SetTrimStopTime(time(until))?;
        let how = MediaEncodingProfile::CreateFromFileAsync(&film)?.join()?;
        let r = t.PrepareFileTranscodeAsync(&film, &new, &how)?.join()?;
        if !r.CanTranscode()? {
            return Err(E_FAIL.into());
        }
        r.TranscodeAsync()?.join()
    };
    let done = work();
    if done.is_err() {
        let _ = std::fs::remove_file(to);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clicks_stay_with_the_file() {
        let p = std::env::temp_dir().join(format!("rancor-clicks-{}.mp4", std::process::id()));
        std::fs::write(&p, b"film").unwrap();
        let s = p.to_string_lossy().into_owned();
        assert!(clicks(&s).is_empty());
        note_clicks(&s, &[(1.5, 0.25, 0.75)]);
        let q = p.with_extension("moved.mp4");
        std::fs::rename(&p, &q).unwrap();
        assert_eq!((clicks(&q.to_string_lossy()), std::fs::read(&q).unwrap()), (vec![(1.5, 0.25, 0.75)], b"film".to_vec()));
        std::fs::remove_file(&q).unwrap();
    }
    /// Every film is made in a process of its own, so never two in one. Here they take turns.
    static ONE: Mutex<()> = Mutex::new(());
    /// Films a corner of the screen for a second and plays the file back in its mind.
    #[test]
    fn a_short_film() {
        if !can() {
            return;
        }
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let m = crate::util::monitors().into_iter().next().unwrap();
        let path = std::env::temp_dir().join(format!("rancor-film-{}.mp4", std::process::id())).to_string_lossy().into_owned();
        let o = Order { of: Of::Screen(m.id, rect(0.0, 0.0, 641.0, 121.0)), path: path.clone(), sound: true, mic: false, pointer: true, clicks: true };
        let words = o.words();
        assert_eq!(Order::of(&words).unwrap().words(), words);
        let stop = AtomicBool::new(false);
        // Starting takes a while on a busy computer, so the second counts from the first picture.
        let (tx, rx) = channel();
        let r = std::thread::scope(|s| {
            let stop = &stop;
            s.spawn(move || {
                let _ = rx.recv_timeout(Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(1000));
                stop.store(true, Relaxed);
            });
            record(&o, None, stop, move || {
                let _ = tx.send(());
            })
        });
        // On a computer nobody looks at there may be no pictures to take.
        if let Err(e) = r {
            eprintln!("no film: {e}");
            return;
        }
        if let Ok(to) = std::env::var("RANCOR_FILM") {
            std::fs::copy(&path, to).unwrap();
        }
        let v = std::fs::read(&path).unwrap();
        let part = std::env::temp_dir().join(format!("rancor-part-{}.mp4", std::process::id()));
        cut(&path, &part, 0.2, 0.7).unwrap();
        let n = std::fs::metadata(&part).unwrap().len();
        let _ = (std::fs::remove_file(&part), std::fs::remove_file(&path));
        assert!(n > 1000, "{n}");
        let has = |tag: &[u8]| v.windows(4).any(|w| w == tag);
        assert!(has(b"ftyp") && has(b"moov") && has(b"avc1"), "{} bytes", v.len());
    }
    /// The same, but it stays in memory until it is wanted.
    #[test]
    fn the_last_moments() {
        if !can() {
            return;
        }
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let m = crate::util::monitors().into_iter().next().unwrap();
        let path = std::env::temp_dir().join(format!("rancor-replay-{}.mp4", std::process::id())).to_string_lossy().into_owned();
        let o = Order { of: Of::Screen(m.id, rect(0.0, 0.0, 1e5, 1e5)), path: MEMORY.into(), sound: true, mic: false, pointer: true, clicks: false };
        let tape = Arc::new(Mutex::new(Tape::default()));
        let stop = AtomicBool::new(false);
        let (tx, rx) = channel();
        let r = std::thread::scope(|s| {
            let stop = &stop;
            s.spawn(move || {
                let _ = rx.recv_timeout(Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(2500));
                stop.store(true, Relaxed);
            });
            record(&o, Some(tape.clone()), stop, move || {
                let _ = tx.send(());
            })
        });
        if let Err(e) = r {
            eprintln!("no film: {e}");
            return;
        }
        let t = tape.lock().unwrap().clone();
        let long = t.pictures.back().unwrap().at - t.pictures.front().unwrap().at;
        eprintln!(
            "{} pictures, {} whole, {:.1} s, {} sounds, {} bytes",
            t.pictures.len(),
            t.pictures.iter().filter(|p| p.whole).count(),
            long as f64 / 1e7,
            t.sounds.len(),
            t.pictures.iter().map(|p| p.bytes.len()).sum::<usize>()
        );
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.unwrap();
        develop(&t, &path).unwrap();
        let f = crate::remake::facts(&path);
        if let Ok(to) = std::env::var("RANCOR_FILM") {
            std::fs::copy(&path, to).unwrap();
        }
        let _ = std::fs::remove_file(&path);
        let f = f.unwrap();
        assert!(f.secs > 1.5 && f.secs < 4.0 && f.size.0 > 0, "{f:?}");
    }
}

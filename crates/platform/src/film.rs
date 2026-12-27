//! A film of the screen, a part of it or one window, with what is heard. The pictures stay on the graphics card all the way
//! into the encoder; a thread of its own hands them over.
use crate::util::hwnd;
use rancor_core::film::{bits, even, frame, Row, PICTURES, RATE};
use rancor_core::{rect, Rect};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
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
use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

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
        vec![kind.into(), id.to_string(), r.x.to_string(), r.y.to_string(), r.w.to_string(), r.h.to_string(), on(self.sound), on(self.mic), on(self.pointer), self.path.clone()]
    }
    fn of(words: &[String]) -> Option<Order> {
        let n = |i: usize| words.get(i)?.parse::<f32>().ok();
        let id = words.get(1)?.parse().ok()?;
        let of = match words.first()?.as_str() {
            "screen" => Of::Screen(id, rect(n(2)?, n(3)?, n(4)?, n(5)?)),
            "window" => Of::Window(id),
            _ => return None,
        };
        Some(Order { of, sound: n(6)? > 0.0, mic: n(7)? > 0.0, pointer: n(8)? > 0.0, path: words.get(9)?.clone() })
    }
}
/// The other side: make the film these words ask for, until the input ends. `false`: there is none.
pub fn serve(words: &[String]) -> bool {
    let Some(o) = Order::of(words) else { return false };
    let stop = Arc::new(AtomicBool::new(false));
    let end = stop.clone();
    crate::util::thread("until", move || {
        let mut b = [0u8; 64];
        while std::io::stdin().read(&mut b).is_ok_and(|n| n > 0) {}
        end.store(true, Relaxed);
    });
    // Pictures should not have to wait for whoever is busy.
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
    let r = record(&o, &stop, || {
        println!("{BEGUN}");
        let _ = std::io::stdout().flush();
    });
    if let Err(e) = &r {
        println!("{}", e.message().lines().next().unwrap_or_default());
    }
    r.is_ok()
}
fn record(o: &Order, stop: &AtomicBool, began: impl FnOnce()) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let r = make(o, stop, began);
        let _ = MFShutdown();
        r
    }
}

/// The time in units of 100 ns, on the clock that pictures and sound are stamped with.
fn clock() -> i64 {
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

struct Writer {
    out: IMFSinkWriter,
    frames: IMFVideoSampleAllocatorEx,
    video: u32,
    audio: Option<u32>,
    size: (u32, u32),
}
impl Writer {
    fn new(path: &str, dev: &ID3D11Device, w: u32, h: u32, sound: bool) -> Result<Writer> {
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
            let out = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &a)?;

            let kind = |sub: &GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(PICTURES, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(t)
            };
            let to = kind(&MFVideoFormat_H264)?;
            to.SetUINT32(&MF_MT_AVG_BITRATE, bits(w, h))?;
            to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            to.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            to.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            to.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            to.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            let video = out.AddStream(&to)?;
            let from = kind(&MFVideoFormat_ARGB32)?;
            out.SetInputMediaType(video, &from, None)?;

            let audio = if sound {
                let kind = |sub: &GUID, bytes: u32| -> Result<IMFMediaType> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
                    Ok(t)
                };
                let n = out.AddStream(&kind(&MFAudioFormat_AAC, 24_000)?)?;
                let from = kind(&MFAudioFormat_PCM, RATE as u32 * 4)?;
                from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                out.SetInputMediaType(n, &from, None)?;
                Some(n)
            } else {
                None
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
            Ok(Writer { out, frames, video, audio, size: (w, h) })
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
        let Some(n) = self.audio.filter(|_| !v.is_empty()) else { return Ok(()) };
        unsafe {
            let bytes = v.len() as u32 * 2;
            let b = MFCreateMemoryBuffer(bytes)?;
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(v.as_ptr() as *const u8, p, bytes as usize);
            b.Unlock()?;
            b.SetCurrentLength(bytes)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(at * 10_000_000 / RATE)?;
            s.SetSampleDuration(v.len() as i64 / 2 * 10_000_000 / RATE)?;
            self.out.WriteSample(n, &s)
        }
    }
}

/// Something to listen to.
struct Ear {
    client: IAudioClient,
    cap: IAudioCaptureClient,
}
impl Ear {
    fn new(mic: bool) -> Result<Ear> {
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
    fn listen(&self, place: usize, begin: i64, row: &mut Row) -> Result<()> {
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

unsafe fn make(o: &Order, stop: &AtomicBool, began: impl FnOnce()) -> Result<()> {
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
        let out = Writer::new(&o.path, &dev, fw, fh, heard)?;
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
        session.StartCapture()?;

        let step = 10_000_000 / PICTURES as i64;
        let mut size = all;
        let mut begin = 0;
        let mut began = Some(began);
        let from = std::time::Instant::now();
        // When the last picture was handed over.
        let mut last = -1i64;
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
        result.and_then(|_| out.out.Finalize())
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
    /// Films a corner of the screen for a second and plays the file back in its mind.
    #[test]
    fn a_short_film() {
        if !can() {
            return;
        }
        let m = crate::util::monitors().into_iter().next().unwrap();
        let path = std::env::temp_dir().join(format!("rancor-film-{}.mp4", std::process::id())).to_string_lossy().into_owned();
        let o = Order { of: Of::Screen(m.id, rect(0.0, 0.0, 641.0, 121.0)), path: path.clone(), sound: true, mic: false, pointer: true };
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
            record(&o, stop, move || {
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
}

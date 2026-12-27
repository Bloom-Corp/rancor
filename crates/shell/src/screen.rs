//! The screen an agent has in the room, in a window of its own: to look at, and to take over. A program for itself, so that it
//! cannot hold up anything else. It speaks the plain protocol for distant screens (RFB) with the one in there.
use rancor_core::i18n::tr;
use rancor_platform as os;
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The strip above the picture.
const HEAD: f32 = 46.0;
const NEW: u32 = WM_APP + 1;
const OVER: u32 = WM_APP + 2;

/// Up while the user has the screen for themselves. It goes with the program that made it.
fn mine(n: u32) -> HSTRING {
    HSTRING::from(format!(r"Local\rancor-screen-{n}"))
}
/// Has the user taken this screen over?
pub fn taken(n: u32) -> bool {
    use windows::Win32::System::Threading::{OpenEventW, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE};
    unsafe {
        let Ok(h) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &mine(n)) else { return false };
        let up = WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
        let _ = CloseHandle(h);
        up
    }
}
/// In a program of its own.
pub fn show(n: u32) {
    if let Ok(me) = std::env::current_exe() {
        let _ = std::process::Command::new(me).args(["--screen", &n.to_string()]).spawn();
    }
}

struct Frame {
    w: usize,
    h: usize,
    bgra: Vec<u8>,
}
/// Reads the picture until the other side is gone.
fn read(mut r: Box<dyn Read + Send>, out: &Sender<Vec<u8>>, frame: &Mutex<Frame>, fresh: impl Fn()) -> Option<()> {
    fn take<const N: usize>(r: &mut dyn Read) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        r.read_exact(&mut b).ok()?;
        Some(b)
    }
    let send = |b: &[u8]| out.send(b.to_vec()).ok();
    let two = |b: &[u8]| u16::from_be_bytes([b[0], b[1]]) as usize;
    let hello = take::<12>(&mut r)?;
    if !hello.starts_with(b"RFB 003.") {
        return None;
    }
    send(b"RFB 003.008\n")?;
    let kinds = take::<1>(&mut r)?[0];
    let mut all = vec![0u8; kinds as usize];
    r.read_exact(&mut all).ok()?;
    // There is no password: only the user of this computer gets to this line at all.
    if !all.contains(&1) {
        return None;
    }
    send(&[1])?;
    if take::<4>(&mut r)? != [0; 4] {
        return None;
    }
    send(&[1])?;
    let init = take::<24>(&mut r)?;
    let (w, h) = (two(&init), two(&init[2..]));
    let long = u32::from_be_bytes([init[20], init[21], init[22], init[23]]) as usize;
    let mut name = vec![0u8; long.min(4096)];
    r.read_exact(&mut name).ok()?;
    *frame.lock().unwrap() = Frame { w, h, bgra: vec![0; w * h * 4] };
    // Blue, green, red and one that is not used, as Windows has them.
    send(&[0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0])?;
    // As it is, and pieces that have only moved.
    send(&[2, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0])?;
    let ask = |again: u8| {
        let (w, h) = ((w as u16).to_be_bytes(), (h as u16).to_be_bytes());
        send(&[3, again, 0, 0, 0, 0, w[0], w[1], h[0], h[1]])
    };
    ask(0)?;
    loop {
        match take::<1>(&mut r)?[0] {
            0 => {
                let n = two(&take::<3>(&mut r)?[1..]);
                for _ in 0..n {
                    let b = take::<12>(&mut r)?;
                    let (x, y, rw, rh) = (two(&b), two(&b[2..]), two(&b[4..]), two(&b[6..]));
                    if x + rw > w || y + rh > h {
                        return None;
                    }
                    match i32::from_be_bytes([b[8], b[9], b[10], b[11]]) {
                        0 => {
                            let mut line = vec![0u8; rw * 4];
                            for i in 0..rh {
                                r.read_exact(&mut line).ok()?;
                                for p in line.chunks_exact_mut(4) {
                                    p[3] = 255;
                                }
                                let at = ((y + i) * w + x) * 4;
                                frame.lock().unwrap().bgra[at..at + rw * 4].copy_from_slice(&line);
                            }
                        }
                        1 => {
                            let b = take::<4>(&mut r)?;
                            let (sx, sy) = (two(&b), two(&b[2..]));
                            if sx + rw > w || sy + rh > h {
                                return None;
                            }
                            let mut f = frame.lock().unwrap();
                            let rows: Vec<usize> = if sy < y { (0..rh).rev().collect() } else { (0..rh).collect() };
                            for i in rows {
                                let (from, to) = (((sy + i) * w + sx) * 4, ((y + i) * w + x) * 4);
                                f.bgra.copy_within(from..from + rw * 4, to);
                            }
                        }
                        _ => return None,
                    }
                }
                fresh();
                // Smooth enough, and the computer has other things to do.
                std::thread::sleep(Duration::from_millis(25));
                ask(1)?;
            }
            1 => {
                let n = two(&take::<5>(&mut r)?[3..]);
                std::io::copy(&mut (&mut r).take(n as u64 * 6), &mut std::io::sink()).ok()?;
            }
            2 => {}
            3 => {
                let b = take::<7>(&mut r)?;
                let n = u32::from_be_bytes([b[3], b[4], b[5], b[6]]);
                std::io::copy(&mut (&mut r).take(n as u64), &mut std::io::sink()).ok()?;
            }
            _ => return None,
        }
    }
}

struct View {
    win: HWND,
    frame: Arc<Mutex<Frame>>,
    to: Sender<Vec<u8>>,
    factory: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    pic: Option<ID2D1Bitmap>,
    words: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    /// Up while it is the user's.
    flag: HANDLE,
    taken: bool,
    lit: bool,
    gone: bool,
    buttons: u8,
    turned: i32,
    held: Vec<u32>,
}
thread_local! {
    static VIEW: std::cell::RefCell<Option<View>> = const { std::cell::RefCell::new(None) };
}
fn colour(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (c >> 16 & 255) as f32 / 255.0, g: (c >> 8 & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a }
}
impl View {
    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.win) }.max(96) as f32 / 96.0
    }
    fn inside(&self) -> (f32, f32) {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.win, &mut r) };
        (r.right as f32, r.bottom as f32)
    }
    /// Where the picture is: as large as there is room, in whole pixels where that fits.
    fn place(&self) -> D2D_RECT_F {
        let (w, h) = self.inside();
        let top = HEAD * self.scale();
        let f = self.frame.lock().unwrap();
        let (fw, fh) = (f.w.max(1) as f32, f.h.max(1) as f32);
        let mut k = (w / fw).min((h - top) / fh).max(0.05);
        if (k - 1.0).abs() < 0.03 {
            k = 1.0;
        }
        let (x, y) = (((w - fw * k) / 2.0).round(), top + ((h - top - fh * k) / 2.0).round().max(0.0));
        D2D_RECT_F { left: x, top: y, right: x + fw * k, bottom: y + fh * k }
    }
    fn button(&self) -> D2D_RECT_F {
        let k = self.scale();
        let (w, _) = self.inside();
        let wide = 132.0 * k;
        D2D_RECT_F { left: w - wide - 10.0 * k, top: 8.0 * k, right: w - 10.0 * k, bottom: 38.0 * k }
    }
    fn paint(&mut self) -> Result<()> {
        unsafe {
            let (w, h) = self.inside();
            if self.target.is_none() {
                let how = D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                let to =
                    D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.win, pixelSize: D2D_SIZE_U { width: w.max(1.0) as u32, height: h.max(1.0) as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                self.target = Some(self.factory.CreateHwndRenderTarget(&how, &to)?);
                self.pic = None;
            }
            let Some(t) = self.target.clone() else { return Ok(()) };
            {
                let f = self.frame.lock().unwrap();
                let size = D2D_SIZE_U { width: f.w as u32, height: f.h as u32 };
                if f.w > 0 {
                    if self.pic.as_ref().is_none_or(|p| p.GetPixelSize() != size) {
                        let how = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
                        self.pic = Some(t.CreateBitmap(size, None, 0, &how)?);
                    }
                    if let Some(p) = &self.pic {
                        p.CopyFromMemory(None, f.bgra.as_ptr() as _, f.w as u32 * 4)?;
                    }
                }
            }
            let k = self.scale();
            let brush = |c: u32, a: f32| t.CreateSolidColorBrush(&colour(c, a), None);
            t.BeginDraw();
            t.Clear(Some(&colour(0x1c1c1e, 1.0)));
            if let Some(p) = &self.pic {
                t.DrawBitmap(p, Some(&self.place()), if self.gone { 0.35 } else { 1.0 }, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let say = if self.gone {
                tr("The agent has left")
            } else if self.taken {
                tr("The screen is yours. The agent waits")
            } else {
                tr("The agent works here. You are looking on")
            };
            // The dot tells from afar whose it is.
            let dot = if self.gone {
                0x8e8e93
            } else if self.taken {
                0xff9f0a
            } else {
                0x30d158
            };
            t.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: 22.0 * k, Y: 23.0 * k }, radiusX: 4.5 * k, radiusY: 4.5 * k }, &brush(dot, 1.0)?);
            let write = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: u32| -> Result<()> {
                let s: Vec<u16> = s.encode_utf16().collect();
                t.DrawText(&s, f, &r, &brush(c, 1.0)?, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                Ok(())
            };
            let b = self.button();
            write(say, &self.words, D2D_RECT_F { left: 38.0 * k, top: 0.0, right: b.left - 8.0 * k, bottom: HEAD * k }, 0xf2f2f7)?;
            if !self.gone {
                let q = (b.bottom - b.top) / 2.0;
                let (back, text) = if self.taken { (0xff9f0a, 0x000000) } else { (0x3a3a3c, 0xffffff) };
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: b, radiusX: q, radiusY: q }, &brush(back, if self.lit { 0.85 } else { 1.0 })?);
                write(if self.taken { tr("Give back") } else { tr("Take over") }, &self.bold, b, text)?;
            }
            if t.EndDraw(None, None).is_err() {
                // The graphics have been reset.
                self.target = None;
                let _ = InvalidateRect(Some(self.win), None, false);
            }
        }
        Ok(())
    }
    fn send(&self, b: &[u8]) {
        let _ = self.to.send(b.to_vec());
    }
    fn take(&mut self, on: bool) {
        if self.gone || on == self.taken {
            return;
        }
        self.taken = on;
        unsafe {
            let _ = if on { SetEvent(self.flag) } else { windows::Win32::System::Threading::ResetEvent(self.flag) };
            let _ = InvalidateRect(Some(self.win), None, false);
        }
        if !on {
            self.let_go();
        }
    }
    fn let_go(&mut self) {
        for k in std::mem::take(&mut self.held) {
            self.key(k, false);
        }
        self.held.clear();
    }
    fn key(&mut self, sym: u32, down: bool) {
        let s = sym.to_be_bytes();
        self.send(&[4, down as u8, 0, 0, s[0], s[1], s[2], s[3]]);
        if down {
            if !self.held.contains(&sym) {
                self.held.push(sym);
            }
        } else {
            self.held.retain(|k| *k != sym);
        }
    }
    fn mouse(&mut self, x: f32, y: f32) {
        let r = self.place();
        let (fw, fh) = {
            let f = self.frame.lock().unwrap();
            (f.w as f32, f.h as f32)
        };
        let (x, y) = ((x - r.left) / (r.right - r.left) * fw, (y - r.top) / (r.bottom - r.top) * fh);
        let (x, y) = ((x.clamp(0.0, fw - 1.0)) as u16, (y.clamp(0.0, fh - 1.0)) as u16);
        let (x, y) = (x.to_be_bytes(), y.to_be_bytes());
        self.send(&[5, self.buttons, x[0], x[1], y[0], y[1]]);
    }
}
/// The keys that write nothing, as the other side calls them.
fn sym(v: VIRTUAL_KEY) -> Option<u32> {
    Some(match v {
        VK_BACK => 0xff08,
        VK_TAB => 0xff09,
        VK_RETURN => 0xff0d,
        VK_ESCAPE => 0xff1b,
        VK_DELETE => 0xffff,
        VK_HOME => 0xff50,
        VK_LEFT => 0xff51,
        VK_UP => 0xff52,
        VK_RIGHT => 0xff53,
        VK_DOWN => 0xff54,
        VK_PRIOR => 0xff55,
        VK_NEXT => 0xff56,
        VK_END => 0xff57,
        VK_INSERT => 0xff63,
        VK_SHIFT => 0xffe1,
        VK_CONTROL => 0xffe3,
        VK_MENU => 0xffe9,
        v if (VK_F1.0..=VK_F12.0).contains(&v.0) => 0xffbe + (v.0 - VK_F1.0) as u32,
        _ => return None,
    })
}
fn sym_of(c: char) -> u32 {
    let c = c as u32;
    if c < 0x100 {
        c
    } else {
        0x0100_0000 | c
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = ((l.0 & 0xffff) as i16 as f32, (l.0 >> 16 & 0xffff) as i16 as f32);
    let on = |f: &mut dyn FnMut(&mut View)| {
        VIEW.with(|v| {
            if let Ok(mut v) = v.try_borrow_mut() {
                if let Some(v) = v.as_mut() {
                    f(v);
                }
            }
        })
    };
    unsafe {
        match m {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                BeginPaint(h, &mut p);
                on(&mut |v| {
                    if v.paint().is_err() {
                        v.target = None;
                    }
                });
                let _ = EndPaint(h, &p);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                on(&mut |v| {
                    if let Some(t) = &v.target {
                        let _ = t.Resize(&D2D_SIZE_U { width: (l.0 & 0xffff) as u32, height: (l.0 >> 16 & 0xffff) as u32 });
                    }
                    let _ = InvalidateRect(Some(h), None, false);
                });
            }
            NEW => {
                let _ = InvalidateRect(Some(h), None, false);
            }
            OVER => on(&mut |v| {
                v.take(false);
                v.gone = true;
                let _ = InvalidateRect(Some(h), None, false);
            }),
            WM_MOUSEMOVE => on(&mut |v| {
                let b = v.button();
                let lit = x >= b.left && x <= b.right && y >= b.top && y <= b.bottom;
                if lit != v.lit {
                    v.lit = lit;
                    let _ = InvalidateRect(Some(h), None, false);
                }
                if v.taken {
                    v.mouse(x, y);
                }
            }),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => on(&mut |v| {
                if v.lit && m == WM_LBUTTONDOWN {
                    return v.take(!v.taken);
                }
                if v.taken && y > HEAD * v.scale() {
                    v.buttons |= match m {
                        WM_LBUTTONDOWN => 1,
                        WM_MBUTTONDOWN => 2,
                        _ => 4,
                    };
                    SetCapture(h);
                    v.mouse(x, y);
                }
            }),
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                on(&mut |v| {
                    let was = v.buttons;
                    v.buttons &= !match m {
                        WM_LBUTTONUP => 1,
                        WM_MBUTTONUP => 2,
                        _ => 4,
                    };
                    if was != v.buttons {
                        v.mouse(x, y);
                    }
                });
                let _ = ReleaseCapture();
            }
            WM_MOUSEWHEEL => on(&mut |v| {
                if !v.taken {
                    return;
                }
                v.turned += (w.0 >> 16) as i16 as i32;
                let mut p = POINT { x: x as i32, y: y as i32 };
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
                while v.turned.abs() >= 40 {
                    let up = v.turned > 0;
                    v.turned -= if up { 40 } else { -40 };
                    let b = if up { 8 } else { 16 };
                    v.buttons |= b;
                    v.mouse(p.x as f32, p.y as f32);
                    v.buttons &= !b;
                    v.mouse(p.x as f32, p.y as f32);
                }
            }),
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let down = matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN);
                let v = VIRTUAL_KEY(w.0 as u16);
                let ctrl = os::keys::held(VK_CONTROL) && !os::keys::held(VK_RMENU);
                on(&mut |s| {
                    if !s.taken {
                        return;
                    }
                    if let Some(k) = sym(v) {
                        s.key(k, down);
                    } else if ctrl && (0x30..=0x5a).contains(&v.0) {
                        // With Ctrl nothing is written, so the letter itself goes over.
                        s.key((v.0 as u8 as char).to_ascii_lowercase() as u32, down);
                    }
                });
                if m == WM_SYSKEYDOWN && v == VK_F4 {
                    return DefWindowProcW(h, m, w, l);
                }
                return LRESULT(0);
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32).filter(|c| !c.is_control()) {
                    on(&mut |s| {
                        if s.taken {
                            s.key(sym_of(c), true);
                            s.key(sym_of(c), false);
                        }
                    });
                }
                return LRESULT(0);
            }
            WM_KILLFOCUS => on(&mut |v| v.let_go()),
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

pub fn run(n: u32) -> Result<()> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        let name = w!("RancorScreen");
        let c = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module.into(),
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(module.into()), PCWSTR(1 as _)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&c);
        let title = HSTRING::from(tr("The agent's screen"));
        let win = CreateWindowExW(Default::default(), name, &title, WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 900, 640, None, None, Some(module.into()), None)?;
        let yes = BOOL(1);
        let _ = DwmSetWindowAttribute(win, DWMWA_USE_IMMERSIVE_DARK_MODE, &yes as *const _ as _, 4);
        let bar = COLORREF(0x1e1c1c);
        let _ = DwmSetWindowAttribute(win, DWMWA_CAPTION_COLOR, &bar as *const _ as _, 4);
        let k = GetDpiForWindow(win).max(96) as f32 / 96.0;
        // As large as the screen in there, if this one has so much room.
        let mut a = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut a as *mut _ as _), Default::default());
        let mut r = RECT { left: 0, top: 0, right: 1280, bottom: 800 + (HEAD * k) as i32 };
        let _ = windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, Default::default(), (96.0 * k) as u32);
        let (most_w, most_h) = ((a.right - a.left) * 9 / 10, (a.bottom - a.top) * 9 / 10);
        let (mut w, mut h) = (r.right - r.left, r.bottom - r.top);
        if w > most_w || h > most_h {
            let s = (most_w as f32 / w as f32).min(most_h as f32 / h as f32);
            (w, h) = ((w as f32 * s) as i32, (h as f32 * s) as i32);
        }
        let _ = SetWindowPos(win, None, a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);

        let Some((mut child, from, mut into)) = os::room::tap(n) else { return Err(E_FAIL.into()) };
        let (to, rx) = channel::<Vec<u8>>();
        os::util::thread("to the room", move || {
            for b in rx {
                if into.write_all(&b).and_then(|_| into.flush()).is_err() {
                    break;
                }
            }
        });
        let frame = Arc::new(Mutex::new(Frame { w: 0, h: 0, bgra: vec![] }));
        let (f, t, id) = (frame.clone(), to.clone(), win.0 as isize);
        os::util::thread("from the room", move || {
            let post = move |m| {
                let _ = PostMessageW(Some(os::util::hwnd(id)), m, WPARAM(0), LPARAM(0));
            };
            read(from, &t, &f, || post(NEW));
            post(OVER);
        });
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let font = |weight, centre: bool| -> Result<IDWriteTextFormat> {
            let f = write.CreateTextFormat(w!("Segoe UI Variable Text"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 13.0 * k, w!(""))?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if centre {
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            Ok(f)
        };
        let view = View {
            win,
            frame,
            to,
            factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
            target: None,
            pic: None,
            words: font(DWRITE_FONT_WEIGHT_NORMAL, false)?,
            bold: font(DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?,
            flag: CreateEventW(None, true, false, &mine(n))?,
            taken: false,
            lit: false,
            gone: false,
            buttons: 0,
            turned: 0,
            held: vec![],
        };
        VIEW.with(|v| *v.borrow_mut() = Some(view));
        let _ = ShowWindow(win, SW_SHOW);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = child.kill();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A distant screen of 2 by 2, played from a list of bytes.
    #[test]
    fn it_reads_a_picture() {
        let mut b: Vec<u8> = b"RFB 003.008\n".to_vec();
        b.extend([1, 1, 0, 0, 0, 0]);
        b.extend([0, 2, 0, 2]);
        b.extend([0; 16]);
        b.extend([0, 0, 0, 1, b'x']);
        // One line as it is, then that line copied below.
        b.extend([0, 0, 0, 2, 0, 0, 0, 0, 0, 2, 0, 1, 0, 0, 0, 0, 1, 2, 3, 0, 4, 5, 6, 0]);
        b.extend([0, 0, 0, 1, 0, 2, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0]);
        let (tx, rx) = channel();
        let f = Mutex::new(Frame { w: 0, h: 0, bgra: vec![] });
        let seen = std::cell::Cell::new(0);
        assert!(read(Box::new(std::io::Cursor::new(b)), &tx, &f, || seen.set(seen.get() + 1)).is_none(), "it ends with the bytes");
        assert_eq!(seen.get(), 1);
        assert_eq!(f.lock().unwrap().bgra, [1, 2, 3, 255, 4, 5, 6, 255, 1, 2, 3, 255, 4, 5, 6, 255]);
        drop(tx);
        assert!(rx.iter().any(|m| m[0] == 3), "it asks for the picture");
    }
    #[test]
    fn a_screen_cannot_write_beside_the_picture() {
        let mut b: Vec<u8> = b"RFB 003.008\n".to_vec();
        b.extend([1, 1, 0, 0, 0, 0, 0, 2, 0, 2]);
        b.extend([0; 16]);
        b.extend([0, 0, 0, 0]);
        b.extend([0, 0, 0, 1, 0, 1, 0, 1, 0, 2, 0, 1, 0, 0, 0, 0]);
        b.extend([9; 64]);
        let f = Mutex::new(Frame { w: 0, h: 0, bgra: vec![] });
        assert!(read(Box::new(std::io::Cursor::new(b)), &channel().0, &f, || {}).is_none());
        assert_eq!(f.lock().unwrap().bgra.iter().filter(|b| **b == 9).count(), 0);
    }
}

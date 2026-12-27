//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// What a server says to a request of any kind.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub code: u32,
    pub body: String,
    pub etag: String,
    /// Where it sends us instead.
    pub to: String,
}
/// Ask with any method. It never follows to another address on its own, as a password may be among the headers.
/// Only over a safe line, or on this computer itself.
pub fn ask(method: &str, url: &str, headers: &[(&str, &str)], body: &str) -> Result<Answer> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let safe = u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        if !safe && host != "127.0.0.1" && host != "localhost" {
            return Err(E_INVALIDARG.into());
        }
        let path = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0) as usize));
        let agent = HSTRING::from(concat!("Rancor/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 6000, 6000, 10000, 20000)?;
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, &HSTRING::from(method), &path, None, None, std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))?;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&(WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes()))?;
        for (n, v) in headers {
            let l: Vec<u16> = format!("{n}: {v}").encode_utf16().collect();
            WinHttpAddRequestHeaders(r.0, &l, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE)?;
        }
        WinHttpSendRequest(r.0, None, Some(body.as_ptr() as _), body.len() as u32, body.len() as u32, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let header = |what: u32| {
            let mut b = [0u16; 1024];
            let mut n = size_of_val(&b) as u32;
            WinHttpQueryHeaders(r.0, what, None, Some(b.as_mut_ptr() as _), &mut n, std::ptr::null_mut()).ok().map(|_| String::from_utf16_lossy(&b[..n as usize / 2])).unwrap_or_default()
        };
        let mut a = Answer { code, etag: header(WINHTTP_QUERY_ETAG), to: header(WINHTTP_QUERY_LOCATION), ..Default::default() };
        let (mut out, mut b) = (vec![], [0u8; 16384]);
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > 4 * LIMIT {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
        }
        a.body = String::from_utf8_lossy(&out).into_owned();
        Ok(a)
    }
}
/// Send something and hear the answer line by line as it comes, for as long as `line` says yes. The wait between two pieces may be
/// long: a model on this computer thinks for minutes. Anything but a plain yes from the server comes back with what it said.
pub fn stream(url: &str, headers: &[(&str, &str)], body: &str, mut line: impl FnMut(&str) -> bool) -> Result<(u32, String)> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let safe = u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        let near = host == "127.0.0.1" || host == "localhost";
        if !safe && !near {
            return Err(E_INVALIDARG.into());
        }
        let path = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0) as usize));
        let agent = HSTRING::from(concat!("Rancor/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, if near { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY }, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 6000, if near { 1500 } else { 8000 }, 30_000, 600_000)?;
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let how = if body.is_empty() { w!("GET") } else { w!("POST") };
        let r = Handle::new(WinHttpOpenRequest(c.0, how, &path, None, None, std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))?;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&(WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION).to_ne_bytes()))?;
        for (n, v) in headers.iter().chain(&[("Content-Type", "application/json")]) {
            let l: Vec<u16> = format!("{n}: {v}").encode_utf16().collect();
            WinHttpAddRequestHeaders(r.0, &l, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE)?;
        }
        WinHttpSendRequest(r.0, None, Some(body.as_ptr() as _).filter(|_| !body.is_empty()), body.len() as u32, body.len() as u32, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let (mut out, mut b) = (vec![], [0u8; 16384]);
        loop {
            // Only what is there already is read, so nothing waits until the buffer is full.
            let (mut there, mut n) = (0, 0);
            WinHttpQueryDataAvailable(r.0, &mut there)?;
            if there > 0 {
                WinHttpReadData(r.0, b.as_mut_ptr() as _, there.min(b.len() as u32), &mut n)?;
            }
            out.extend_from_slice(&b[..n as usize]);
            if code == 200 {
                while let Some(i) = out.iter().position(|c| *c == b'\n') {
                    let l: Vec<u8> = out.drain(..=i).collect();
                    if !line(String::from_utf8_lossy(&l).trim_end()) {
                        return Ok((code, String::new()));
                    }
                }
            }
            if n == 0 || out.len() > 4 * LIMIT {
                break;
            }
        }
        let rest = String::from_utf8_lossy(&out).into_owned();
        if code == 200 && !rest.is_empty() {
            line(&rest);
        }
        Ok((code, rest))
    }
}
/// Not more than about `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let path = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0) as usize));
        let agent = HSTRING::from(concat!("Rancor/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if code != 200 {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > limit {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

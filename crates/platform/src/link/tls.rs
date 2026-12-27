//! A safe line between two that show each other a certificate they made themselves. Windows does the encrypting. Whose
//! certificate is the right one is not known here: whoever opens a line has to compare it.
use std::ffi::c_void;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, HRESULT, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::Security::Credentials::SecHandle;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::SystemInformation::GetSystemTime;

/// Both have to be done with greeting each other by then.
const GREETING: Duration = Duration::from_secs(10);
/// The secret key of this computer stays with Windows, which never gives it out.
fn key_name(id: &str) -> HSTRING {
    HSTRING::from(format!("Rancor link {id}"))
}

/// Our certificate, and the key that belongs to it.
pub struct Own(*const CERT_CONTEXT);
unsafe impl Send for Own {}
unsafe impl Sync for Own {}
impl Drop for Own {
    fn drop(&mut self) {
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.0));
        }
    }
}
fn lost(what: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, what)
}
fn failed(e: windows::core::Error) -> Error {
    Error::from_raw_os_error(e.code().0)
}
unsafe fn der(c: *const CERT_CONTEXT) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts((*c).pbCertEncoded, (*c).cbCertEncoded as usize).to_vec() }
}
impl Own {
    /// Made once: what comes out has to be kept, as others remember us by it.
    pub fn make(id: &str) -> Result<(Own, Vec<u8>)> {
        unsafe {
            let name = key_name(id);
            let mut p = NCRYPT_PROV_HANDLE::default();
            NCryptOpenStorageProvider(&mut p, MS_KEY_STORAGE_PROVIDER, 0).map_err(failed)?;
            let mut k = NCRYPT_KEY_HANDLE::default();
            let made = NCryptCreatePersistedKey(p, &mut k, NCRYPT_ECDSA_P256_ALGORITHM, &name, CERT_KEY_SPEC(0), NCRYPT_OVERWRITE_KEY_FLAG).and_then(|_| NCryptFinalizeKey(k, NCRYPT_FLAGS(0)));
            let _ = NCryptFreeObject(p.into());
            made.map_err(failed)?;
            // The others compare the first of these names with what we call ourselves.
            let who = HSTRING::from(format!("CN={id}, OU=Rancor, O=Rancor"));
            let mut b = [0u8; 512];
            let mut n = b.len() as u32;
            let told = CertStrToNameW(X509_ASN_ENCODING, &who, CERT_X500_NAME_STR, None, Some(b.as_mut_ptr()), &mut n, None);
            let mut start = GetSystemTime();
            start.wYear -= 1;
            // There is no 29th of February every year.
            start.wDay = start.wDay.min(28);
            let end = SYSTEMTIME { wYear: start.wYear + 21, ..start };
            let blob = CRYPT_INTEGER_BLOB { cbData: n, pbData: b.as_mut_ptr() };
            let mut oid = *b"1.2.840.10045.4.3.2\0";
            let how = CRYPT_ALGORITHM_IDENTIFIER { pszObjId: windows::core::PSTR(oid.as_mut_ptr()), ..Default::default() };
            let info = Self::info(&name);
            let c = match told {
                Ok(()) => CertCreateSelfSignCertificate(Some(HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(k.0)), &blob, CERT_CREATE_SELFSIGN_FLAGS(0), Some(&info), Some(&how), Some(&start), Some(&end), None),
                Err(_) => std::ptr::null_mut(),
            };
            let why = Error::last_os_error();
            let _ = NCryptFreeObject(k.into());
            if c.is_null() {
                return Err(why);
            }
            let d = der(c);
            Ok((Own(c), d))
        }
    }
    fn info(name: &HSTRING) -> CRYPT_KEY_PROV_INFO {
        CRYPT_KEY_PROV_INFO { pwszContainerName: PWSTR(name.as_ptr() as *mut _), pwszProvName: PWSTR(MS_KEY_STORAGE_PROVIDER.as_ptr() as *mut _), dwProvType: 0, ..Default::default() }
    }
    pub fn load(id: &str, der: &[u8]) -> Result<Own> {
        unsafe {
            let c = CertCreateCertificateContext(X509_ASN_ENCODING, der);
            if c.is_null() {
                return Err(Error::last_os_error());
            }
            let own = Own(c);
            let name = key_name(id);
            let info = Self::info(&name);
            CertSetCertificateContextProperty(c, CERT_KEY_PROV_INFO_PROP_ID, 0, Some(&info as *const _ as *const c_void)).map_err(failed)?;
            // Is the key still there?
            let mut p = NCRYPT_PROV_HANDLE::default();
            NCryptOpenStorageProvider(&mut p, MS_KEY_STORAGE_PROVIDER, 0).map_err(failed)?;
            let mut k = NCRYPT_KEY_HANDLE::default();
            let there = NCryptOpenKey(p, &mut k, &name, CERT_KEY_SPEC(0), NCRYPT_FLAGS(0));
            let _ = NCryptFreeObject(p.into());
            there.map_err(failed)?;
            let _ = NCryptFreeObject(k.into());
            Ok(own)
        }
    }
}
/// Nothing is left of it here.
pub fn forget(id: &str) {
    unsafe {
        let mut p = NCRYPT_PROV_HANDLE::default();
        if NCryptOpenStorageProvider(&mut p, MS_KEY_STORAGE_PROVIDER, 0).is_ok() {
            let mut k = NCRYPT_KEY_HANDLE::default();
            if NCryptOpenKey(p, &mut k, &key_name(id), CERT_KEY_SPEC(0), NCRYPT_FLAGS(0)).is_ok() && NCryptDeleteKey(k, 0).is_err() {
                let _ = NCryptFreeObject(k.into());
            }
            let _ = NCryptFreeObject(p.into());
        }
    }
}
/// The open half of the key in a certificate, and the name it was made for.
pub fn inside(der: &[u8]) -> Option<(Vec<u8>, String)> {
    unsafe {
        let c = CertCreateCertificateContext(X509_ASN_ENCODING, der);
        if c.is_null() {
            return None;
        }
        let c = Own(c);
        let k = &(*(*c.0).pCertInfo).SubjectPublicKeyInfo;
        let mut b = vec![0u8; 4096];
        let mut n = b.len() as u32;
        CryptEncodeObjectEx(X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO, k as *const _ as *const c_void, CRYPT_ENCODE_OBJECT_FLAGS(0), None, Some(b.as_mut_ptr() as *mut c_void), &mut n).ok()?;
        b.truncate(n as usize);
        let mut name = [0u16; 128];
        let len = CertGetNameStringW(c.0, CERT_NAME_ATTR_TYPE, 0, Some(szOID_COMMON_NAME.0 as *const c_void), Some(&mut name));
        Some((b, String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)])))
    }
}

struct Cred(SecHandle);
impl Drop for Cred {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeCredentialsHandle(&self.0);
        }
    }
}
/// What Windows keeps about a line. One may write while another reads.
struct Ctx(SecHandle, #[allow(dead_code)] Cred);
unsafe impl Send for Ctx {}
unsafe impl Sync for Ctx {}
impl Drop for Ctx {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteSecurityContext(&self.0);
        }
    }
}
fn buffer(kind: u32, b: &mut [u8]) -> SecBuffer {
    SecBuffer { cbBuffer: b.len() as u32, BufferType: kind, pvBuffer: if b.is_empty() { std::ptr::null_mut() } else { b.as_mut_ptr() as *mut c_void } }
}
fn desc(b: &mut [SecBuffer]) -> SecBufferDesc {
    SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: b.len() as u32, pBuffers: b.as_mut_ptr() }
}
fn credentials(own: &Own, server: bool) -> Result<Cred> {
    unsafe {
        let mut certs = [own.0 as *mut CERT_CONTEXT];
        // Only the version before the last: in the last one a line changes its keys while it runs, and both ends of ours would have to
        // stop for that. What it encrypts with is the same.
        let mut tls = TLS_PARAMETERS { grbitDisabledProtocols: !(SP_PROT_TLS1_2_CLIENT | SP_PROT_TLS1_2_SERVER), ..Default::default() };
        let c = SCH_CREDENTIALS {
            dwVersion: SCH_CREDENTIALS_VERSION,
            cCreds: 1,
            paCred: certs.as_mut_ptr(),
            dwFlags: (SCH_CRED_MANUAL_CRED_VALIDATION | SCH_CRED_NO_DEFAULT_CREDS).0 | SCH_USE_STRONG_CRYPTO.0 | if server { SCH_CRED_NO_SYSTEM_MAPPER.0 } else { 0 },
            cTlsParameters: 1,
            pTlsParameters: &mut tls,
            ..Default::default()
        };
        let mut h = SecHandle::default();
        AcquireCredentialsHandleW(
            None,
            w!("Microsoft Unified Security Protocol Provider"),
            if server { SECPKG_CRED_INBOUND } else { SECPKG_CRED_OUTBOUND },
            None,
            Some(&c as *const _ as *const c_void),
            None,
            None,
            &mut h,
            None,
        )
        .map_err(failed)?;
        Ok(Cred(h))
    }
}

pub struct Writer {
    ctx: Arc<Ctx>,
    sock: TcpStream,
    head: usize,
    tail: usize,
    most: usize,
    buf: Vec<u8>,
}
pub struct Reader {
    ctx: Arc<Ctx>,
    sock: TcpStream,
    /// As it came, and how much of it.
    raw: Vec<u8>,
    n: usize,
    /// Open to be read, and from where.
    plain: Vec<u8>,
    at: usize,
}
/// Greet the one at the other end. Both have to show a certificate; the last thing that comes back is theirs.
/// What was read before must be nothing: greetings begin right after the last line.
pub fn open(mut sock: TcpStream, own: &Own, server: bool) -> Result<(Reader, Writer, Vec<u8>)> {
    let end = Instant::now() + GREETING;
    sock.set_nodelay(true)?;
    sock.set_write_timeout(Some(GREETING))?;
    let cred = credentials(own, server)?;
    let mut h = SecHandle::default();
    let mut begun = false;
    let mut raw = vec![0u8; 20 << 10];
    let mut n = 0;
    let mut want = server;
    let ask = ISC_REQ_SEQUENCE_DETECT
        | ISC_REQ_REPLAY_DETECT
        | ISC_REQ_CONFIDENTIALITY
        | ISC_REQ_ALLOCATE_MEMORY
        | ISC_REQ_STREAM
        | ISC_REQ_EXTENDED_ERROR
        | ISC_REQ_USE_SUPPLIED_CREDS
        | ISC_REQ_MANUAL_CRED_VALIDATION;
    let give = ASC_REQ_SEQUENCE_DETECT | ASC_REQ_REPLAY_DETECT | ASC_REQ_CONFIDENTIALITY | ASC_REQ_ALLOCATE_MEMORY | ASC_REQ_STREAM | ASC_REQ_EXTENDED_ERROR | ASC_REQ_MUTUAL_AUTH;
    loop {
        if want {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            if n == raw.len() {
                if n > 100 << 10 {
                    return Err(lost("too long a greeting"));
                }
                raw.resize(n * 2, 0);
            }
            sock.set_read_timeout(Some(left))?;
            let got = sock.read(&mut raw[n..])?;
            if got == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            n += got;
        }
        want = true;
        let first = !begun && !server;
        let mut input = [buffer(SECBUFFER_TOKEN, &mut raw[..n]), buffer(SECBUFFER_EMPTY, &mut [])];
        let mut output = [buffer(SECBUFFER_TOKEN, &mut []), buffer(SECBUFFER_ALERT, &mut [])];
        let (i, mut o) = (desc(&mut input), desc(&mut output));
        let mut flags = 0;
        let had = h;
        let code = unsafe {
            let ctx = begun.then_some(&had as *const SecHandle);
            if server {
                AcceptSecurityContext(Some(&cred.0), ctx, Some(&i), give, 0, Some(&mut h), Some(&mut o), &mut flags, None)
            } else {
                InitializeSecurityContextW(Some(&cred.0), ctx, None, ask, 0, 0, (!first).then_some(&i as *const _), 0, Some(&mut h), Some(&mut o), &mut flags, None)
            }
        };
        if code == SEC_E_INCOMPLETE_MESSAGE {
            continue;
        }
        begun |= code.is_ok();
        // Whatever goes wrong from here on, the handle is given back.
        let guard = Give(&h, begun);
        let mut sent = Ok(());
        for b in &output {
            if !b.pvBuffer.is_null() {
                unsafe {
                    if b.cbBuffer > 0 && b.BufferType == SECBUFFER_TOKEN && sent.is_ok() {
                        sent = sock.write_all(std::slice::from_raw_parts(b.pvBuffer as *const u8, b.cbBuffer as usize));
                    }
                    let _ = FreeContextBuffer(b.pvBuffer);
                }
            }
        }
        sent?;
        if code == SEC_I_INCOMPLETE_CREDENTIALS {
            // It wants to see who we are, and what we gave is all we have.
            want = false;
            std::mem::forget(guard);
            continue;
        }
        if code.is_err() {
            return Err(Error::from_raw_os_error(code.0));
        }
        let extra = if first || input[1].BufferType != SECBUFFER_EXTRA { 0 } else { input[1].cbBuffer as usize };
        raw.copy_within(n - extra..n, 0);
        n = extra;
        if code == SEC_I_CONTINUE_NEEDED {
            want = n == 0;
            std::mem::forget(guard);
            continue;
        }
        if code != SEC_E_OK {
            return Err(Error::from_raw_os_error(code.0));
        }
        std::mem::forget(guard);
        let ctx = Arc::new(Ctx(h, cred));
        let mut sizes = SecPkgContext_StreamSizes::default();
        let mut peer: *mut CERT_CONTEXT = std::ptr::null_mut();
        let theirs = unsafe {
            QueryContextAttributesW(&ctx.0, SECPKG_ATTR_STREAM_SIZES, &mut sizes as *mut _ as *mut c_void).map_err(failed)?;
            // Nobody who hides who they are.
            let _ = QueryContextAttributesW(&ctx.0, SECPKG_ATTR_REMOTE_CERT_CONTEXT, &mut peer as *mut _ as *mut c_void);
            if peer.is_null() {
                return Err(lost("no certificate"));
            }
            der(Own(peer).0)
        };
        sock.set_read_timeout(None)?;
        let w = Writer { ctx: ctx.clone(), sock: sock.try_clone()?, head: sizes.cbHeader as usize, tail: sizes.cbTrailer as usize, most: sizes.cbMaximumMessage.min(16 << 10) as usize, buf: vec![] };
        return Ok((Reader { ctx, sock, raw, n, plain: vec![], at: 0 }, w, theirs));
    }
}
struct Give<'a>(&'a SecHandle, bool);
impl Drop for Give<'_> {
    fn drop(&mut self) {
        if self.1 {
            unsafe {
                let _ = DeleteSecurityContext(self.0);
            }
        }
    }
}
impl Write for Writer {
    fn write(&mut self, b: &[u8]) -> Result<usize> {
        let k = b.len().min(self.most);
        if k == 0 {
            return Ok(0);
        }
        self.buf.resize(self.head + k + self.tail, 0);
        self.buf[self.head..self.head + k].copy_from_slice(&b[..k]);
        let (head, rest) = self.buf.split_at_mut(self.head);
        let (data, tail) = rest.split_at_mut(k);
        let mut all = [buffer(SECBUFFER_STREAM_HEADER, head), buffer(SECBUFFER_DATA, data), buffer(SECBUFFER_STREAM_TRAILER, tail), buffer(SECBUFFER_EMPTY, &mut [])];
        let d = desc(&mut all);
        let code = unsafe { EncryptMessage(&self.ctx.0, 0, &d, 0) };
        if code != SEC_E_OK {
            return Err(Error::from_raw_os_error(code.0));
        }
        let n: usize = all[..3].iter().map(|b| b.cbBuffer as usize).sum();
        self.sock.write_all(&self.buf[..n])?;
        Ok(k)
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}
impl Writer {
    /// Nothing more comes from us; wait until the other one has read it all, but not for ever.
    pub fn end(&self) {
        let _ = self.sock.shutdown(Shutdown::Write);
        let _ = self.sock.set_read_timeout(Some(GREETING));
        let mut b = [0u8; 512];
        let end = Instant::now() + GREETING;
        while (&self.sock).read(&mut b).is_ok_and(|n| n > 0) && Instant::now() < end {}
    }
    pub fn socket(&self) -> Result<TcpStream> {
        self.sock.try_clone()
    }
}
impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        while self.at == self.plain.len() {
            if self.n > 0 {
                let mut all = [buffer(SECBUFFER_DATA, &mut self.raw[..self.n]), buffer(SECBUFFER_EMPTY, &mut []), buffer(SECBUFFER_EMPTY, &mut []), buffer(SECBUFFER_EMPTY, &mut [])];
                let d = desc(&mut all);
                let code: HRESULT = unsafe { DecryptMessage(&self.ctx.0, &d, 0, None) };
                if code == SEC_I_CONTEXT_EXPIRED {
                    return Ok(0);
                }
                if code == SEC_E_OK {
                    self.plain.clear();
                    self.at = 0;
                    if let Some(b) = all.iter().find(|b| b.BufferType == SECBUFFER_DATA && b.cbBuffer > 0) {
                        // It was opened where it lay.
                        self.plain.extend_from_slice(unsafe { std::slice::from_raw_parts(b.pvBuffer as *const u8, b.cbBuffer as usize) });
                    }
                    let extra = all.iter().find(|b| b.BufferType == SECBUFFER_EXTRA).map_or(0, |b| b.cbBuffer as usize);
                    self.raw.copy_within(self.n - extra..self.n, 0);
                    self.n = extra;
                    continue;
                }
                if code != SEC_E_INCOMPLETE_MESSAGE {
                    // Also when it wants to begin anew: nobody has a reason to.
                    return Err(Error::from_raw_os_error(code.0));
                }
            }
            if self.n == self.raw.len() {
                if self.n > 64 << 10 {
                    return Err(lost("too long"));
                }
                self.raw.resize(self.n * 2, 0);
            }
            let got = self.sock.read(&mut self.raw[self.n..])?;
            if got == 0 {
                return Ok(0);
            }
            self.n += got;
        }
        let k = out.len().min(self.plain.len() - self.at);
        out[..k].copy_from_slice(&self.plain[self.at..self.at + k]);
        self.at += k;
        Ok(k)
    }
}
impl Reader {
    pub fn patience(&self, t: Option<Duration>) -> Result<()> {
        self.sock.set_read_timeout(t)
    }
    /// The next line, without its end. `None`: it is over.
    pub fn line(&mut self, most: usize) -> Result<Option<Vec<u8>>> {
        let mut v = vec![];
        loop {
            if let Some(i) = self.plain[self.at..].iter().position(|b| *b == b'\n') {
                v.extend_from_slice(&self.plain[self.at..self.at + i]);
                self.at += i + 1;
                return if v.len() > most { Err(lost("too long a line")) } else { Ok(Some(v)) };
            }
            v.extend_from_slice(&self.plain[self.at..]);
            self.at = self.plain.len();
            if v.len() > most {
                return Err(lost("too long a line"));
            }
            let mut one = [0u8; 1];
            if self.read(&mut one)? == 0 {
                return Ok(None);
            }
            // That one is looked at with the others.
            self.at -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn two_talk_and_know_who_it_was() {
        let ids = ["a".repeat(32), "b".repeat(32)];
        let made: Vec<_> = ids.iter().map(|i| Own::make(i).unwrap()).collect();
        // It is the same one after a restart.
        let b = Own::load(&ids[1], &made[1].1).unwrap();
        assert_eq!(inside(&made[0].1).unwrap().1, ids[0]);
        assert_ne!(inside(&made[0].1).unwrap().0, inside(&made[1].1).unwrap().0);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let long: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8 + 1).filter(|b| *b != b'\n').collect();
        let sent = long.clone();
        let t = std::thread::spawn(move || {
            let (mut r, mut w, who) = open(TcpStream::connect(to).unwrap(), &b, false).unwrap();
            w.write_all(b"hello\nand this\n").unwrap();
            w.write_all(&sent).unwrap();
            w.write_all(b"\n").unwrap();
            assert_eq!(r.line(100).unwrap().unwrap(), b"yes");
            w.end();
            who
        });
        let (mut r, mut w, who) = open(l.accept().unwrap().0, &made[0].0, true).unwrap();
        assert_eq!(who, made[1].1);
        assert_eq!(r.line(100).unwrap().unwrap(), b"hello");
        assert_eq!(r.line(100).unwrap().unwrap(), b"and this");
        assert!(r.line(1 << 20).unwrap().unwrap() == long);
        w.write_all(b"yes\n").unwrap();
        assert_eq!(r.line(100).unwrap(), None);
        drop((r, w));
        assert_eq!(t.join().unwrap(), made[0].1);
        ids.iter().for_each(|i| forget(i));
        assert!(Own::load(&ids[1], &made[1].1).is_err());
    }
    #[test]
    fn a_stranger_who_talks_nonsense_gets_nothing() {
        let id = "c".repeat(32);
        let (own, _) = Own::make(&id).unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let t = std::thread::spawn(move || TcpStream::connect(to).unwrap().write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap());
        assert!(open(l.accept().unwrap().0, &own, true).is_err());
        t.join().unwrap();
        forget(&id);
    }
}

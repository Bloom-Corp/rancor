//! Recording what is said and heard. While it goes on everything lies on the disk as it came, so nothing is lost if the
//! power goes; afterwards it is made small.
use crate::film::{add_sound, clock, write_sound, Ear};
use rancor_core::film::{Row, RATE};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

/// Files of this kind are being recorded, or were when the power went.
pub const RAW: &str = "recording";
const HEAD: u64 = 44;

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// How loud it was in the last moment, from 0 to 1, and how many seconds there are now.
    Level(f32, f64),
    /// There is nothing to listen to, or Windows does not let us.
    Deaf(bool),
    /// It lies there, made small.
    Done(String),
    Failed,
}
#[derive(Default)]
struct Hands {
    stop: AtomicBool,
    pause: AtomicBool,
}
/// It goes on as long as this lives.
pub struct Recorder(Arc<Hands>);
impl Recorder {
    /// `path` without an ending. `mic`: what the microphone hears; `sound`: what the computer plays.
    pub fn start(path: &str, mic: bool, sound: bool, tell: impl Fn(Heard) + Send + 'static) -> Recorder {
        let h: Arc<Hands> = Arc::default();
        let (mine, path) = (h.clone(), path.to_string());
        crate::util::thread("voice", move || {
            let raw = format!("{path}.{RAW}");
            match listen(&raw, mic, sound, &mine, &tell) {
                Ok(()) => match shrink(&raw, &format!("{path}.m4a")) {
                    Ok(()) => tell(Heard::Done(format!("{path}.m4a"))),
                    Err(_) => tell(Heard::Failed),
                },
                Err(e) => {
                    let _ = std::fs::remove_file(&raw);
                    tell(Heard::Deaf(e.code() == windows::Win32::Foundation::E_ACCESSDENIED));
                }
            }
        });
        Recorder(h)
    }
    pub fn pause(&self, on: bool) {
        self.0.pause.store(on, Relaxed);
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

fn head(bytes: u32) -> Vec<u8> {
    let mut v = vec![];
    let rate = RATE as u32;
    v.extend(b"RIFF");
    v.extend((bytes + HEAD as u32 - 8).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(rate.to_le_bytes());
    v.extend((rate * 4).to_le_bytes());
    v.extend(4u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(bytes.to_le_bytes());
    v
}
/// For trials: nobody's microphone is opened, but there is something to see.
fn pretend(t: f64) -> f32 {
    let slow = ((t * 1.3).sin() * (t * 0.37).cos()).abs() * (0.35 + 0.65 * (t * 5.1).sin().abs());
    (slow * 0.8 * (t * 220.0 * std::f64::consts::TAU).sin()) as f32
}
fn listen(raw: &str, mic: bool, sound: bool, h: &Hands, tell: &dyn Fn(Heard)) -> Result<()> {
    let trial = std::env::var_os("RANCOR_TEST").is_some();
    let mut ears: Vec<Option<Ear>> = vec![];
    if !trial {
        let mut why = None;
        for (_, mic) in [(sound, false), (mic, true)].into_iter().filter(|e| e.0) {
            match Ear::new(mic) {
                Ok(e) => ears.push(Some(e)),
                Err(e) => why = Some(e),
            }
        }
        if ears.is_empty() {
            return Err(why.unwrap_or(Error::empty()));
        }
    }
    let mut f = File::create(raw)?;
    f.write_all(&head(0))?;
    let begin = clock();
    let mut row = Row::new(if trial { 1 } else { ears.len() });
    let (mut n, mut told, mut kept, mut made) = (0u64, 0u64, begin, 0i64);
    loop {
        std::thread::sleep(Duration::from_millis(40));
        let stopped = h.stop.load(Relaxed);
        let t = clock() - begin;
        for (i, e) in ears.iter_mut().enumerate() {
            if e.as_ref().is_some_and(|x| x.listen(i, begin, &mut row).is_err()) {
                *e = None;
            }
        }
        let late = if stopped { 0 } else { 2_000_000 };
        let to = ((t - late).max(0) as i128 * RATE as i128 / 10_000_000) as i64;
        if trial {
            let v: Vec<[f32; 2]> = (made..to).map(|i| [pretend(i as f64 / RATE as f64); 2]).collect();
            row.add(0, made, &v);
            made = to.max(made);
        }
        let (_, v) = row.take(to);
        if !h.pause.load(Relaxed) && !v.is_empty() {
            let most = v.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            let b: Vec<u8> = v.iter().flat_map(|s| s.to_le_bytes()).collect();
            f.write_all(&b)?;
            n += v.len() as u64 / 2;
            if n - told >= RATE as u64 / 25 {
                told = n;
                tell(Heard::Level(most as f32 / 32768.0, n as f64 / RATE as f64));
            }
        }
        // Every few seconds it is certain to be on the disk.
        if clock() - kept > 30_000_000 {
            kept = clock();
            let _ = f.sync_data();
        }
        if stopped || !trial && ears.iter().all(|e| e.is_none()) {
            break;
        }
    }
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&head((n * 4).min(u32::MAX as u64 - HEAD) as u32))?;
    f.sync_all()?;
    Ok(())
}
/// What was recorded as a small file; the large one goes.
pub fn shrink(raw: &str, to: &str) -> Result<()> {
    let mut f = File::open(raw)?;
    f.seek(SeekFrom::Start(HEAD))?;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let mut make = || -> Result<()> {
            let out = MFCreateSinkWriterFromURL(&HSTRING::from(to), None, None)?;
            let s = add_sound(&out)?;
            out.BeginWriting()?;
            let mut b = vec![0u8; RATE as usize * 4];
            let mut at = 0i64;
            loop {
                let mut n = 0;
                while n < b.len() {
                    match f.read(&mut b[n..])? {
                        0 => break,
                        k => n += k,
                    }
                }
                let n = n / 4 * 4;
                if n == 0 {
                    break;
                }
                let v: Vec<i16> = b[..n].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
                write_sound(&out, s, at, &v)?;
                at += n as i64 / 4;
            }
            if at == 0 {
                return Err(MF_E_NO_MORE_TYPES.into());
            }
            out.Finalize()
        };
        let r = make();
        let _ = MFShutdown();
        if r.is_err() {
            let _ = std::fs::remove_file(to);
        } else {
            drop(f);
            let _ = std::fs::remove_file(raw);
        }
        r
    }
}
/// Those that were being recorded when the power went are made small now. Answers how many.
pub fn rescue(dir: &Path) -> usize {
    let Ok(v) = std::fs::read_dir(dir) else { return 0 };
    v.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == RAW))
        // Whoever is recording into it does not let us have it alone.
        .filter(|p| {
            use std::os::windows::fs::OpenOptionsExt;
            File::options().read(true).write(true).share_mode(0).open(p).is_ok()
        })
        .filter(|p| shrink(&p.to_string_lossy(), &p.with_extension("m4a").to_string_lossy()).is_ok())
        .count()
}
/// How loud a file is along its length, in this many parts, and how many seconds it is long.
pub fn peaks(path: &str, parts: usize) -> Result<(Vec<f32>, f64)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let read = || -> Result<(Vec<f32>, f64)> {
            let r = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
            let s = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let want = MFCreateMediaType()?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            want.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            r.SetCurrentMediaType(s, None, &want)?;
            let is = r.GetCurrentMediaType(s)?;
            let all = (is.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? * is.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?).max(20) as usize;
            // A value for each twentieth of a second, and those put together at the end.
            let step = all / 20;
            let (mut v, mut most, mut n) = (vec![], 0u16, 0usize);
            loop {
                let (mut flags, mut sample) = (0, None);
                r.ReadSample(s, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if let Some(x) = sample {
                    let b = x.ConvertToContiguousBuffer()?;
                    let (mut p, mut len) = (std::ptr::null_mut(), 0);
                    b.Lock(&mut p, None, Some(&mut len))?;
                    for q in std::slice::from_raw_parts(p as *const i16, len as usize / 2) {
                        most = most.max(q.unsigned_abs());
                        n += 1;
                        if n.is_multiple_of(step) {
                            v.push(std::mem::take(&mut most) as f32 / 32768.0);
                        }
                    }
                    b.Unlock()?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            let secs = n as f64 / all as f64;
            Ok((fold(&v, parts), secs))
        };
        let r = read();
        let _ = MFShutdown();
        r
    }
}
/// The loudest of each part.
pub fn fold(v: &[f32], parts: usize) -> Vec<f32> {
    if v.len() <= parts {
        return v.to_vec();
    }
    (0..parts).map(|i| v[i * v.len() / parts..((i + 1) * v.len() / parts).max(i * v.len() / parts + 1)].iter().copied().fold(0.0, f32::max)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_recording_survives_the_power_going() {
        let dir = std::env::temp_dir().join(format!("rancor-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join(format!("a.{RAW}"));
        // Two seconds, the second of them loud, and a head that was never finished.
        let mut b = head(0);
        for i in 0..RATE * 2 {
            let v = if i < RATE { 0.05 } else { 0.7 } * (i as f32 * 0.05).sin();
            let s = ((v * 32767.0) as i16).to_le_bytes();
            b.extend([s, s].concat());
        }
        std::fs::write(&raw, &b).unwrap();
        assert_eq!(rescue(&dir), 1);
        assert!(!raw.exists());
        let (v, secs) = peaks(&dir.join("a.m4a").to_string_lossy(), 10).unwrap();
        assert!((secs - 2.0).abs() < 0.15, "{secs}");
        assert!(v.len() == 10 && v[2] < 0.15 && v[8] > 0.5, "{v:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

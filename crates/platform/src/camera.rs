//! What the camera sees, for a look in the mirror. Nothing is recorded or kept; the pictures go
//! straight to the screen.
use std::sync::mpsc::{channel, Sender};
use windows::core::{Interface, Result, HSTRING};
use windows::Media::Capture::Frames::{MediaFrameFormat, MediaFrameSource, MediaFrameSourceGroup, MediaFrameSourceKind};
use windows::Media::Capture::{MediaCapture, MediaCaptureInitializationSettings, MediaCaptureSharingMode, MediaStreamType, StreamingCaptureMode};
use windows::Media::Core::MediaSource;
use windows::Media::MediaProperties::{ImageEncodingProperties, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Playback::MediaPlayer;
use windows::Win32::Foundation::E_ACCESSDENIED;

/// On for as long as this lives.
pub struct Camera {
    pub player: MediaPlayer,
    _on: Sender<()>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Why {
    None,
    Denied,
    /// Somebody else uses it.
    Busy,
}

impl Camera {
    /// Switches it on, which takes a moment. The thread that did it also switches it off.
    pub fn open(tell: impl FnOnce(std::result::Result<Camera, Why>) + Send + 'static) {
        crate::util::thread("camera", move || {
            // For tests: a film in place of whoever sits there.
            if let Some(p) = std::env::var_os("RANCOR_CAMERA") {
                let film = || -> Result<MediaPlayer> {
                    let p = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?.join()?;
                    let player = MediaPlayer::new()?;
                    player.SetIsMuted(true)?;
                    player.SetIsLoopingEnabled(true)?;
                    player.SetSource(&MediaSource::CreateFromStorageFile(&p)?.cast::<windows::Media::Playback::IMediaPlaybackSource>()?)?;
                    player.Play()?;
                    Ok(player)
                };
                return tell(film().map(|player| Camera { player, _on: channel().0 }).map_err(|_| Why::None));
            }
            let it = find().and_then(|f| f.map(|(group, id)| start(&group, &id)).transpose());
            let (player, capture) = match it {
                Ok(Some(x)) => x,
                Err(e) if e.code() == E_ACCESSDENIED => return tell(Err(Why::Denied)),
                _ => return tell(Err(Why::None)),
            };
            let (on, off) = channel();
            tell(Ok(Camera { player: player.clone(), _on: on }));
            let _ = off.recv();
            // Its light goes out only once both are closed.
            let _ = player.Close();
            let _ = capture.Close();
        });
    }
}

/// The first camera with colours. Those for face recognition have none.
pub fn find() -> Result<Option<(MediaFrameSourceGroup, HSTRING)>> {
    for g in MediaFrameSourceGroup::FindAllAsync()?.join()? {
        for i in g.SourceInfos()? {
            let shows = matches!(i.MediaStreamType()?, MediaStreamType::VideoPreview | MediaStreamType::VideoRecord);
            if shows && i.SourceKind()? == MediaFrameSourceKind::Color {
                return Ok(Some((g, i.Id()?)));
            }
        }
    }
    Ok(None)
}
fn start(group: &MediaFrameSourceGroup, id: &HSTRING) -> Result<(MediaPlayer, MediaCapture)> {
    let s = MediaCaptureInitializationSettings::new()?;
    s.SetSourceGroup(group)?;
    // Whoever is in a call keeps the camera; and without the microphone.
    s.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
    s.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    let capture = MediaCapture::new()?;
    capture.InitializeWithSettingsAsync(&s)?.join()?;
    let source = MediaSource::CreateFromMediaFrameSource(&capture.FrameSources()?.Lookup(id)?)?;
    let player = MediaPlayer::new()?;
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetIsMuted(true)?;
    player.SetRealTimePlayback(true)?;
    player.SetSource(&source.cast::<windows::Media::Playback::IMediaPlaybackSource>()?)?;
    player.Play()?;
    Ok((player, capture))
}

/// A camera to take pictures and films with. It is on for as long as this lives.
pub struct Lens {
    pub player: MediaPlayer,
    /// How large the picture is.
    pub size: (f32, f32),
    capture: Option<MediaCapture>,
    /// It hears, too.
    pub hears: bool,
    source: HSTRING,
    _on: Sender<()>,
}
unsafe impl Send for Lens {}
/// Windows lets these be used from any thread; Rust cannot know.
struct Any<T>(T);
unsafe impl<T> Send for Any<T> {}
impl<T> Any<T> {
    fn get(self) -> T {
        self.0
    }
}
fn trial() -> Option<String> {
    std::env::var("RANCOR_CAMERA").ok().map(|p| p.replace('/', "\\"))
}
/// All cameras with colours: what Windows knows them by, and what they are called.
pub fn all() -> Vec<(String, String)> {
    if trial().is_some() {
        return vec![("a".into(), "Camera one".into()), ("b".into(), "Camera two".into())];
    }
    let get = || -> Result<Vec<(String, String)>> {
        let mut v = vec![];
        for g in MediaFrameSourceGroup::FindAllAsync()?.join()? {
            if colours(&g)?.is_some() {
                v.push((g.Id()?.to_string(), g.DisplayName()?.to_string()));
            }
        }
        Ok(v)
    };
    get().unwrap_or_default()
}
fn colours(g: &MediaFrameSourceGroup) -> Result<Option<HSTRING>> {
    for i in g.SourceInfos()? {
        if matches!(i.MediaStreamType()?, MediaStreamType::VideoPreview | MediaStreamType::VideoRecord) && i.SourceKind()? == MediaFrameSourceKind::Color {
            return Ok(Some(i.Id()?));
        }
    }
    Ok(None)
}
impl Lens {
    /// Switch it on, which takes a moment: this one, or the first there is. `still`: for photos, so as sharp as it can be.
    pub fn open(which: Option<String>, still: bool, tell: impl FnOnce(std::result::Result<Lens, Why>) + Send + 'static) {
        if trial().is_some() {
            return Camera::open(move |c| tell(c.map(|c| Lens { size: (1280.0, 720.0), player: c.player.clone(), capture: None, hears: true, source: HSTRING::new(), _on: c._on.clone() })));
        }
        crate::util::thread("camera", move || {
            let groups = || MediaFrameSourceGroup::FindAllAsync()?.join();
            let of = |w: Option<&str>| -> Result<Option<(MediaFrameSourceGroup, HSTRING)>> {
                for g in groups()? {
                    if w.is_none_or(|w| g.Id().is_ok_and(|i| i.to_string() == w)) {
                        if let Some(i) = colours(&g)? {
                            return Ok(Some((g, i)));
                        }
                    }
                }
                Ok(None)
            };
            let found = of(which.as_deref()).ok().flatten().or_else(|| of(None).ok().flatten());
            let Some((group, id)) = found else { return tell(Err(Why::None)) };
            let begin = |hears: bool| -> Result<(MediaPlayer, MediaCapture)> {
                let s = MediaCaptureInitializationSettings::new()?;
                s.SetSourceGroup(&group)?;
                s.SetSharingMode(MediaCaptureSharingMode::ExclusiveControl)?;
                s.SetStreamingCaptureMode(if hears { StreamingCaptureMode::AudioAndVideo } else { StreamingCaptureMode::Video })?;
                let c = MediaCapture::new()?;
                c.InitializeWithSettingsAsync(&s)?.join()?;
                let from = c.FrameSources()?.Lookup(&id)?;
                sharpen(&from, still);
                let player = MediaPlayer::new()?;
                player.CommandManager()?.SetIsEnabled(false)?;
                player.SetIsMuted(true)?;
                player.SetRealTimePlayback(true)?;
                player.SetSource(&MediaSource::CreateFromMediaFrameSource(&from)?.cast::<windows::Media::Playback::IMediaPlaybackSource>()?)?;
                player.Play()?;
                Ok((player, c))
            };
            // Without a microphone, or when it is not allowed, there are still pictures. Photos do not need one at all.
            let (r, hears) = match begin(!still) {
                Ok(x) => (Ok(x), !still),
                Err(_) if !still => (begin(false), false),
                Err(e) => (Err(e), false),
            };
            let (player, capture) = match r {
                Ok(x) => x,
                Err(e) if e.code() == E_ACCESSDENIED => return tell(Err(Why::Denied)),
                Err(_) => return tell(Err(Why::Busy)),
            };
            let size = capture.FrameSources().and_then(|s| s.Lookup(&id)).and_then(|s| s.CurrentFormat()).and_then(|f| f.VideoFormat()).and_then(|f| Ok((f.Width()? as f32, f.Height()? as f32)));
            let (on, off) = channel();
            tell(Ok(Lens { player: player.clone(), size: size.unwrap_or((1280.0, 720.0)), capture: Some(capture.clone()), hears, source: id, _on: on }));
            let _ = off.recv();
            // Its light goes out only once both are closed.
            let _ = player.Close();
            let _ = capture.Close();
        });
    }
    /// Take a picture. Answers where it is.
    pub fn photo(&self, path: &str, tell: impl FnOnce(Option<String>) + Send + 'static) {
        let (c, path) = (Any(self.capture.clone()), path.to_string());
        crate::util::thread("photo", move || {
            let c = c.get();
            let take = || -> Result<String> {
                match &c {
                    Some(c) => {
                        let f = file(&path)?;
                        c.CapturePhotoToStorageFileAsync(&ImageEncodingProperties::CreateJpeg()?, &f)?.join()?;
                        Ok(f.Path()?.to_string())
                    }
                    None => {
                        let p = crate::apps::thumbnail(&trial().unwrap_or_default(), 1280).ok_or(windows::core::Error::empty())?;
                        std::fs::write(&path, crate::image::jpeg_at(&p, 0.9)?)?;
                        Ok(path.clone())
                    }
                }
            };
            tell(take().ok());
        });
    }
    /// Begin a film.
    pub fn film(&self, path: &str, tell: impl FnOnce(bool) + Send + 'static) {
        let (c, path) = (Any(self.capture.clone()), path.to_string());
        crate::util::thread("film", move || {
            let c = c.get();
            let take = || -> Result<()> {
                match &c {
                    Some(c) => c.StartRecordToStorageFileAsync(&MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto)?, &file(&path)?)?.join(),
                    None => Ok(std::fs::copy(trial().unwrap_or_default(), &path).map(|_| ())?),
                }
            };
            tell(take().is_ok());
        });
    }
    /// The film is over. It takes a moment until it can be watched.
    pub fn cut(&self, tell: impl FnOnce(bool) + Send + 'static) {
        let c = Any(self.capture.clone());
        crate::util::thread("film", move || tell(c.get().is_none_or(|c| c.StopRecordAsync().and_then(|a| a.join()).is_ok())));
    }
    /// For photos the most dots, for films enough of them each second.
    pub fn tune(&self, still: bool) {
        if let Some(s) = self.capture.as_ref().and_then(|c| c.FrameSources().ok()?.Lookup(&self.source).ok()) {
            let s = Any(s);
            crate::util::thread("lens", move || sharpen(&s.get(), still));
        }
    }
}
fn file(path: &str) -> Result<windows::Storage::StorageFile> {
    let path = path.replace('/', "\\");
    let (d, n) = path.rsplit_once('\\').unwrap_or(("", &path));
    windows::Storage::StorageFolder::GetFolderFromPathAsync(&HSTRING::from(d))?.join()?.CreateFileAsync(&HSTRING::from(n), windows::Storage::CreationCollisionOption::GenerateUniqueName)?.join()
}
fn sharpen(s: &MediaFrameSource, still: bool) {
    let set = || -> Result<()> {
        let mut best: Option<(u64, MediaFrameFormat)> = None;
        for f in s.SupportedFormats()? {
            let (v, r) = (f.VideoFormat()?, f.FrameRate()?);
            let (w, h) = (v.Width()? as u64, v.Height()? as u64);
            let fps = r.Numerator()? as f64 / r.Denominator()?.max(1) as f64;
            let worth = if still {
                w * h * 2 + (fps > 14.0) as u64
            } else if fps > 23.0 && fps < 31.0 && h <= 1080 {
                w * h
            } else {
                0
            };
            if worth > 0 && best.as_ref().is_none_or(|b| worth > b.0) {
                best = Some((worth, f));
            }
        }
        match best {
            Some((_, f)) => s.SetFormatAsync(&f)?.join(),
            None => Ok(()),
        }
    };
    let _ = set();
}

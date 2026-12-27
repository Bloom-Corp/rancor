//! Playing songs and films. What comes next is opened early, so that there is no gap between two songs.
use crate::image;
use std::sync::Arc;
use windows::core::*;
use windows::Foundation::{Size, TimeSpan, TypedEventHandler};
use windows::Media::Core::*;
use windows::Media::MediaPlaybackType;
use windows::Media::Playback::*;
use windows::Storage::StorageFile;
use windows::Storage::Streams::*;
use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush, Compositor};

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// The next one has begun, or all of it is over: in what was started as this one.
    Moved(u32),
    /// The last one is over.
    Ended,
    /// It plays, or waits; or its length is known now.
    State,
    /// This one cannot be played.
    Failed(u32),
    /// Somebody pressed a key for it, in the bar or on headphones.
    Next,
    Prev,
    /// Words of the film, or none.
    Words(Option<String>),
}
/// What others are told about it.
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub film: bool,
    /// A file whose picture is its cover.
    pub cover: String,
}
/// Something that is ready to be played.
#[derive(Clone, PartialEq)]
pub struct Ready(MediaPlaybackItem);
unsafe impl Send for Ready {}

fn stream(b: &[u8]) -> Result<InMemoryRandomAccessStream> {
    let s = InMemoryRandomAccessStream::new()?;
    let w = DataWriter::CreateDataWriter(&s)?;
    w.WriteBytes(b)?;
    w.StoreAsync()?.join()?;
    w.DetachStream()?;
    s.Seek(0)?;
    Ok(s)
}
/// Open a file. This takes a while.
pub fn ready(path: &str, c: &Card) -> Result<Ready> {
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.replace('/', "\\")))?.join()?;
    let i = MediaPlaybackItem::Create(&MediaSource::CreateFromStorageFile(&f)?)?;
    let p = i.GetDisplayProperties()?;
    p.SetType(if c.film { MediaPlaybackType::Video } else { MediaPlaybackType::Music })?;
    if c.film {
        p.VideoProperties()?.SetTitle(&HSTRING::from(&c.title))?;
    } else {
        let m = p.MusicProperties()?;
        m.SetTitle(&HSTRING::from(&c.title))?;
        m.SetArtist(&HSTRING::from(&c.artist))?;
        m.SetAlbumTitle(&HSTRING::from(&c.album))?;
    }
    let cover = crate::apps::thumbnail(&c.cover, 400).and_then(|p| image::jpeg_at(&image::on_paper(&p), 0.9).ok());
    if let Some(s) = cover.and_then(|b| stream(&b).ok()) {
        p.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&s)?)?;
    }
    i.ApplyDisplayProperties(&p)?;
    Ok(Ready(i))
}

type Tell = Arc<dyn Fn(Heard) + Send + Sync>;
pub struct Engine {
    pub player: MediaPlayer,
    list: Option<MediaPlaybackList>,
    now: Option<Ready>,
    next: Option<Ready>,
    turn: u32,
    tell: Tell,
    film: Option<MediaPlayerSurface>,
}
impl Engine {
    pub fn new(tell: impl Fn(Heard) + Send + Sync + 'static) -> Result<Engine> {
        let tell: Tell = Arc::new(tell);
        let player = MediaPlayer::new()?;
        player.SetAutoPlay(false)?;
        let m = player.CommandManager()?;
        if std::env::var_os("RANCOR_TEST").is_some() {
            // A trial is neither heard nor seen by anybody.
            player.SetIsMuted(true)?;
            m.SetIsEnabled(false)?;
        }
        m.NextBehavior()?.SetEnablingRule(MediaCommandEnablingRule::Always)?;
        m.PreviousBehavior()?.SetEnablingRule(MediaCommandEnablingRule::Always)?;
        let t = tell.clone();
        m.NextReceived(&TypedEventHandler::new(move |_, a: Ref<MediaPlaybackCommandManagerNextReceivedEventArgs>| {
            t(Heard::Next);
            a.ok()?.SetHandled(true)
        }))?;
        let t = tell.clone();
        m.PreviousReceived(&TypedEventHandler::new(move |_, a: Ref<MediaPlaybackCommandManagerPreviousReceivedEventArgs>| {
            t(Heard::Prev);
            a.ok()?.SetHandled(true)
        }))?;
        let t = tell.clone();
        player.PlaybackSession()?.PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
            t(Heard::State);
            Ok(())
        }))?;
        let t = tell.clone();
        player.MediaOpened(&TypedEventHandler::new(move |_, _| {
            t(Heard::State);
            Ok(())
        }))?;
        let t = tell.clone();
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            t(Heard::Ended);
            Ok(())
        }))?;
        Ok(Engine { player, list: None, now: None, next: None, turn: 0, tell, film: None })
    }
    /// Play this, from a moment on.
    pub fn start(&mut self, r: Ready, at: f64, play: bool) -> Result<()> {
        let l = MediaPlaybackList::new()?;
        l.SetAutoRepeatEnabled(false)?;
        self.turn += 1;
        let turn = self.turn;
        let (t, first) = (self.tell.clone(), r.clone());
        l.CurrentItemChanged(&TypedEventHandler::new(move |_, a: Ref<CurrentMediaPlaybackItemChangedEventArgs>| {
            if a.ok()?.NewItem().ok().map(Ready) != Some(first.clone()) {
                t(Heard::Moved(turn));
            }
            Ok(())
        }))?;
        let t = self.tell.clone();
        l.ItemFailed(&TypedEventHandler::new(move |_, _| {
            t(Heard::Failed(turn));
            Ok(())
        }))?;
        l.Items()?.Append(&r.0)?;
        self.player.SetSource(&l)?;
        if at > 0.5 {
            self.seek(at)?;
        }
        if play {
            self.player.Play()?;
        }
        (self.list, self.now, self.next) = (Some(l), Some(r), None);
        Ok(())
    }
    /// This comes after what plays now.
    pub fn follow(&mut self, r: Option<Ready>) -> Result<()> {
        let Some(l) = &self.list else { return Ok(()) };
        let v = l.Items()?;
        if let Some(old) = self.next.take() {
            let mut i = 0;
            if v.IndexOf(&old.0, &mut i)? {
                v.RemoveAt(i)?;
            }
        }
        if let Some(r) = r {
            v.Append(&r.0)?;
            self.next = Some(r);
        }
        Ok(())
    }
    /// Has it gone on to the next one? What is over goes.
    pub fn moved(&mut self) -> bool {
        let Some(l) = &self.list else { return false };
        let now = l.CurrentItem().ok().map(Ready);
        if now.is_none() || now != self.next {
            return false;
        }
        self.now = self.next.take();
        if let Ok(v) = l.Items() {
            let _ = v.RemoveAt(0);
        }
        true
    }
    pub fn stop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.SetSource(None);
        (self.list, self.now, self.next) = (None, None, None);
    }
    /// Is this about what plays now?
    pub fn is(&self, turn: u32) -> bool {
        self.turn == turn && self.now.is_some()
    }
    pub fn has(&self) -> bool {
        self.now.is_some()
    }
    pub fn play(&self, on: bool) {
        let _ = if on { self.player.Play() } else { self.player.Pause() };
    }
    pub fn playing(&self) -> bool {
        self.player.PlaybackSession().and_then(|s| s.PlaybackState()).is_ok_and(|s| matches!(s, MediaPlaybackState::Playing | MediaPlaybackState::Buffering | MediaPlaybackState::Opening))
    }
    /// Where it is and how long it is, in seconds.
    pub fn at(&self) -> (f64, f64) {
        let s = |t: Result<TimeSpan>| t.map_or(0.0, |t| t.Duration as f64 / 1e7);
        self.player.PlaybackSession().map_or((0.0, 0.0), |p| (s(p.Position()), s(p.NaturalDuration())))
    }
    pub fn seek(&self, to: f64) -> Result<()> {
        self.player.PlaybackSession()?.SetPosition(TimeSpan { Duration: (to.max(0.0) * 1e7) as i64 })
    }
    pub fn speed(&self, by: f64) -> Result<()> {
        self.player.PlaybackSession()?.SetPlaybackRate(by)
    }
    pub fn loud(&self, v: f64) -> Result<()> {
        self.player.SetVolume(v.clamp(0.0, 1.0))
    }
    /// The picture of a film.
    pub fn picture(&mut self, c: &Compositor) -> Result<CompositionSurfaceBrush> {
        let f = self.player.GetSurface(c)?;
        let b = c.CreateSurfaceBrushWithSurface(&f.CompositionSurface()?)?;
        b.SetStretch(CompositionStretch::Uniform)?;
        self.film = Some(f);
        Ok(b)
    }
    pub fn no_picture(&mut self) {
        self.film = None;
    }
    /// How large the picture is in the file.
    pub fn size(&self) -> (f32, f32) {
        self.player.PlaybackSession().map_or((0.0, 0.0), |s| (s.NaturalVideoWidth().unwrap_or(0) as f32, s.NaturalVideoHeight().unwrap_or(0) as f32))
    }
    /// How large it is painted, in pixels.
    pub fn sized(&self, w: f32, h: f32) -> Result<()> {
        self.player.SetSurfaceSize(Size { Width: w, Height: h })
    }
    /// The languages it speaks, and which one is heard.
    pub fn voices(&self) -> (Vec<String>, usize) {
        let get = || -> Result<(Vec<String>, usize)> {
            let v = self.now.as_ref().ok_or(Error::empty())?.0.AudioTracks()?;
            let names = (&v).into_iter().map(|t| name(t.Label(), t.Language())).collect();
            Ok((names, v.SelectedIndex()?.max(0) as usize))
        };
        get().unwrap_or_default()
    }
    pub fn voice(&self, i: usize) -> Result<()> {
        self.now.as_ref().map_or(Ok(()), |n| n.0.AudioTracks()?.SetSelectedIndex(i as i32))
    }
    /// The words that are in the film itself, by language.
    pub fn words(&self) -> Vec<String> {
        let get = || -> Result<Vec<String>> {
            let v = self.now.as_ref().ok_or(Error::empty())?.0.TimedMetadataTracks()?;
            Ok(v.into_iter().map(|t| name(t.Label(), t.Language())).collect())
        };
        get().unwrap_or_default()
    }
    /// Tell which of them are said, or none.
    pub fn read(&self, which: Option<usize>) -> Result<()> {
        let Some(n) = &self.now else { return Ok(()) };
        let v = n.0.TimedMetadataTracks()?;
        for (i, t) in (&v).into_iter().enumerate() {
            let on = Some(i) == which;
            v.SetPresentationMode(i as u32, if on { TimedMetadataTrackPresentationMode::ApplicationPresented } else { TimedMetadataTrackPresentationMode::Disabled })?;
            if on {
                let tell = self.tell.clone();
                t.CueEntered(&TypedEventHandler::new(move |_, a: Ref<MediaCueEventArgs>| {
                    let c: TimedTextCue = a.ok()?.Cue()?.cast()?;
                    let l: Vec<String> = c.Lines()?.into_iter().filter_map(|l| l.Text().ok()).map(|s| s.to_string()).collect();
                    tell(Heard::Words(Some(l.join("\n"))));
                    Ok(())
                }))?;
                let tell = self.tell.clone();
                t.CueExited(&TypedEventHandler::new(move |t: Ref<TimedMetadataTrack>, _| {
                    // Two people may speak one after the other without a pause.
                    if t.ok()?.ActiveCues()?.Size()? == 0 {
                        tell(Heard::Words(None));
                    }
                    Ok(())
                }))?;
            }
        }
        Ok(())
    }
}
fn name(label: Result<HSTRING>, language: Result<HSTRING>) -> String {
    let (a, b) = (label.unwrap_or_default().to_string(), language.unwrap_or_default());
    let l = crate::library::tongue(&b.to_string());
    match (a.is_empty(), l.is_empty()) {
        (true, _) => l,
        (_, true) => a,
        _ => format!("{l}, {a}"),
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
        let _ = self.player.Close();
    }
}
/// The screen stays on as long as a film plays.
pub fn awake(on: bool) {
    use windows::Win32::System::Power::*;
    unsafe {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
    }
}

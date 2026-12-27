//! A look at a file without opening it: pictures, documents, code, films, music, and a few facts
//! about everything else.
use super::ink::{Do, Ink};
use super::kit::size as bytes;
use super::kit::{self, capsule, glyph, spot, style, Lights, Pane};
use super::leaf::{self, Leaf};
use super::reel::{self, Reel};
use super::scroll::Scroll;
use super::win::{self, Button, Ev, Stage};
use super::{art, Env, Wish};
use crate::craft::{self, Craft};
use crate::ui::{g, Role};
use crate::uia::{self, Group};
use crate::win::{capture, held};
use rancor_compose::glass::{fade, go, scale};
use rancor_compose::painter::Heard;
use rancor_compose::parts::{behind, Frame, Frost};
use rancor_compose::{Align, Bitmap, Layer, Painter, Run, TextStyle};
use rancor_core::color::{rgb, Color, Palette};
use rancor_core::colouring::{self, Inside, Tint, Tongue};
use rancor_core::edit::TextBox;
use rancor_core::i18n::{plural, tr};
use rancor_core::listing::{self, extension, when, By, Item, Kind, Order, Step};
use rancor_core::markdown::{self, Block, Line};
use rancor_core::media;
use rancor_core::words::Words;
use rancor_core::{date, rect, Rect};
use rancor_motion::Spring;
use rancor_platform::image::{self, Pixels};
use rancor_platform::pdf::Said;
use rancor_platform::{apps, clipboard, folder, paper, util};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{Size, TimeSpan, TypedEventHandler};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::Storage::StorageFile;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{SC_MAXIMIZE, SC_RESTORE};
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const TOP: f32 = 48.0;
/// The longest side of a picture in pixels; more than most screens can show.
const MOST: u32 = 3200;
const CODE: f32 = 12.5;
const LINE: f32 = 18.5;

/// What a thread has found in a file.
enum Found {
    Picture(Pixels, (u32, u32)),
    Svg(Vec<u8>),
    /// What the file of a board says, and the pictures in it.
    Board(String, Vec<(String, Pixels)>),
    Text(Vec<String>, Vec<Vec<(Range<usize>, Tint)>>, bool),
    Rich(Vec<Block>),
    Pdf,
    /// The password that was tried is wrong.
    Locked(bool),
    Media(MediaSource, bool, Option<Pixels>),
    Facts(Option<Pixels>),
}

/// A piece of a Markdown document in its place.
pub(super) struct Laid {
    pub r: Rect,
    what: Block,
    size: f32,
    /// Columns of a table and heights of its rows.
    cols: Vec<f32>,
    rows: Vec<f32>,
}

enum Body {
    Wait,
    Picture {
        /// It goes and grows with everything that is drawn on it.
        holder: ContainerVisual,
        _layer: Layer,
        /// Made of pixels, so it can be drawn on.
        flat: bool,
        /// Pixels painted, and pixels of the file.
        size: (f32, f32),
        real: (u32, u32),
        zoom: f32,
        pan: (f32, f32),
    },
    Text {
        lines: Vec<String>,
        tints: Vec<Vec<(Range<usize>, Tint)>>,
        rows: Vec<(usize, Range<usize>)>,
        numbers: bool,
    },
    Rich {
        blocks: Vec<Block>,
        laid: Vec<Laid>,
    },
    Pdf {
        leaf: Box<Leaf>,
        bar: Pane<Act>,
        float: Pane<Act>,
    },
    /// It has a password, and that is asked for.
    Locked {
        text: TextBox,
        wrong: bool,
    },
    Media {
        player: MediaPlayer,
        _surface: Option<MediaPlayerSurface>,
        /// The film in what brings it closer, in what cuts it off.
        frame: ContainerVisual,
        near: ContainerVisual,
        film: SpriteVisual,
        video: bool,
        size: (f32, f32),
        cover: Option<Rc<Bitmap>>,
        bar: Pane<Act>,
        length: f32,
        at: f32,
        on: bool,
        muted: bool,
    },
    Facts {
        icon: Option<Rc<Bitmap>>,
        weight: Option<(u64, u64, bool)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Shut,
    Big,
    Back,
    Next,
    Open,
    Play,
    Seek,
    Mute,
    /// Copy the text that was found in the picture.
    Text,
    /// Change a film, a sound or the pages of a document.
    Edit,
    Reel(reel::Do),
    Leaf(leaf::Do),
    /// An end of what stays of a film.
    End(bool),
    /// Save it as pictures that move.
    Gif,
    /// Draw on the picture, and what becomes of that.
    Draw,
    Ink(Do),
    Cancel,
    Discard,
    Copy,
    Save,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Press {
    Spot(Act, Rect),
    Pan((f32, f32), (f32, f32)),
    Seek(Rect),
    Bar(f32, f32),
    /// Choosing words.
    Words,
    /// The beginning of what stays of a film, or its end, along this line.
    End(bool, Rect),
}
/// What a file is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Soon {
    Look,
    Draw,
    /// To cover what is private in it.
    Safe,
    Edit,
}

pub struct Look {
    s: Stage,
    pub owner: Option<isize>,
    item: Item,
    page: ContainerVisual,
    leaving: Vec<ContainerVisual>,
    scroll: Scroll,
    /// Painted behind and between what moves: facts, covers.
    still: Layer,
    frost: Frost,
    top: Pane<Act>,
    lights: Lights,
    hover: Frame,
    body: Body,
    turn: u64,
    shown: bool,
    press: Option<Press>,
    over_lights: bool,
    active: bool,
    dirty: bool,
    bars: bool,
    play: bool,
    /// Steps asked for while the folder is still being read, so that quick presses count.
    ahead: Option<i32>,
    ink: Option<Ink>,
    /// The text in the picture, once it was read, and the light on what is chosen of it.
    words: Words,
    marks: Option<ContainerVisual>,
    /// How a film or a sound is being changed.
    reel: Option<Reel>,
    /// The password of a document, once it was right.
    key: String,
    /// Begin with that as soon as it is there.
    soon: Soon,
    /// What was drawn would be lost: ask first. True when the window is to close afterwards.
    asking: Option<bool>,
    saving: bool,
    /// How much of it is saved, and how to stop that.
    done: f32,
    stop: Arc<AtomicBool>,
    /// Something to say instead of the size of the picture.
    word: Option<&'static str>,
    /// What of that has been said aloud.
    told: Option<&'static str>,
    /// What is written on the page, once somebody has it read to them.
    heard: Vec<Heard>,
}

fn seconds(t: TimeSpan) -> f32 {
    t.Duration as f32 / 1e7
}

impl Look {
    pub fn new(e: &mut Env, item: Item, owner: Option<isize>) -> Result<Look> {
        let s = Stage::new(&e.gfx, tr("Preview"), (820.0, 640.0), owner)?;
        let c = &e.gfx.compositor;
        let mut l = Look {
            page: c.CreateContainerVisual()?,
            leaving: vec![],
            scroll: Scroll::new(&e.gfx, e.pal.dark)?,
            still: e.gfx.layer()?,
            frost: Frost::new(&e.gfx, 16.0 * s.scale, Color::BLACK, false)?,
            top: Pane::new(e)?,
            lights: Lights::new(e)?,
            hover: Frame::new(&e.gfx, (1.0, 1.0), 0.0, Color::WHITE)?,
            body: Body::Wait,
            turn: 0,
            shown: false,
            press: None,
            over_lights: false,
            active: true,
            dirty: true,
            bars: true,
            play: false,
            ahead: None,
            ink: None,
            words: Words::default(),
            marks: None,
            reel: None,
            key: String::new(),
            soon: Soon::Look,
            asking: None,
            saving: false,
            done: 0.0,
            stop: Default::default(),
            heard: vec![],
            word: None,
            told: None,
            item: item.clone(),
            owner,
            s,
        };
        l.s.icon();
        l.dress(e)?;
        l.show(e, item)?;
        Ok(l)
    }
    pub fn front(&self) {
        self.s.show();
    }
    pub fn h(&self) -> isize {
        self.s.h
    }
    pub fn is(&self, h: isize, turn: u64) -> bool {
        self.s.h == h && self.turn == turn
    }
    fn dress(&mut self, e: &Env) -> Result<()> {
        let c = &e.pal;
        self.s.dark(c.dark);
        let root = &self.s.root;
        root.Children()?.RemoveAll()?;
        let plate = c.sheet(rgb(0x1a1a1d).alpha(0.88), rgb(0xfdfdfe).alpha(0.96));
        kit::above(root, &behind(&e.gfx, plate, e.clear)?)?;
        kit::above(root, &self.page)?;
        let t = c.sheet(rgb(0x1f1f22).alpha(0.62), rgb(0xfafafc).alpha(0.70));
        self.frost = Frost::new(&e.gfx, 16.0 * self.s.scale, t, e.clear)?;
        self.hover.color(&e.gfx, c.mark(0.08, 0.06))?;
        kit::above(root, &self.frost.visual)?;
        kit::above(root, &self.top.layer.visual)?;
        kit::above(root, &self.hover.visual)?;
        kit::above(root, &self.lights.layer.visual)?;
        self.dirty = true;
        self.bars = true;
        Ok(())
    }
    /// What is in it, for those who cannot see it.
    pub fn read(&self) -> super::Read {
        let k = self.s.scale;
        let name = |a: &Act| match a {
            Act::Ink(super::ink::Do::Tool(t)) => Some(super::ink::named(*t)),
            Act::Ink(super::ink::Do::Color(i)) => Some(super::ink::tone(*i)),
            Act::Ink(super::ink::Do::Width(i)) => Some(super::ink::width(*i)),
            Act::Seek => Some(tr("Position")),
            Act::End(last) => Some(if *last { tr("End of the clip") } else { tr("Start of the clip") }),
            Act::Reel(super::reel::Do::Zoom) => Some(tr("Zoom in here")),
            _ => None,
        };
        let mut v = vec![self.top.read(k, name)];
        let page = rect(0.0, TOP, self.s.w, self.s.hgt - TOP).scale(k);
        let words = |s: String| {
            let mut t = uia::Thing::new(page, self.item.shown(), Role::Field);
            t.text = Some(s);
            Group { things: vec![t], ..Default::default() }
        };
        match &self.body {
            Body::Text { lines, .. } => v.push(words(lines.join("\n"))),
            Body::Rich { .. } => v.push(Group { r: page, heard: self.heard.iter().map(|h| (Heard { r: self.scroll.seen(h.r).scale(k), ..h.clone() }, true)).collect(), ..Default::default() }),
            Body::Locked { .. } => {
                let mut t = uia::Thing::new(page, tr("Password"), Role::Field);
                (t.secret, t.text) = (true, Some(String::new()));
                v.push(Group { things: vec![t], ..Default::default() });
            }
            Body::Pdf { bar, float, .. } => v.extend([bar.read(k, name), float.read(k, name)]),
            Body::Media { bar, at, length, .. } => {
                let mut g = bar.read(k, name);
                // The line of the time is moved, not pressed.
                for (t, _) in g.things.iter_mut().zip(&bar.spots).filter(|x| matches!(x.1.act, Act::Seek)) {
                    (t.role, t.value) = (Role::Slider, if *length > 0.0 { (at / length).clamp(0.0, 1.0) } else { 0.0 });
                }
                v.push(g);
            }
            _ => {}
        }
        if let Some(i) = &self.ink {
            v.push(i.bar.read(k, name));
        }
        v.push(kit::read_lights(&self.lights, k));
        (v, None)
    }
    pub fn stage(&self) -> &Stage {
        &self.s
    }
    /// Whether a menu is open, and whether somebody types or Tab goes from field to field.
    pub fn taken(&self) -> (bool, bool) {
        (false, matches!(&self.body, Body::Pdf { leaf, .. } if leaf.edit) || matches!(self.body, Body::Locked { .. }) || self.ink.as_ref().is_some_and(|i| i.writes()))
    }
    pub fn restyle(&mut self, e: &Env) {
        self.heard.clear();
        if let Err(e) = self.dress(e) {
            eprintln!("{e}");
        }
        self.scroll.spoil();
    }

    /// Look at something else.
    pub fn show(&mut self, e: &mut Env, item: Item) -> Result<()> {
        self.turn += 1;
        if let Body::Media { player, .. } = &self.body {
            let _ = player.Pause();
        }
        self.item = item.clone();
        self.heard.clear();
        (self.ink, self.asking, self.saving, self.word) = (None, None, false, None);
        (self.words, self.marks, self.reel) = (Words::default(), None, None);
        self.stop.store(true, Relaxed);
        self.key.clear();
        self.s.timer(5, None);
        win::cross_cursor(false);
        win::text_cursor(false);
        self.bars = true;
        self.s.title(item.shown());
        let (h, t, link) = (self.h(), self.turn, e.link.clone());
        // Something that takes long says so by an empty window; what is quick is there at once.
        self.s.timer(1, Some(if self.shown { 400 } else { 220 }));
        util::thread("look", move || {
            let f = find(&item);
            let weigh = matches!(f, Found::Facts(_)) && item.folder();
            let l2 = link.clone();
            link.send(move |a| {
                if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                    if let Err(e) = l.found(&mut a.env, f) {
                        eprintln!("{e}");
                    }
                }
            });
            if weigh {
                let said = std::cell::Cell::new(Instant::now());
                let tell = |size, n, done| {
                    l2.send(move |a| {
                        if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                            if let Body::Facts { weight, .. } = &mut l.body {
                                *weight = Some((size, n, done));
                                l.dirty = true;
                            }
                        }
                    })
                };
                let start = Instant::now();
                let r = folder::weigh(std::slice::from_ref(&item.path), |size, n| {
                    if said.get().elapsed() > Duration::from_millis(200) {
                        said.set(Instant::now());
                        tell(size, n, false);
                    }
                    // Whoever still looks after a minute has other ways to find out.
                    start.elapsed() < Duration::from_secs(60)
                });
                if let Some((size, n)) = r {
                    tell(size, n, true);
                }
            }
        });
        Ok(())
    }
    fn found(&mut self, e: &mut Env, f: Found) -> Result<()> {
        self.s.timer(1, None);
        self.s.timer(2, None);
        let c = &e.gfx.compositor;
        let old = std::mem::replace(&mut self.page, c.CreateContainerVisual()?);
        self.s.root.Children()?.InsertAbove(&self.page, &old)?;
        fade(&old, None, 0.0, e.motion.content_out(), Duration::ZERO)?;
        self.leaving.push(old);
        self.s.timer(3, Some(260));
        self.scroll = Scroll::new(&e.gfx, e.pal.dark)?;
        self.still = e.gfx.layer()?;
        self.body = match f {
            Found::Picture(p, real) => {
                let layer = e.gfx.layer()?;
                let (w, h) = (p.w, p.h);
                let b = Bitmap::new(p.w, p.h, p.bgra);
                layer.paint(w as f32, h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
                layer.stretch()?;
                let holder = c.CreateContainerVisual()?;
                kit::above(&self.page, &holder)?;
                kit::above(&holder, &layer.visual)?;
                if e.words && self.soon == Soon::Look {
                    // Not for everything one only walks past.
                    self.s.timer(5, Some(350));
                }
                Body::Picture { holder, _layer: layer, flat: true, size: (w as f32, h as f32), real, zoom: 1.0, pan: (0.0, 0.0) }
            }
            Found::Svg(b) => {
                let layer = e.gfx.layer()?;
                let (w, h) = svg_size(&b);
                let z = 1400.0 / w.max(h);
                let mut ok = Ok(());
                layer.paint(w * z, h * z, 1.0, |p| ok = p.svg(&b, p.area()))?;
                layer.stretch()?;
                let holder = c.CreateContainerVisual()?;
                kit::above(&self.page, &holder)?;
                kit::above(&holder, &layer.visual)?;
                Body::Picture { holder, _layer: layer, flat: false, size: (w * z, h * z), real: (w as u32, h as u32), zoom: 1.0, pan: (0.0, 0.0) }
            }
            Found::Board(t, pictures) => {
                let (w, h, bgra) = super::board::picture(e, &t, pictures)?;
                let b = Bitmap::new(w, h, bgra);
                let (w, h) = (b.w as f32, b.h as f32);
                let layer = e.gfx.layer()?;
                layer.paint(w, h, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
                layer.stretch()?;
                b.rest();
                let holder = c.CreateContainerVisual()?;
                kit::above(&self.page, &holder)?;
                kit::above(&holder, &layer.visual)?;
                Body::Picture { holder, _layer: layer, flat: false, size: (w, h), real: (b.w, b.h), zoom: 1.0, pan: (0.0, 0.0) }
            }
            Found::Text(lines, tints, numbers) => Body::Text { lines, tints, rows: vec![], numbers },
            Found::Rich(blocks) => Body::Rich { blocks, laid: vec![] },
            Found::Pdf => {
                let leaf = Leaf::new(e, &self.item.path, &self.key, self.h(), self.turn)?;
                Body::Pdf { leaf: Box::new(leaf), bar: Pane::new(e)?, float: Pane::new(e)? }
            }
            Found::Locked(wrong) => {
                kit::above(&self.page, &self.still.visual)?;
                Body::Locked { text: TextBox::new(""), wrong }
            }
            Found::Media(source, video, cover) => {
                let player = MediaPlayer::new()?;
                // It does not take the media keys away from whatever plays already.
                player.CommandManager()?.SetIsEnabled(false)?;
                player.SetAutoPlay(false)?;
                let quiet = std::env::var_os("RANCOR_TEST").is_some();
                player.SetIsMuted(quiet)?;
                let (frame, near, film) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
                kit::above(&frame, &near)?;
                kit::above(&near, &film)?;
                let surface = if video {
                    let f = player.GetSurface(c)?;
                    let b = c.CreateSurfaceBrushWithSurface(&f.CompositionSurface()?)?;
                    b.SetStretch(CompositionStretch::Uniform)?;
                    film.SetBrush(&b)?;
                    Some(f)
                } else {
                    None
                };
                let (h, t, link) = (self.h(), self.turn, e.link.clone());
                player.MediaOpened(&TypedEventHandler::new(move |p: Ref<MediaPlayer>, _| {
                    let Some(p) = p.as_ref() else { return Ok(()) };
                    let s = p.PlaybackSession()?;
                    let (w, hi, d) = (s.NaturalVideoWidth()? as f32, s.NaturalVideoHeight()? as f32, seconds(s.NaturalDuration()?));
                    link.send(move |a| {
                        if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                            if let Body::Media { size, length, .. } = &mut l.body {
                                (*size, *length) = ((w, hi), d);
                            }
                            l.dirty = true;
                            l.fit(d);
                            l.bars = true;
                            if std::mem::replace(&mut l.soon, Soon::Look) == Soon::Edit {
                                let _ = l.edit(&mut a.env);
                            }
                        }
                    });
                    Ok(())
                }))?;
                let (h, link) = (self.h(), e.link.clone());
                player.MediaFailed(&TypedEventHandler::new(move |_, _| {
                    link.send(move |a| {
                        if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                            let _ = l.found(&mut a.env, Found::Facts(None));
                        }
                    });
                    Ok(())
                }))?;
                player.SetSource(&source)?;
                player.Play()?;
                self.s.timer(2, Some(250));
                kit::above(&self.page, &self.still.visual)?;
                kit::above(&self.page, &frame)?;
                let bar = Pane::new(e)?;
                kit::above(&self.page, &bar.layer.visual)?;
                Body::Media {
                    player,
                    _surface: surface,
                    frame,
                    near,
                    film,
                    video,
                    size: (0.0, 0.0),
                    cover: cover.map(|p| Bitmap::new(p.w, p.h, p.bgra)),
                    bar,
                    length: 0.0,
                    at: 0.0,
                    on: true,
                    muted: quiet,
                }
            }
            Found::Facts(p) => {
                kit::above(&self.page, &self.still.visual)?;
                Body::Facts { icon: p.map(|p| Bitmap::new(p.w, p.h, p.bgra)), weight: None }
            }
        };
        if matches!(self.body, Body::Text { .. } | Body::Rich { .. } | Body::Pdf { .. }) {
            kit::above(&self.page, &self.scroll.root)?;
            kit::above(&self.page, self.scroll.bar())?;
        }
        if let Body::Pdf { bar, float, .. } = &self.body {
            kit::above(&self.page, &bar.layer.visual)?;
            kit::above(&self.page, &float.layer.visual)?;
        }
        self.dirty = true;
        self.bars = true;
        if !matches!(self.body, Body::Media { video: true, .. }) {
            self.fit(0.0);
        }
        if matches!(self.body, Body::Picture { .. }) {
            match std::mem::replace(&mut self.soon, Soon::Look) {
                Soon::Look => {}
                Soon::Safe => {
                    self.draw(e)?;
                    self.look_for_private(e);
                }
                _ => self.draw(e)?,
            }
        }
        if self.leaving.len() > 1 {
            // Right behind another one: no time to be gentle.
            self.page.SetOpacity(1.0)?;
        } else {
            fade(&self.page, Some(0.0), 1.0, e.motion.content_in(), Duration::ZERO)?;
        }
        Ok(())
    }
    /// The first thing decides how big the window is; after that it stays as it is.
    fn fit(&mut self, _: f32) {
        if self.shown {
            return;
        }
        let (w, h) = match &self.body {
            // To be drawn on it needs room for the tools as well.
            Body::Picture { real, .. } if self.soon != Soon::Look => {
                let (w, h) = within((real.0 as f32 / self.s.scale + 48.0, real.1 as f32 / self.s.scale + 48.0), (1200.0, 700.0), (820.0, 420.0));
                (w, h + Ink::high(w))
            }
            Body::Picture { real, .. } => within((real.0 as f32 / self.s.scale, real.1 as f32 / self.s.scale), (1200.0, 760.0), (480.0, 320.0)),
            Body::Media { video: true, size, .. } if size.0 > 0.0 && self.soon == Soon::Edit => {
                let (w, h) = within(*size, (1120.0, 620.0), (720.0, 360.0));
                (w, h + 124.0)
            }
            Body::Media { video: true, size, .. } if size.0 > 0.0 => within(*size, (1120.0, 700.0), (560.0, 320.0)),
            Body::Media { .. } => (460.0, 440.0),
            Body::Facts { .. } | Body::Wait | Body::Locked { .. } => (560.0, 330.0),
            Body::Text { .. } | Body::Rich { .. } | Body::Pdf { .. } => (840.0, 820.0),
        };
        self.s.resize((w, h + TOP), self.owner);
        self.s.measure();
        self.shown = true;
        self.dirty = true;
        self.bars = true;
        self.play = true;
    }

    fn act(&mut self, e: &mut Env, a: Act) -> Result<()> {
        match a {
            Act::Shut => self.leave(e, true)?,
            Act::Big => self.s.command(if self.s.big() { SC_RESTORE } else { SC_MAXIMIZE }),
            Act::Back => self.step(e, Step::Left)?,
            Act::Next => self.step(e, Step::Right)?,
            Act::Open => {
                let p = self.item.path.clone();
                let folder = self.item.folder();
                e.wishes.push(if folder { Wish::Window(p.clone()) } else { Wish::Unlook });
                if folder {
                    e.wishes.push(Wish::Unlook);
                } else {
                    util::thread("open", move || {
                        super::open_file(&p);
                    });
                }
            }
            Act::Play => {
                if let Body::Media { player, on, at, length, .. } = &mut self.body {
                    if *on {
                        player.Pause()?;
                    } else {
                        // From the beginning again, or from the beginning of what stays.
                        let (from, until) = self.reel.as_ref().map_or((0.0, *length), |r| (r.from, r.until));
                        if *length > 0.0 && (*at >= until - 0.1 || *at < from - 0.05) {
                            *at = from;
                            player.PlaybackSession()?.SetPosition(TimeSpan { Duration: (from as f64 * 1e7) as i64 })?;
                        }
                        player.Play()?;
                    }
                    *on = !*on;
                    let on = *on;
                    self.s.timer(2, on.then_some(self.pace()));
                    self.dirty = true;
                }
            }
            Act::Mute => {
                if let Body::Media { player, muted, .. } = &mut self.body {
                    *muted = !*muted;
                    player.SetIsMuted(*muted)?;
                    self.dirty = true;
                }
            }
            Act::Seek | Act::End(_) => {}
            Act::Edit => self.edit(e)?,
            Act::Reel(d) => self.reel_act(d)?,
            Act::Leaf(d) => self.leaf_act(e, d)?,
            Act::Gif => self.save_reel(e, media::Kind::Gif),
            Act::Text => self.copy_words(),
            Act::Draw => self.draw(e)?,
            Act::Ink(d) => {
                if let Some(i) = &mut self.ink {
                    i.act(&e.gfx.shared, d);
                    self.word = None;
                    (self.dirty, self.bars) = (true, true);
                }
            }
            Act::Cancel => self.leave(e, false)?,
            Act::Discard => {
                let shut = self.asking.take() == Some(true);
                if let Some(i) = &mut self.ink {
                    i.sheet.keep();
                }
                if self.ink.is_none() {
                    self.stop_editing()?;
                }
                self.leave(e, shut)?;
            }
            Act::Copy => {
                let Some(p) = self.drawn(e)? else { return Ok(()) };
                let h = self.h();
                util::thread("copy", move || {
                    let path = std::env::temp_dir().join(format!("rancor-{}.png", std::process::id()));
                    // Through a file, as that is how a picture becomes one.
                    let png = image::save_png(&path, &p).ok().and_then(|_| std::fs::read(&path).ok());
                    let _ = std::fs::remove_file(&path);
                    if let Some(b) = png {
                        clipboard::write_picture(h, &b, &p);
                    }
                });
                if let Some(i) = &mut self.ink {
                    // It is somewhere now.
                    i.sheet.keep();
                }
                (self.word, self.bars) = (Some(tr("Copied")), true);
            }
            Act::Save if self.reel.is_some() => {
                let kind = craft::own(&self.item.path);
                self.save_reel(e, kind);
            }
            Act::Save if self.leafing().is_some() => self.save_pages(e, false),
            Act::Save => self.save(e)?,
        }
        Ok(())
    }

    // Films, sounds and documents that are changed.

    /// It is words in a file that can be changed.
    fn is_text(&self) -> bool {
        match self.body {
            Body::Text { .. } => true,
            Body::Rich { .. } => matches!(extension(&self.item.name).as_str(), "md" | "markdown"),
            _ => false,
        }
    }
    fn edit(&mut self, e: &mut Env) -> Result<()> {
        (self.word, self.dirty, self.bars) = (None, true, true);
        match &mut self.body {
            Body::Picture { .. } => self.draw(e)?,
            Body::Text { .. } | Body::Rich { .. } => {
                let p = self.item.path.clone();
                util::thread("text", move || _ = super::app(super::Which::Text, &p));
                e.wishes.push(Wish::Unlook);
            }
            Body::Media { video, length, .. } if *length > 0.3 && self.reel.is_none() => {
                // The clicks of a recording become places to come closer to.
                let clicks = if *video { rancor_platform::film::clicks(&self.item.path) } else { vec![] };
                let r = Reel::new(e, *video, *length, media::zooms(&clicks, *length as f64))?;
                if let Body::Media { bar, .. } = &self.body {
                    self.page.Children()?.InsertBelow(&r.guide.visual, &bar.layer.visual)?;
                }
                self.reel = Some(r);
                self.s.timer(2, Some(self.pace()));
            }
            Body::Pdf { leaf, .. } if !leaf.edit && leaf.count() > 0 => {
                leaf.begin();
                super::drag::accept(self.s.h);
                self.scroll.to(0.0, None)?;
                let (h, t, link, path, key) = (self.h(), self.turn, e.link.clone(), self.item.path.clone(), self.key.clone());
                util::thread("fields", move || {
                    let f = paper::fields(&path, &key);
                    link.send(move |a| {
                        if let Some(Body::Pdf { leaf, .. }) = a.look.as_mut().filter(|l| l.is(h, t)).map(|l| &mut l.body) {
                            leaf.know(f);
                        }
                    });
                });
            }
            _ => {}
        }
        Ok(())
    }
    /// How often to look where the film is, in milliseconds.
    fn pace(&self) -> u32 {
        if self.reel.as_ref().is_some_and(|r| r.lively()) {
            33
        } else if self.reel.is_some() {
            60
        } else {
            250
        }
    }
    fn leafing(&mut self) -> Option<&mut Leaf> {
        match &mut self.body {
            Body::Pdf { leaf, .. } if leaf.edit => Some(leaf),
            _ => None,
        }
    }
    fn stop_editing(&mut self) -> Result<()> {
        if let (Some(r), Body::Media { player, muted, on, .. }) = (self.reel.take(), &self.body) {
            self.page.Children()?.Remove(&r.guide.visual)?;
            player.SetIsMuted(*muted)?;
            player.PlaybackSession()?.SetPlaybackRate(1.0)?;
            self.s.timer(2, on.then_some(250));
        }
        let h = self.s.h;
        if let Some(l) = self.leafing() {
            l.end();
            super::drag::refuse(h);
        }
        win::cross_cursor(false);
        win::text_cursor(false);
        (self.dirty, self.bars) = (true, true);
        Ok(())
    }
    fn reel_act(&mut self, d: reel::Do) -> Result<()> {
        let (Some(r), Body::Media { player, at, on, muted, .. }) = (&mut self.reel, &mut self.body) else { return Ok(()) };
        r.act(d, *at);
        match d {
            reel::Do::Speed(s) => player.PlaybackSession()?.SetPlaybackRate(s as f64)?,
            reel::Do::Mute => player.SetIsMuted(r.mute || *muted)?,
            reel::Do::Zoom if *on => {
                player.Pause()?;
                *on = false;
            }
            _ => {}
        }
        let on = *on;
        self.s.timer(2, on.then_some(self.pace()));
        (self.word, self.dirty, self.bars) = (None, true, true);
        Ok(())
    }
    fn save_reel(&mut self, e: &mut Env, kind: media::Kind) {
        let (Some(r), false) = (&self.reel, self.saving) else { return };
        let path = self.item.path.clone();
        let (order, only) = (r.order(&path, kind), r.only_cut() && kind == media::Kind::Mp4);
        let (from, until) = (r.from, r.until);
        if let Body::Media { player, on, .. } = &mut self.body {
            let _ = player.Pause();
            *on = false;
        }
        if !only && craft::hand(&Craft::Order(order.clone()), std::slice::from_ref(&path)) {
            let _ = self.stop_editing();
            self.word = Some(tr("Processing. Check the progress bar"));
            return;
        }
        let (h, step) = self.begin_saving(e);
        let (t, link) = (self.turn, e.link.clone());
        let done = move |made: Option<String>, stopped: bool| {
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.is(h, t)) else { return };
                (l.saving, l.dirty, l.bars) = (false, true, true);
                let shut = l.asking.take() == Some(true);
                match made.and_then(|p| folder::one(&p)) {
                    Some(_) if shut => a.env.wishes.push(Wish::Unlook),
                    Some(i) => {
                        let _ = l.show(&mut a.env, i);
                        l.word = Some(tr("Saved beside the original"));
                    }
                    None if stopped => {}
                    None => l.word = Some(tr("It could not be made")),
                }
            });
        };
        if only {
            // Where nothing but the ends changes, the pictures need not be made again.
            util::thread("cut", move || {
                let old = Path::new(&path);
                let dir = old.parent().unwrap_or(old);
                let to = dir.join(listing::free_name(&util::file_stem(&path), &extension(&path), |n| dir.join(n).exists()));
                let ok = rancor_platform::film::cut(&path, &to, from, until).is_ok();
                done(ok.then(|| to.to_string_lossy().into_owned()), false);
            });
        } else {
            folder::work_on(h, folder::Job::Remake(vec![order]), step, move |d| done(d.made.into_iter().next(), d.stopped));
        }
    }
    /// Something is being saved: it can be seen how far it is, and stopped.
    fn begin_saving(&mut self, e: &Env) -> (isize, impl Fn(f32) -> bool + Send + 'static) {
        (self.saving, self.done, self.word, self.dirty, self.bars) = (true, 0.0, None, true, true);
        self.stop = Default::default();
        let (h, t, link, stop) = (self.h(), self.turn, e.link.clone(), self.stop.clone());
        let said = std::sync::Mutex::new(Instant::now());
        let step = move |v: f32| {
            let mut s = said.lock().unwrap();
            if s.elapsed() > Duration::from_millis(120) {
                *s = Instant::now();
                link.send(move |a| {
                    if let Some(l) = a.look.as_mut().filter(|l| l.is(h, t)) {
                        (l.done, l.bars) = (v, true);
                    }
                });
            }
            !stop.load(Relaxed)
        };
        (h, step)
    }
    fn leaf_act(&mut self, e: &mut Env, d: leaf::Do) -> Result<()> {
        (self.word, self.dirty, self.bars) = (None, true, true);
        match d {
            leaf::Do::Out => self.save_pages(e, true),
            leaf::Do::Add => {
                let (h, t, link) = (self.h(), self.turn, e.link.clone());
                util::thread("pick", move || {
                    let Some(f) = crate::pick::file(crate::pick::Kind::Paper) else { return };
                    link.send(move |a| {
                        if let Some(Body::Pdf { leaf, .. }) = a.look.as_mut().filter(|l| l.is(h, t)).map(|l| &mut l.body) {
                            leaf.add_files(&a.env.link, &[f], h, t);
                        }
                    });
                });
            }
            leaf::Do::Grid(_) => {
                if let Some(l) = self.leafing() {
                    l.act(d);
                }
                self.scroll.to(0.0, None)?;
            }
            _ => {
                if let Some(l) = self.leafing() {
                    l.act(d);
                }
            }
        }
        Ok(())
    }
    /// `only`: the chosen pages. Everything else goes on then.
    fn save_pages(&mut self, e: &mut Env, only: bool) {
        if self.saving {
            return;
        }
        let Some(l) = self.leafing() else { return };
        let book = l.book(only);
        let (h, step) = self.begin_saving(e);
        let (t, link, path) = (self.turn, e.link.clone(), self.item.path.clone());
        folder::work_on(h, folder::Job::Paper(vec![(book, path)]), step, move |d| {
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.is(h, t)) else { return };
                (l.saving, l.dirty, l.bars) = (false, true, true);
                let shut = l.asking.take() == Some(true);
                match d.made.first().and_then(|p| folder::one(p)) {
                    Some(_) if only => l.word = Some(tr("Saved beside the original")),
                    Some(_) if shut => a.env.wishes.push(Wish::Unlook),
                    Some(i) => {
                        let key = l.key.clone();
                        let _ = l.stop_editing();
                        let _ = l.show(&mut a.env, i);
                        (l.key, l.word) = (key, Some(tr("Saved beside the original")));
                    }
                    None if d.stopped => {}
                    None => l.word = Some(tr("It could not be made")),
                }
            });
        });
    }
    /// What a document of the page view has to say.
    pub fn page_said(&mut self, e: &mut Env, n: usize, s: Said) {
        let locked = matches!(s, Said::Locked);
        let sized = matches!(s, Said::Pages(_));
        let page = matches!(s, Said::Page(..));
        let Body::Pdf { leaf, .. } = &mut self.body else { return };
        if !leaf.said(n, s) {
            if n > 0 {
                self.word = Some(tr("This file cannot be opened"));
                self.bars = true;
            } else {
                let wrong = !self.key.is_empty();
                let _ = self.found(e, if locked { Found::Locked(wrong) } else { Found::Facts(None) });
            }
            return;
        }
        if page {
            self.scroll.spoil();
        } else {
            self.dirty = true;
        }
        if sized && n == 0 && std::mem::replace(&mut self.soon, Soon::Look) == Soon::Edit {
            let _ = self.edit(e);
        }
        self.bars |= sized;
    }
    /// Faces, numbers and the like get covered, for whoever looks at it to agree or not.
    fn look_for_private(&mut self, e: &Env) {
        let (h, t, link, path) = (self.h(), self.turn, e.link.clone(), self.item.path.clone());
        (self.word, self.bars) = (Some(tr("Looking for faces and numbers…")), true);
        util::thread("private", move || {
            let v = image::load(&path, MOST).map(|p| rancor_platform::pictures::private(&p)).unwrap_or_default();
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.is(h, t)) else { return };
                let Some(i) = l.ink.as_mut() else { return };
                i.propose(&v.iter().map(|x| x.1).collect::<Vec<_>>());
                l.word = Some(if v.is_empty() { tr("Nothing detected. Review manually and cover anything sensitive") } else { tr("Covered detected items. It may miss some, so review manually") });
                (l.dirty, l.bars) = (true, true);
            });
        });
    }

    // The text in a picture.

    fn read_words(&mut self, e: &Env) {
        if !matches!(self.body, Body::Picture { flat: true, .. }) || self.ink.is_some() {
            return;
        }
        let (h, t, link, path) = (self.h(), self.turn, e.link.clone(), self.item.path.clone());
        util::thread("words", move || {
            let v = image::load(&path, MOST).and_then(|p| rancor_platform::snap::words(&p)).unwrap_or_default();
            if v.is_empty() {
                return;
            }
            link.send(move |a| {
                if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                    (l.words, l.bars) = (Words::new(v), true);
                }
            });
        });
    }
    /// A place in the window as one in the picture.
    fn in_picture(&self, x: f32, y: f32) -> (f32, f32) {
        let Body::Picture { zoom, pan, .. } = &self.body else { return (0.0, 0.0) };
        let (r, v, z) = (self.room(), self.view(), self.fit_scale() * zoom);
        ((x - r.cx() - pan.0) / z + v.w / 2.0, (y - r.cy() - pan.1) / z + v.h / 2.0)
    }
    fn word_at(&self, x: f32, y: f32) -> Option<usize> {
        if y <= TOP || self.words.list.is_empty() || self.ink.is_some() {
            return None;
        }
        let (x, y) = self.in_picture(x, y);
        self.words.at(x, y)
    }
    /// Light what is chosen.
    fn mark(&mut self, e: &Env) -> Result<()> {
        let Body::Picture { holder, .. } = &self.body else { return Ok(()) };
        let c = &e.gfx.compositor;
        let all = match &self.marks {
            Some(m) => m.clone(),
            None => {
                let m = c.CreateContainerVisual()?;
                kit::above(holder, &m)?;
                self.marks.insert(m).clone()
            }
        };
        let v = all.Children()?;
        v.RemoveAll()?;
        let brush = c.CreateColorBrushWithColor(rancor_compose::glass::ui_color(e.pal.accent.alpha(0.38)))?;
        for r in self.words.stripes() {
            let s = c.CreateSpriteVisual()?;
            s.SetSize(Vector2 { X: r.w, Y: r.h })?;
            s.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
            s.SetBrush(&brush)?;
            v.InsertAtTop(&s)?;
        }
        self.bars = true;
        Ok(())
    }
    fn copy_words(&mut self) {
        if !self.words.list.is_empty() {
            clipboard::write(self.h(), &clipboard::Clip::Text(self.words.text().replace('\n', "\r\n")));
            (self.word, self.bars) = (Some(tr("Text copied")), true);
        }
    }

    // Drawing on a picture.

    /// Something is drawn that would be lost if another picture came.
    pub fn busy(&self) -> bool {
        self.ink.is_some() || self.saving || self.reel.as_ref().is_some_and(|r| r.changed()) || matches!(&self.body, Body::Pdf { leaf, .. } if leaf.edit && leaf.changed())
    }
    pub fn begin_with(&mut self, s: Soon) {
        self.soon = s;
        if s != Soon::Look {
            self.s.timer(1, Some(400));
        }
    }
    fn draw(&mut self, e: &mut Env) -> Result<()> {
        let (Body::Picture { holder, flat: true, size, real, .. }, None) = (&self.body, &self.ink) else { return Ok(()) };
        (self.words.chosen, self.word) = (None, None);
        if let Some(m) = self.marks.take() {
            holder.Children()?.Remove(&m)?;
        }
        win::text_cursor(false);
        let mut i = Ink::new(e, *size)?;
        i.enter(holder, &self.page)?;
        let own = real.0 as f32 / size.0 / self.s.scale;
        // Lines are as wide as they look now, but never thinner than in the picture at its own size.
        i.unit = self.fit_scale().min(own);
        self.ink = Some(i);
        let (h, t, link, path) = (self.h(), self.turn, e.link.clone(), self.item.path.clone());
        util::thread("full", move || {
            let p = image::load(&path, 0);
            link.send(move |a| {
                if let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) {
                    if let (Some(i), Ok(p)) = (&mut l.ink, p) {
                        i.full = Some(Rc::new(p));
                        (i.dirty, l.bars) = (true, true);
                    }
                }
            });
        });
        (self.dirty, self.bars) = (true, true);
        Ok(())
    }
    /// Stop drawing, or close the window; first ask what is to become of it.
    fn leave(&mut self, e: &mut Env, shut: bool) -> Result<()> {
        if self.saving {
            // Whatever can be stopped is stopped; the rest is quick.
            self.stop.store(true, Relaxed);
            return Ok(());
        }
        let editing = self.reel.is_some() || matches!(&self.body, Body::Pdf { leaf, .. } if leaf.edit);
        if editing {
            // A few pulls at a film are made again soon, a filled in paper is not.
            let much = match &self.body {
                Body::Pdf { leaf, .. } => leaf.changed(),
                _ => shut && self.reel.as_ref().is_some_and(|r| r.changed()),
            };
            if much && self.asking.is_none() {
                (self.asking, self.word) = (Some(shut), None);
                (self.dirty, self.bars) = (true, true);
                return Ok(());
            }
            if !shut {
                self.asking = None;
                return self.stop_editing();
            }
        }
        if let Some(i) = &mut self.ink {
            i.whole();
            if i.sheet.changed() {
                (self.asking, self.word) = (Some(shut), None);
                (self.dirty, self.bars) = (true, true);
                return Ok(());
            }
        }
        if shut {
            e.wishes.push(Wish::Unlook);
            return Ok(());
        }
        if let (Some(i), Body::Picture { holder, .. }) = (self.ink.take(), &self.body) {
            i.leave(holder, &self.page)?;
        }
        win::cross_cursor(false);
        win::text_cursor(false);
        (self.asking, self.word) = (None, None);
        (self.dirty, self.bars) = (true, true);
        Ok(())
    }
    fn drawn(&mut self, e: &Env) -> Result<Option<Pixels>> {
        let Some(i) = &mut self.ink else { return Ok(None) };
        i.whole();
        self.dirty = true;
        i.result(&e.gfx)
    }
    fn save(&mut self, e: &mut Env) -> Result<()> {
        if self.saving {
            return Ok(());
        }
        let Some(p) = self.drawn(e)? else { return Ok(()) };
        (self.saving, self.bars) = (true, true);
        let (h, t, link, path) = (self.h(), self.turn, e.link.clone(), self.item.path.clone());
        util::thread("save", move || {
            let to = store_picture(&path, &p);
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.h() == h && l.turn == t) else { return };
                l.saving = false;
                let shut = l.asking.take() == Some(true);
                match to.ok().and_then(|p| folder::one(&p)) {
                    Some(_) if shut => a.env.wishes.push(Wish::Unlook),
                    Some(i) => _ = l.show(&mut a.env, i),
                    None => (l.word, l.bars) = (Some(tr("It could not be saved there")), true),
                }
            });
        });
        Ok(())
    }
    /// On to a neighbour: in the window it was opened from, or in the folder of the file.
    fn step(&mut self, e: &mut Env, s: Step) -> Result<()> {
        if let Some(o) = self.owner {
            e.wishes.push(Wish::Step(o, s));
            return Ok(());
        }
        let way = if matches!(s, Step::Left | Step::Up) { -1 } else { 1 };
        if let Some(n) = &mut self.ahead {
            *n += way;
            return Ok(());
        }
        self.ahead = Some(way);
        let (item, h, link) = (self.item.clone(), self.h(), e.link.clone());
        util::thread("next", move || {
            let dir = Path::new(&item.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let mut v: Vec<Item> = folder::list(&dir).unwrap_or_default().into_iter().filter(|i| !i.folder() && !i.hidden).collect();
            listing::sort(&mut v, Order { by: By::Name, down: false });
            let at = v.iter().position(|i| i.path.eq_ignore_ascii_case(&item.path));
            link.send(move |a| {
                let Some(l) = a.look.as_mut().filter(|l| l.h() == h) else { return };
                let (n, Some(at)) = (l.ahead.take().unwrap_or(0), at) else { return };
                let to = (at as i32 + n).clamp(0, v.len() as i32 - 1) as usize;
                if to != at {
                    let _ = l.show(&mut a.env, v.swap_remove(to));
                }
            });
        });
        Ok(())
    }

    pub fn event(&mut self, e: &mut Env, ev: Ev) -> Result<()> {
        let k = self.s.scale;
        match ev {
            Ev::Size => {
                if self.s.measure() {
                    self.dirty = true;
                    self.bars = true;
                }
            }
            Ev::Active(on) => {
                self.active = on;
                self.bars = true;
            }
            Ev::Close => self.leave(e, true)?,
            Ev::Timer(1) => {
                self.s.timer(1, None);
                self.fit(0.0);
                if self.shown && self.play {
                    self.play = false;
                    self.s.show();
                }
            }
            Ev::Timer(2) => {
                if let Body::Media { player, at, length, on, .. } = &mut self.body {
                    let s = player.PlaybackSession()?;
                    if !matches!(self.press, Some(Press::Seek(_))) {
                        *at = seconds(s.Position()?);
                    }
                    // Only what stays of it is played.
                    if let Some((a, b)) = self.reel.as_ref().map(|r| (r.from, r.until)).filter(|c| *on && *at >= c.1 - 0.05 && c.1 < *length) {
                        player.Pause()?;
                        player.PlaybackSession()?.SetPosition(TimeSpan { Duration: (a as f64 * 1e7) as i64 })?;
                        (*on, *at) = (false, b);
                        self.s.timer(2, None);
                    }
                    if *on && *length > 0.0 && *at >= *length - 0.05 {
                        *on = false;
                        self.s.timer(2, None);
                    }
                    self.dirty = true;
                }
            }
            Ev::Timer(3) => {
                self.s.timer(3, None);
                for v in self.leaving.drain(..) {
                    self.s.root.Children()?.Remove(&v)?;
                }
            }
            Ev::Timer(4) => {
                self.s.timer(4, None);
                self.scroll.hide_bar()?;
            }
            Ev::Timer(5) => {
                self.s.timer(5, None);
                self.read_words(e);
            }
            Ev::Leave => {
                self.hover.hide(Duration::from_millis(80))?;
                if std::mem::take(&mut self.over_lights) {
                    self.bars = true;
                }
            }
            Ev::Move(x, y) => {
                let (x, y) = self.s.point(x, y);
                if let Some(r) = self.reel.as_mut().filter(|r| r.drags()) {
                    r.moved(x, y);
                    self.dirty = true;
                    self.bars = true;
                    return Ok(());
                }
                let (view, at) = (self.leaf_view(), self.scroll.at(x, y));
                if let Some(l) = self.leafing().filter(|l| l.drags()) {
                    let d = l.moved(&e.gfx.shared, at, (x, y), view);
                    if d != 0.0 {
                        self.scroll.by(d, None)?;
                    }
                    self.dirty = true;
                    return Ok(());
                }
                match self.press {
                    Some(Press::Pan(from, was)) => {
                        if let Body::Picture { pan, .. } = &mut self.body {
                            *pan = (was.0 + x - from.0, was.1 + y - from.1);
                            self.place_picture(None)?;
                        }
                        return Ok(());
                    }
                    Some(Press::Words) => {
                        let (x, y) = self.in_picture(x, y);
                        let to = self.words.near(x, y);
                        if let (Some(to), Some((from, was))) = (to, self.words.chosen) {
                            if to != was {
                                self.words.chosen = Some((from, to));
                                self.mark(e)?;
                            }
                        }
                        return Ok(());
                    }
                    Some(Press::Seek(r)) => return self.seek((x - r.x) / r.w),
                    Some(Press::End(last, r)) => return self.end(last, (x - r.x) / r.w),
                    Some(Press::Bar(from, at)) => {
                        self.scroll.drag(from, y - at)?;
                        return self.scroll.show_bar();
                    }
                    _ => {}
                }
                if let Some(i) = self.ink.as_mut() {
                    if i.drags() {
                        i.moved(x, y, held(VK_SHIFT));
                        return Ok(());
                    }
                    let on = y > TOP && !i.bar.spots.iter().any(|s| s.r.contains(x, y)) && self.asking.is_none();
                    let (cross, text) = i.pointer();
                    win::cross_cursor(cross && on);
                    win::text_cursor(text && on);
                } else if matches!(&self.body, Body::Pdf { leaf, .. } if leaf.edit) {
                    let free = self.asking.is_none() && !self.saving && !self.spots().any(|s| s.r.contains(x, y));
                    let at = self.scroll.inside(x, y).filter(|_| free);
                    if let Some(l) = self.leafing() {
                        let (cross, text) = l.pointer(&e.gfx.shared, at);
                        win::cross_cursor(cross && free && y > TOP);
                        win::text_cursor(text);
                    }
                } else {
                    let on = self.word_at(x, y).is_some();
                    win::text_cursor(on);
                }
                let over = self.lights.all().inset(-6.0, -6.0).contains(x, y);
                if over != self.over_lights {
                    self.over_lights = over;
                    self.bars = true;
                }
                let light = self.spots().find(|s| s.r.contains(x, y) && s.glow >= 0.0).map(|s| (s.r, s.glow));
                match light {
                    Some((r, q)) => self.hover.go(r.scale(k), q * k, None, Duration::from_millis(60))?,
                    None => self.hover.hide(Duration::from_millis(80))?,
                }
            }
            Ev::Press(Button::Left, x, y, twice) => {
                let (x, y) = self.s.point(x, y);
                if let Some(i) = self.lights.r.iter().position(|r| r.contains(x, y)) {
                    self.press = Some(Press::Spot([Act::Shut, Act::Shut, Act::Big][i], self.lights.r[i]));
                    return Ok(());
                }
                let on = self.spots().find(|s| s.r.contains(x, y)).map(|s| (s.act, s.r));
                if let Some((a, r)) = on {
                    capture(Some(self.h()));
                    if let Act::Reel(reel::Do::Take(i, side)) = a {
                        if let Some(r) = &mut self.reel {
                            r.take(i, side, x);
                        }
                        (self.dirty, self.bars) = (true, true);
                        return Ok(());
                    }
                    if let Act::End(last) = a {
                        let line = self.spots().find(|s| s.act == Act::Seek).map(|s| s.r.inset(4.0, 0.0));
                        self.press = line.map(|l| Press::End(last, l));
                        return Ok(());
                    }
                    if a == Act::Seek {
                        let r = r.inset(4.0, 0.0);
                        self.press = Some(Press::Seek(r));
                        return self.seek((x - r.x) / r.w);
                    }
                    self.press = Some(Press::Spot(a, r));
                    return Ok(());
                }
                if self.scroll.on_bar(x, y) {
                    capture(Some(self.h()));
                    self.press = Some(Press::Bar(self.scroll.goal(), y));
                    return Ok(());
                }
                if let Some(i) = self.ink.as_mut() {
                    // Nothing goes on until the question is answered.
                    if y > TOP && self.asking.is_none() && !self.saving && y < self.s.hgt - Ink::high(self.s.w) {
                        capture(Some(self.s.h));
                        i.press(&e.gfx.shared, x, y, twice);
                        self.word = None;
                        self.bars = true;
                    }
                    return Ok(());
                }
                if y > TOP && self.asking.is_none() && !self.saving {
                    if let Some(r) = self.reel.as_mut().filter(|r| y < self.s.hgt - r.high()) {
                        if r.press(x, y) {
                            capture(Some(self.s.h));
                            (self.dirty, self.bars) = (true, true);
                            return Ok(());
                        }
                    }
                    let at = self.scroll.inside(x, y);
                    if let Some(l) = self.leafing() {
                        let grid = l.grid();
                        l.press(&e.gfx.shared, at, (x, y), twice);
                        let left = grid && !l.grid();
                        capture(Some(self.s.h));
                        (self.word, self.dirty, self.bars) = (None, true, true);
                        if left {
                            self.scroll.to(0.0, None)?;
                        }
                        return Ok(());
                    }
                }
                if let Some(i) = self.word_at(x, y) {
                    self.word = None;
                    if twice {
                        self.words.line(i);
                    } else {
                        self.words.chosen = Some((i, i));
                        self.press = Some(Press::Words);
                        capture(Some(self.h()));
                    }
                    return self.mark(e);
                }
                if self.words.chosen.take().is_some() {
                    self.word = None;
                    self.mark(e)?;
                }
                match &self.body {
                    Body::Picture { pan, zoom, .. } if y > TOP => {
                        if twice {
                            let to = if *zoom > 1.01 { 1.0 } else { (1.0 / self.fit_scale()).max(2.0) };
                            return self.zoom(to, (x, y), e.motion.panel());
                        }
                        self.press = Some(Press::Pan((x, y), *pan));
                        capture(Some(self.h()));
                    }
                    Body::Media { .. } if y > TOP && !twice => return self.act(e, Act::Play),
                    _ => {}
                }
            }
            Ev::Release(Button::Left, x, y) => {
                let (x, y) = self.s.point(x, y);
                capture(None);
                if let Some(i) = self.ink.as_mut().filter(|i| i.drags()) {
                    i.release();
                    self.bars = true;
                    return Ok(());
                }
                if let Some(r) = self.reel.as_mut().filter(|r| r.drags()) {
                    r.release();
                    (self.dirty, self.bars) = (true, true);
                    return Ok(());
                }
                if let Some(l) = self.leafing().filter(|l| l.drags()) {
                    l.release();
                    (self.dirty, self.bars) = (true, true);
                    return Ok(());
                }
                match self.press.take() {
                    Some(Press::Spot(a, r)) if r.contains(x, y) => return self.act(e, a),
                    Some(Press::Pan(..)) => return self.settle(e.motion.follow()),
                    _ => {}
                }
            }
            Ev::Lost => {
                self.press = None;
                if let Some(r) = self.reel.as_mut() {
                    r.release();
                }
                if let Some(l) = self.leafing().filter(|l| l.drags()) {
                    l.release();
                }
                if let Some(i) = self.ink.as_mut().filter(|i| i.drags()) {
                    i.release();
                    self.bars = true;
                }
            }
            Ev::Char(c) => {
                if let Some(i) = self.ink.as_mut().filter(|i| i.writes() && !held(VK_CONTROL)) {
                    i.letter(&e.gfx.shared, c);
                }
                if held(VK_CONTROL) && !held(VK_MENU) {
                    return Ok(());
                }
                if let Some(l) = self.leafing().filter(|l| l.writes()) {
                    l.letter(c);
                    self.dirty = true;
                }
                if let Body::Locked { text, wrong } = &mut self.body {
                    if c >= ' ' && c != '\u{7f}' {
                        text.insert(c.encode_utf8(&mut [0; 4]));
                        (*wrong, self.dirty) = (false, true);
                    }
                }
            }
            Ev::Drop(v, _, _, _) => {
                let (h, t) = (self.h(), self.turn);
                let v: Vec<String> = v.into_iter().filter(|f| matches!(Kind::of(f, false), Kind::Pdf | Kind::Image)).collect();
                if let Some(l) = self.leafing() {
                    l.add_files(&e.link, &v, h, t);
                }
            }
            Ev::Drag(at) => super::drag::answer(at.is_some() && self.leafing().is_some(), false),
            Ev::Pinch(by, x, y) => {
                if let Body::Picture { zoom, .. } = &self.body {
                    let to = *zoom * by;
                    return self.zoom(to, self.s.point(x, y), None);
                }
            }
            Ev::Wheel(d, x, y) => {
                let at = self.s.point(x, y);
                if self.reel.as_mut().is_some_and(|r| r.wheel(d)) {
                    self.dirty = true;
                    return Ok(());
                }
                if let Body::Picture { zoom, .. } = &self.body {
                    let to = *zoom * 1.0015f32.powi(d);
                    return self.zoom(to, at, Some(Spring::new(30.0, 1.0)));
                }
                self.scroll.wheel(d, &e.motion)?;
                self.scroll.show_bar()?;
                self.s.timer(4, Some(900));
            }
            Ev::Key(key) => {
                let page = self.s.hgt - TOP - 40.0;
                let on = e.motion.follow();
                let ctrl = held(VK_CONTROL);
                if self.ink.is_some() {
                    return self.ink_key(e, VIRTUAL_KEY(key), ctrl);
                }
                if self.reel.is_some() || self.leafing().is_some() || matches!(self.body, Body::Locked { .. }) {
                    if let Some(r) = self.edit_key(e, VIRTUAL_KEY(key), ctrl) {
                        return r;
                    }
                }
                match VIRTUAL_KEY(key) {
                    VK_A if ctrl && !self.words.list.is_empty() => {
                        self.words.all();
                        self.mark(e)?;
                    }
                    VK_C if ctrl && self.words.chosen.is_some() => self.copy_words(),
                    VK_C if ctrl => {
                        if clipboard::put_files(self.h(), std::slice::from_ref(&self.item.path), false) {
                            (self.word, self.bars) = (Some(tr("Copied")), true);
                        }
                    }
                    VK_ESCAPE if self.words.chosen.take().is_some() => self.mark(e)?,
                    VK_E if matches!(self.body, Body::Picture { flat: true, .. }) => self.act(e, Act::Draw)?,
                    VK_E if self.is_text() => self.act(e, Act::Edit)?,
                    VK_E => self.edit(e)?,
                    VK_ESCAPE | VK_SPACE => self.act(e, Act::Shut)?,
                    VK_W if ctrl => self.act(e, Act::Shut)?,
                    VK_RETURN => self.act(e, Act::Open)?,
                    VK_LEFT => self.step(e, Step::Left)?,
                    VK_RIGHT => self.step(e, Step::Right)?,
                    VK_UP if self.owner.is_some() => self.step(e, Step::Up)?,
                    VK_DOWN if self.owner.is_some() => self.step(e, Step::Down)?,
                    VK_K => self.act(e, Act::Play)?,
                    VK_M => self.act(e, Act::Mute)?,
                    VK_PRIOR => drop(self.scroll.by(-page, on)?),
                    VK_NEXT => drop(self.scroll.by(page, on)?),
                    VK_UP => drop(self.scroll.by(-60.0, on)?),
                    VK_DOWN => drop(self.scroll.by(60.0, on)?),
                    VK_HOME => drop(self.scroll.to(0.0, on)?),
                    VK_END => drop(self.scroll.to(f32::MAX / 1e6, on)?),
                    VK_OEM_PLUS | VK_ADD if ctrl => self.zoom_by(1.4, on)?,
                    VK_OEM_MINUS | VK_SUBTRACT if ctrl => self.zoom_by(1.0 / 1.4, on)?,
                    VK_0 if ctrl => self.zoom(1.0, (self.s.w / 2.0, self.s.hgt / 2.0), on)?,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// Keys while a film or pages are changed, or a password is typed. Nothing: it means what it always does.
    fn edit_key(&mut self, e: &mut Env, k: VIRTUAL_KEY, ctrl: bool) -> Option<Result<()>> {
        let (h, shift) = (self.s.h, held(VK_SHIFT));
        if let Body::Locked { text, wrong } = &mut self.body {
            match k {
                VK_ESCAPE => return None,
                VK_RETURN if text.is_empty() => {}
                VK_RETURN => {
                    self.key = text.text.clone();
                    return Some(self.found(e, Found::Pdf));
                }
                VK_C | VK_X if ctrl => {}
                VK_W if ctrl => return None,
                _ => {
                    if kit::edit_key(text, k.0, h).is_some() {
                        *wrong = false;
                    }
                }
            }
            self.dirty = true;
            return Some(Ok(()));
        }
        if self.asking.is_some() || self.saving {
            return Some(match k {
                VK_ESCAPE if self.saving => self.leave(e, false),
                VK_ESCAPE => {
                    (self.asking, self.bars) = (None, true);
                    Ok(())
                }
                VK_RETURN if !self.saving => self.act(e, Act::Save),
                _ => Ok(()),
            });
        }
        if let Some(l) = self.leafing() {
            if l.key(k, ctrl, shift, h) {
                (self.word, self.dirty, self.bars) = (None, true, true);
                return Some(Ok(()));
            }
            return match k {
                VK_ESCAPE => Some(self.act(e, Act::Cancel)),
                VK_S if ctrl => Some(self.act(e, Act::Save)),
                VK_W if ctrl => None,
                VK_PRIOR | VK_NEXT | VK_UP | VK_DOWN | VK_HOME | VK_END => None,
                _ => Some(Ok(())),
            };
        }
        let at = match &self.body {
            Body::Media { at, length, .. } => (*at, *length),
            _ => return None,
        };
        let r = self.reel.as_mut()?;
        (self.dirty, self.bars) = (true, true);
        let go = |d: f32| (at.0 + d) / at.1.max(0.001);
        Some(match k {
            VK_SPACE | VK_K => self.act(e, Act::Play),
            VK_ESCAPE if r.chosen.take().is_some() || std::mem::take(&mut r.cropping) => Ok(()),
            VK_RETURN if std::mem::take(&mut r.cropping) => Ok(()),
            VK_ESCAPE => self.act(e, Act::Cancel),
            VK_DELETE | VK_BACK => {
                r.remove();
                Ok(())
            }
            VK_S if ctrl => self.act(e, Act::Save),
            VK_W if ctrl => self.act(e, Act::Shut),
            VK_I => self.end(false, go(0.0)),
            VK_O => self.end(true, go(0.0)),
            VK_LEFT => self.seek(go(if shift { -0.04 } else { -1.0 })),
            VK_RIGHT => self.seek(go(if shift { 0.04 } else { 1.0 })),
            _ => Ok(()),
        })
    }
    fn ink_key(&mut self, e: &mut Env, k: VIRTUAL_KEY, ctrl: bool) -> Result<()> {
        if self.asking.is_some() {
            match k {
                VK_ESCAPE => (self.asking, self.bars) = (None, true),
                VK_RETURN => self.act(e, Act::Save)?,
                _ => {}
            }
            return Ok(());
        }
        let (h, shift) = (self.s.h, held(VK_SHIFT));
        let Some(i) = self.ink.as_mut() else { return Ok(()) };
        if i.key(&e.gfx.shared, k, ctrl, shift, h) {
            self.word = None;
            (self.dirty, self.bars) = (true, true);
            return Ok(());
        }
        let on = e.motion.follow();
        match k {
            VK_ESCAPE => self.act(e, Act::Cancel),
            VK_W if ctrl => self.act(e, Act::Shut),
            VK_S if ctrl => self.act(e, Act::Save),
            VK_C if ctrl => self.act(e, Act::Copy),
            VK_OEM_PLUS | VK_ADD if ctrl => self.zoom_by(1.4, on),
            VK_OEM_MINUS | VK_SUBTRACT if ctrl => self.zoom_by(1.0 / 1.4, on),
            VK_0 if ctrl => self.zoom(1.0, (self.s.w / 2.0, self.s.hgt / 2.0), on),
            _ => Ok(()),
        }
    }
    fn spots(&self) -> impl Iterator<Item = &kit::Spot<Act>> {
        let bar = match &self.body {
            _ if self.asking.is_some() || self.saving => &[],
            Body::Picture { .. } => self.ink.as_ref().map_or(&[][..], |i| &i.bar.spots[..]),
            Body::Media { bar, .. } => &bar.spots[..],
            Body::Pdf { leaf, float, .. } if leaf.pad() => &float.spots[..],
            Body::Pdf { bar, .. } => &bar.spots[..],
            _ => &[],
        };
        self.top.spots.iter().chain(bar)
    }
    /// Where the pages are to be seen.
    fn leaf_view(&self) -> Rect {
        rect(0.0, TOP, self.s.w, self.s.hgt - TOP - 70.0)
    }
    /// One end of what stays goes there, and that moment is shown.
    fn end(&mut self, last: bool, v: f32) -> Result<()> {
        let Body::Media { player, length, on, .. } = &mut self.body else { return Ok(()) };
        let Some((a, b)) = self.reel.as_mut().map(|r| (&mut r.from, &mut r.until)) else { return Ok(()) };
        // Something has to stay.
        let least = (*length * 0.02).clamp(0.3, 1.0).min(*length);
        let at = v.clamp(0.0, 1.0) * *length;
        if last {
            *b = at.max(*a + least).min(*length);
        } else {
            *a = at.min(*b - least).max(0.0);
        }
        if std::mem::take(on) {
            player.Pause()?;
            self.s.timer(2, None);
        }
        let to = if last { *b } else { *a } / length.max(0.001);
        self.bars = true;
        self.seek(to)
    }
    fn seek(&mut self, v: f32) -> Result<()> {
        if let Body::Media { player, length, at, .. } = &mut self.body {
            *at = v.clamp(0.0, 1.0) * *length;
            player.PlaybackSession()?.SetPosition(TimeSpan { Duration: (*at as f64 * 1e7) as i64 })?;
            self.dirty = true;
        }
        Ok(())
    }

    // Pictures: the compositor scales and moves them, nothing is painted again.

    /// Where a picture has room.
    fn room(&self) -> Rect {
        let r = rect(0.0, TOP, self.s.w, self.s.hgt - TOP);
        if self.ink.is_none() {
            return r;
        }
        let low = Ink::high(self.s.w);
        rect(r.x + 16.0, r.y + 14.0, r.w - 32.0, (r.h - low - 18.0).max(40.0))
    }
    /// The part of the picture that is shown, in its pixels.
    fn view(&self) -> Rect {
        match (&self.body, &self.ink) {
            (_, Some(i)) => i.view(),
            (Body::Picture { size, .. }, _) => rect(0.0, 0.0, size.0, size.1),
            _ => rect(0.0, 0.0, 1.0, 1.0),
        }
    }
    /// Units of the interface for a pixel of what is painted, when all of it is to be seen.
    fn fit_scale(&self) -> f32 {
        let Body::Picture { size, real, .. } = &self.body else { return 1.0 };
        let (r, v) = (self.room(), self.view());
        // Small pictures stay as small as they are.
        let own = real.0 as f32 / size.0 / self.s.scale;
        (r.w / v.w).min(r.h / v.h).min(own.max(0.0001) * if real.0.max(real.1) < 128 { 4.0 } else { 1.0 })
    }
    fn place_picture(&mut self, on: Option<Spring>) -> Result<()> {
        let z1 = self.fit_scale();
        let (r, v) = (self.room(), self.view());
        let Body::Picture { holder, size, zoom, pan, .. } = &self.body else { return Ok(()) };
        let k = self.s.scale;
        let z = z1 * zoom;
        let (mut x, mut y) = (r.cx() - v.w * z / 2.0 + pan.0 - v.x * z, r.cy() - v.h * z / 2.0 + pan.1 - v.y * z);
        if *zoom == 1.0 {
            // On whole pixels, or a picture at its own size would look soft.
            (x, y) = ((x * k).round() / k, (y * k).round() / k);
        }
        // What is cut off is still there, only not to be seen.
        if v.w < size.0 || v.h < size.1 {
            let c = holder.Compositor()?;
            holder.SetClip(&c.CreateRectangleClipWithSides(v.x, v.y, v.right(), v.bottom())?)?;
        } else {
            holder.SetClip(None)?;
        }
        scale(holder, None, z * k, on, Duration::ZERO)?;
        go(holder, h!("Offset.X"), None, x * k, on, Duration::ZERO)?;
        go(holder, h!("Offset.Y"), None, y * k, on, Duration::ZERO)?;
        if let Some(i) = &mut self.ink {
            i.place = (x, y, z);
            i.light = true;
        }
        Ok(())
    }
    fn zoom_by(&mut self, f: f32, on: Option<Spring>) -> Result<()> {
        if let Body::Picture { zoom, .. } = &self.body {
            let to = zoom * f;
            return self.zoom(to, (self.s.w / 2.0, (self.s.hgt + TOP) / 2.0), on);
        }
        Ok(())
    }
    /// What is under `at` stays there.
    fn zoom(&mut self, to: f32, at: (f32, f32), on: Option<Spring>) -> Result<()> {
        let most = (8.0 / self.fit_scale() / self.s.scale).max(4.0);
        let r = self.room();
        if let Body::Picture { zoom, pan, .. } = &mut self.body {
            let to = to.clamp(1.0, most);
            let f = to / *zoom;
            let d = (at.0 - r.cx() - pan.0, at.1 - r.cy() - pan.1);
            *pan = (pan.0 - d.0 * (f - 1.0), pan.1 - d.1 * (f - 1.0));
            *zoom = to;
        }
        self.settle(on)
    }
    /// No further out than the edges of the window.
    fn settle(&mut self, on: Option<Spring>) -> Result<()> {
        let (r, z, v) = (self.room(), self.fit_scale(), self.view());
        if let Body::Picture { zoom, pan, .. } = &mut self.body {
            let most = |s: f32, room: f32| ((s * z * *zoom - room) / 2.0).max(0.0);
            let (mx, my) = (most(v.w, r.w), most(v.h, r.h));
            *pan = (pan.0.clamp(-mx, mx), pan.1.clamp(-my, my));
        }
        self.place_picture(on)
    }

    // Painting.

    pub fn paint(&mut self, e: &mut Env) -> Result<()> {
        if !self.shown {
            return Ok(());
        }
        let (k, c) = (self.s.scale, e.pal);
        if self.told != self.word {
            self.told = self.word;
            uia::say(self.h(), self.word.unwrap_or_default());
        }
        if std::mem::take(&mut self.bars) {
            self.paint_top(e)?;
        }
        if std::mem::take(&mut self.dirty) {
            let all = Vector2 { X: self.s.w * k, Y: self.s.hgt * k };
            self.hover.visual.SetSize(all)?;
            self.lay_out(e)?;
        }
        if let Body::Pdf { leaf, .. } = &mut self.body {
            leaf.ask(&self.scroll, k);
        }
        if let Some(i) = &mut self.ink {
            i.paint(&self.s, &c)?;
        }
        let body = &self.body;
        let w = self.s.w;
        match body {
            Body::Text { lines, tints, rows, numbers } => {
                let gutter = if *numbers { 58.0 } else { 26.0 };
                self.scroll.paint(|p| {
                    let first = ((p.seen().y - 14.0) / LINE).floor().max(0.0) as usize;
                    let last = ((p.seen().bottom() - 14.0) / LINE).ceil().max(0.0) as usize;
                    for (n, (i, r)) in rows.iter().enumerate().take(last.min(rows.len())).skip(first) {
                        let y = 14.0 + n as f32 * LINE;
                        if *numbers && r.start == 0 {
                            p.rich(&format!("{:>5}", i + 1), rect(4.0, y, 40.0, LINE), style(CODE, 400, c.faint, Align::Left), &[mono(0..5, None)]);
                        }
                        let s = &lines[*i][r.clone()];
                        p.rich(s, rect(gutter, y, w, LINE), style(CODE, 400, c.text, Align::Left), &tinted(s, r.start, &tints[*i], &c));
                    }
                })?;
            }
            Body::Rich { laid, .. } => {
                let heard = &mut self.heard;
                self.scroll.paint(|p| {
                    for h in p.hear(uia::heard(), |p| laid.iter().filter(|l| p.sees(l.r)).for_each(|l| draw_block(p, &c, l))) {
                        if !heard.contains(&h) {
                            heard.push(h);
                        }
                    }
                })?
            }
            Body::Pdf { leaf, .. } => self.scroll.paint(|p| leaf.paint(p, &c))?,
            _ => {}
        }
        if self.play && !matches!(self.body, Body::Wait) {
            self.play = false;
            self.s.show();
        }
        Ok(())
    }
    fn lay_out(&mut self, e: &Env) -> Result<()> {
        let (k, c, w, h) = (self.s.scale, e.pal, self.s.w, self.s.hgt);
        let sh = &e.gfx.shared;
        self.frost.place(rect(0.0, 0.0, (w * k).round(), (TOP * k).round()))?;
        let (mut total, mut low) = (None, 0.0);
        match &mut self.body {
            Body::Wait => {}
            Body::Picture { .. } => {
                if let Some(i) = &mut self.ink {
                    i.dirty = true;
                }
                self.settle(None)?;
            }
            Body::Text { lines, rows, numbers, .. } => {
                let one = sh.rich_size("0000000000", CODE, 400, None, &[mono(0..10, None)]).0 / 10.0;
                let gutter = if *numbers { 58.0 } else { 26.0 };
                let n = ((w - gutter - 24.0) / one.max(1.0)).max(8.0) as usize;
                *rows = broken(lines, n);
                total = Some(rows.len() as f32 * LINE + 28.0);
            }
            Body::Rich { blocks, laid } => {
                *laid = lay(sh, blocks, w);
                total = Some(laid.last().map_or(0.0, |l| l.r.bottom()) + 48.0);
            }
            Body::Pdf { leaf, bar, float } => {
                total = Some(leaf.lay_out(w));
                low = leaf.low();
                leaf.paint_bar(bar, sh, &self.s, &c)?;
                leaf.paint_float(float, &self.s, &c)?;
            }
            Body::Locked { text, wrong } => {
                let (wrong, name) = (*wrong, self.item.shown());
                self.still.paint(w, h, k, |p| {
                    let y = TOP + (h - TOP) / 2.0 - 84.0;
                    p.icon(g::LOCK, rect(0.0, y, w, 46.0), 34.0, c.dim);
                    p.text(name, rect(40.0, y + 54.0, w - 80.0, 22.0), style(15.0, 650, c.text, Align::Center));
                    let b = rect(w / 2.0 - 140.0, y + 88.0, 280.0, 34.0);
                    p.fill(b, 17.0, c.well);
                    p.stroke(b.inset(0.5, 0.5), 16.5, 1.0, if wrong { rgb(0xff453a) } else { c.accent.alpha(0.8) });
                    let room = b.inset(16.0, 0.0);
                    let dots = TextBox { text: "•".repeat(text.len()), ..text.clone() };
                    if dots.is_empty() {
                        p.text(tr("Its password"), room, style(13.5, 400, c.faint, Align::Left));
                    }
                    let caret = kit::edit(p, &c, &dots, room, 13.5);
                    p.fill(caret, 0.75, c.accent);
                    let under = if wrong { tr("That was not it") } else { tr("Enter to open it") };
                    p.text(under, rect(0.0, b.bottom() + 8.0, w, 18.0), style(12.0, 400, if wrong { rgb(0xff453a) } else { c.dim }, Align::Center));
                })?;
            }
            Body::Media { player, frame, near, film, video, size, cover, bar, length, at, on, muted, .. } => {
                let mut r = rect(0.0, TOP, w, h - TOP);
                if let Some(e) = &self.reel {
                    r = rect(r.x + 16.0, r.y + 14.0, r.w - 32.0, (r.h - e.high() - 22.0).max(40.0));
                }
                if *video && size.0 > 0.0 {
                    let turn = self.reel.as_ref().map_or(0, |r| r.turn);
                    let part = self.reel.as_ref().map_or(rect(0.0, 0.0, 1.0, 1.0), |r| r.seen(*at, *on));
                    // What stays of the picture, as it is held, fills the room; a part of that comes closer.
                    let held = if turn % 2 == 1 { (size.1, size.0) } else { *size };
                    let stays = self.reel.as_ref().map_or(part, |r| if r.cropping { part } else { r.crop });
                    let (sw, sh2) = (held.0 * stays.w, held.1 * stays.h);
                    let z = (r.w / sw).min(r.h / sh2);
                    let a = r.center(sw * z, sh2 * z);
                    let a = rect((a.x * k).round(), (a.y * k).round(), (a.w * k).round(), (a.h * k).round());
                    frame.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
                    frame.SetSize(Vector2 { X: a.w, Y: a.h })?;
                    if self.reel.is_some() {
                        frame.SetClip(&frame.Compositor()?.CreateInsetClip()?)?;
                    } else {
                        frame.SetClip(None)?;
                    }
                    // The whole picture, in pixels, without coming closer.
                    let whole = (a.w / stays.w, a.h / stays.h);
                    let by = stays.w / part.w;
                    near.SetScale(Vector3 { X: by, Y: by, Z: 1.0 })?;
                    near.SetOffset(Vector3 { X: -part.x * whole.0 * by, Y: -part.y * whole.1 * by, Z: 0.0 })?;
                    if let Some(e) = &mut self.reel {
                        e.place = rect(a.x / k, a.y / k, a.w / k, a.h / k);
                    }
                    let (fw, fh) = if turn % 2 == 1 { (whole.1.round(), whole.0.round()) } else { (whole.0.round(), whole.1.round()) };
                    film.SetCenterPoint(Vector3 { X: fw / 2.0, Y: fh / 2.0, Z: 0.0 })?;
                    film.SetRotationAngleInDegrees(turn as f32 * 90.0)?;
                    film.SetOffset(Vector3 { X: (whole.0 - fw) / 2.0, Y: (whole.1 - fh) / 2.0, Z: 0.0 })?;
                    if film.Size()? != (Vector2 { X: fw, Y: fh }) {
                        film.SetSize(Vector2 { X: fw, Y: fh })?;
                        // Left to itself the player paints it smaller, with black around it.
                        player.SetSurfaceSize(Size { Width: fw, Height: fh })?;
                    }
                }
                if !*video {
                    let (cover, item, editing) = (cover.clone(), &self.item, self.reel.is_some());
                    self.still.paint(w, h, k, |p| {
                        let s = (h - TOP - 170.0 - if editing { 60.0 } else { 0.0 }).clamp(60.0, 320.0);
                        let a = rect(w / 2.0 - s / 2.0, TOP + 24.0, s, s);
                        match &cover {
                            Some(b) => {
                                p.fill(a.offset(0.0, 3.0), 14.0, Color::BLACK.alpha(0.25));
                                p.image(b, a, 14.0, 1.0);
                            }
                            None => art::sheet(p, a, item.kind, &extension(&item.name), 1.0),
                        }
                        p.text(&util::file_stem(&item.name), rect(24.0, a.bottom() + 14.0, w - 48.0, 24.0), style(15.0, 650, c.text, Align::Center));
                    })?;
                }
                if let Some(r) = &mut self.reel {
                    r.paint_bar(bar, &self.s, &c, *at, *on)?;
                    return r.paint_guide(&self.s, &c, *on);
                }
                let bw = (w - 40.0).min(560.0);
                let b = rect(w / 2.0 - bw / 2.0, h - 62.0, bw, 44.0);
                let (on, muted, at, length, video) = (*on, *muted, *at, *length, *video);
                bar.paint(&self.s, b, |p, s| {
                    p.fill(b, 22.0, if video { rgb(0x1c1c1f).alpha(0.82) } else { c.well });
                    if !video {
                        capsule(p, &c, b);
                    }
                    let c = if video { Palette::new(true, c.accent, 0.5) } else { c };
                    p.stroke_gradient(b.inset(0.5, 0.5), 22.0, 1.0, &[(0.0, Color::WHITE.alpha(0.25)), (1.0, Color::WHITE.alpha(0.08))], false);
                    let play = rect(b.x + 6.0, b.y + 4.0, 36.0, 36.0);
                    p.icon(if on { g::PAUSE } else { g::PLAY }, play, 16.0, c.text);
                    spot(s, play, 18.0, Act::Play);
                    let mute = rect(b.right() - 42.0, play.y, 36.0, 36.0);
                    p.icon(if muted { g::MUTE } else { g::VOLUME[2] }, mute, 14.0, c.text);
                    spot(s, mute, 18.0, Act::Mute);
                    let (l, r) = (rect(play.right() + 4.0, b.y, 44.0, b.h), rect(mute.x - 50.0, b.y, 46.0, b.h));
                    p.text(&date::countdown(at as i64), l, style(12.0, 500, c.dim, Align::Center));
                    p.text(&format!("−{}", date::countdown((length - at).max(0.0) as i64)), r, style(12.0, 500, c.dim, Align::Center));
                    let t = rect(l.right() + 8.0, b.cy() - 2.5, r.x - l.right() - 16.0, 5.0);
                    p.fill(t, 2.5, c.track);
                    let x = t.x + t.w * if length > 0.0 { (at / length).clamp(0.0, 1.0) } else { 0.0 };
                    p.fill(rect(t.x, t.y, (x - t.x).max(5.0), t.h), 2.5, c.text.alpha(0.9));
                    p.circle(x.max(t.x + 5.0), b.cy(), 6.5, Color::WHITE);
                    spot(s, rect(t.x - 4.0, b.y + 6.0, t.w + 8.0, b.h - 12.0), kit::DARK, Act::Seek);
                })?;
            }
            Body::Facts { icon, weight } => {
                let (icon, weight, i) = (icon.clone(), *weight, &self.item);
                self.still.paint(w, h, k, |p| {
                    let s = (w * 0.3).clamp(96.0, 180.0);
                    let a = rect(w * 0.27 - s / 2.0, TOP + (h - TOP - s) / 2.0 - 6.0, s, s);
                    match &icon {
                        Some(b) => p.image_fit(b, a, 1.0),
                        None if i.folder() && i.path.len() <= 3 => art::disk(p, a, 1.0),
                        None if i.folder() => art::folder(p, a, None, 1.0),
                        None => art::sheet(p, a, i.kind, &extension(&i.name), 1.0),
                    }
                    let t = rect(w * 0.27 + s / 2.0 + 26.0, 0.0, w * 0.73 - s / 2.0 - 46.0, 0.0);
                    let name = TextStyle { wrap: true, ..style(20.0, 650, c.text, Align::Left) };
                    let high = p.height(i.shown(), 20.0, 650, t.w).min(80.0);
                    let mut y = TOP + (h - TOP - high - 74.0) / 2.0;
                    p.text(i.shown(), rect(t.x, y, t.w, high + 1.0), name);
                    y += high + 8.0;
                    let mut size = if i.folder() { tr("Calculating…").to_string() } else { bytes(i.size) };
                    if let Some((n, files, done)) = weight {
                        size = format!("{}{}, {}", bytes(n), if done { "" } else { "…" }, plural(files, "file", "files", ["plik", "pliki", "plików"]));
                    }
                    for s in [i.kind.label().to_string(), size, format!("{} {}", tr("Changed"), when(i.modified, util::local_now(), e.h24))] {
                        p.text(&s, rect(t.x, y, t.w, 20.0), style(13.0, 400, c.dim, Align::Left));
                        y += 21.0;
                    }
                })?;
            }
        }
        if let Some(t) = total {
            self.scroll.place(rect(0.0, 0.0, w, h), (TOP, low), t, k)?;
            self.scroll.spoil();
        }
        Ok(())
    }
    fn paint_top(&mut self, e: &Env) -> Result<()> {
        let c = e.pal;
        let (w, k) = (self.s.w, self.s.scale);
        self.lights.paint(&self.s, &c, 18.0, 18.0, self.over_lights, self.active)?;
        let name = self.item.shown().to_string();
        let real = match &self.body {
            _ if self.word.is_some() && self.ink.is_none() => self.word.unwrap_or_default().into(),
            Body::Picture { real, .. } => format!("{} × {}", real.0, real.1),
            Body::Wait | Body::Facts { .. } | Body::Locked { .. } => String::new(),
            _ => format!("{}  ·  {}", self.item.kind.label(), bytes(self.item.size)),
        };
        let active = self.active;
        // While something is drawn: how to get out of it, and how to keep it.
        let flat = matches!(self.body, Body::Picture { flat: true, .. });
        let reads = !self.words.list.is_empty();
        let text = self.is_text();
        let film = matches!(self.body, Body::Media { length, .. } if length > 0.5) || matches!(&self.body, Body::Pdf { leaf, .. } if leaf.count() > 0);
        let video = matches!(self.body, Body::Media { video: true, .. });
        let pages = matches!(self.body, Body::Pdf { .. });
        // What is said while something is changed, whether it can be saved, whether there is anything to save.
        let ink = match (&self.ink, &self.reel, &self.body) {
            (Some(i), ..) => Some((i.says().to_string(), i.full.is_some(), i.sheet.changed())),
            (_, Some(r), _) => Some((r.says(), true, r.changed())),
            (_, _, Body::Pdf { leaf, .. }) if leaf.edit => Some((leaf.says(), true, leaf.changed())),
            _ => None,
        };
        let (drawing, reel) = (self.ink.is_some(), self.reel.is_some());
        let (asking, saving, word, done) = (self.asking.is_some(), self.saving, self.word, self.done);
        self.top.paint(&self.s, rect(0.0, 0.0, w, TOP), |p, s| {
            let ink_color = if active { c.text } else { c.dim };
            let button = |p: &mut Painter, s: &mut Vec<kit::Spot<Act>>, right: bool, x: f32, label: &str, act: Act, on: bool, main: bool| {
                let bw = p.measure(label, 13.0, 600) + 28.0;
                let b = rect(if right { x - bw } else { x }, 9.0, bw, 30.0);
                if main && on {
                    p.fill(b, 15.0, c.accent);
                } else {
                    capsule(p, &c, b);
                }
                p.text(
                    label,
                    b,
                    style(
                        13.0,
                        600,
                        if main && on {
                            Color::WHITE
                        } else if on {
                            c.text
                        } else {
                            c.faint
                        },
                        Align::Center,
                    ),
                );
                if on {
                    spot(s, b.inset(1.5, 1.5), 13.5, act);
                }
                b
            };
            if let Some((says, ready, changed)) = ink {
                let ready = ready && !saving;
                let left = if asking && !saving {
                    button(p, s, false, 86.0, tr("Don't save"), Act::Discard, true, false)
                } else {
                    button(p, s, false, 86.0, tr("Cancel"), Act::Cancel, !saving || !drawing, false)
                };
                let save = button(p, s, true, w - 12.0, tr("Save"), Act::Save, ready && changed, true);
                let mut x = save.x;
                if !asking && drawing {
                    x = button(p, s, true, x - 8.0, tr("Copy"), Act::Copy, ready, false).x;
                }
                if !asking && reel && video {
                    x = button(p, s, true, x - 8.0, "GIF", Act::Gif, ready, false).x;
                }
                let side = (w - x).max(left.right()) + 12.0;
                let r = rect(side, 0.0, w - 2.0 * side, TOP);
                let head = match (asking && !saving, drawing) {
                    (true, true) => tr("Save annotations?"),
                    (true, _) => tr("Save what you changed?"),
                    _ => &name,
                };
                p.text(head, rect(r.x, 7.0, r.w, 19.0), style(13.0, 650, ink_color, Align::Center));
                let under = if saving && done > 0.0 {
                    format!("{} {} %", tr("Saving…"), (done * 100.0).round())
                } else if saving {
                    tr("Saving…").into()
                } else if asking {
                    name.clone()
                } else {
                    word.map_or(says, String::from)
                };
                p.text(&under, rect(r.x, 25.0, r.w, 15.0), style(11.0, 400, c.dim, Align::Center));
                p.fill(rect(0.0, TOP - 1.0, w, 1.0), 0.0, c.line);
                return;
            }
            let nav = rect(86.0, 9.0, 64.0, 30.0);
            capsule(p, &c, nav);
            glyph(p, &c, s, rect(nav.x, nav.y, 32.0, 30.0), g::LEFT, true, Act::Back);
            glyph(p, &c, s, rect(nav.x + 32.0, nav.y, 32.0, 30.0), g::RIGHT, true, Act::Next);
            let label = tr("Open");
            let bw = p.measure(label, 13.0, 600) + 28.0;
            let b = rect(w - bw - 12.0, 9.0, bw, 30.0);
            capsule(p, &c, b);
            p.text(label, b, style(13.0, 600, c.text, Align::Center));
            spot(s, b.inset(1.5, 1.5), 13.5, Act::Open);
            let mut b = b;
            if flat {
                b = rect(b.x - 38.0, 9.0, 30.0, 30.0);
                capsule(p, &c, b);
                glyph(p, &c, s, b, g::EDIT, true, Act::Draw);
            }
            if text {
                b = rect(b.x - 38.0, 9.0, 30.0, 30.0);
                capsule(p, &c, b);
                glyph(p, &c, s, b, g::EDIT, true, Act::Edit);
            }
            if film {
                b = rect(b.x - 38.0, 9.0, 30.0, 30.0);
                capsule(p, &c, b);
                glyph(p, &c, s, b, if pages { g::SIGN } else { g::CUT }, true, Act::Edit);
            }
            if reads {
                b = rect(b.x - 38.0, 9.0, 30.0, 30.0);
                capsule(p, &c, b);
                glyph(p, &c, s, b, g::TEXT, true, Act::Text);
            }
            // In the middle of the window, unless what is beside it needs the place.
            let side = (w - b.x).max(nav.right()) + 12.0;
            let r = rect(side, 0.0, w - 2.0 * side, TOP);
            if real.is_empty() || r.w < 260.0 {
                p.text(&name, r, style(13.5, 650, ink_color, Align::Center));
            } else {
                p.text(&name, rect(r.x, 7.0, r.w, 19.0), style(13.0, 650, ink_color, Align::Center));
                p.text(&real, rect(r.x, 25.0, r.w, 15.0), style(11.0, 400, c.dim, Align::Center));
            }
            p.fill(rect(0.0, TOP - 1.0, w, 1.0), 0.0, c.line);
        })?;
        let mut h = win::Hold { bar: vec![rect(0.0, 0.0, w, TOP).scale(k)], spots: self.top.spots.iter().map(|s| s.r.scale(k)).collect(), big: self.lights.r[2].scale(k), ..Default::default() };
        // A picture is pulled about, and drawn on; so is what a film or a page is cut with.
        h.fingers = match &self.body {
            Body::Picture { .. } => Some(win::May::Two),
            _ if self.ink.is_some() || self.reel.is_some() => Some(win::May::Pull),
            _ => None,
        };
        h.spots.push(self.lights.all().inset(-4.0, -4.0).scale(k));
        win::hold(self.h(), h);
        Ok(())
    }
}
impl Drop for Look {
    fn drop(&mut self) {
        if let Body::Media { player, .. } = &self.body {
            let _ = player.Pause();
            let _ = player.Close();
        }
    }
}

/// Write a picture where it was. What was there goes into the bin; a kind of file that we cannot
/// write gets a PNG beside it. Answers where it is.
fn store_picture(path: &str, p: &Pixels) -> Result<String> {
    let old = Path::new(path);
    let dir = old.parent().ok_or(Error::empty())?;
    let stem = old.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let ext = old.extension().and_then(|s| s.to_str()).unwrap_or("");
    let same = image::savable(ext);
    let to = if same { old.to_path_buf() } else { dir.join(listing::free_name(stem, "png", |n| dir.join(n).exists())) };
    // Whole or not at all: nothing happens to the old one before the new one is there.
    let new = dir.join(format!("~{stem}.new.{}", if same { ext } else { "png" }));
    let done = image::save(&new, p).and_then(|_| {
        // Copies of our own have no need of a second life.
        if same && !old.starts_with(util::data_dir()) {
            let (tx, rx) = std::sync::mpsc::channel();
            folder::work(0, folder::Job::Bin(vec![path.into()]), move |d| _ = tx.send(!d.failed));
            if rx.recv() != Ok(true) || old.exists() {
                return Err(Error::empty());
            }
        }
        std::fs::rename(&new, &to).map_err(Error::from)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done.map(|_| to.to_string_lossy().into_owned())
}
fn within((w, h): (f32, f32), most: (f32, f32), least: (f32, f32)) -> (f32, f32) {
    let k = (most.0 / w).min(most.1 / h).min(1.0);
    ((w * k).max(least.0), (h * k).max(least.1))
}

/// Slow; runs on a thread of its own.
fn find(i: &Item) -> Found {
    let ext = extension(&i.name);
    let facts = || {
        Found::Facts(if i.folder() {
            None
        } else if matches!(i.kind, Kind::App | Kind::Link) {
            apps::icon(&i.path, 256)
        } else {
            apps::thumbnail(&i.path, 512)
        })
    };
    match i.kind {
        Kind::Image if ext == "svg" => std::fs::read(&i.path).map_or_else(|_| facts(), Found::Svg),
        Kind::Image => match (image::load(&i.path, MOST), image::size(&i.path)) {
            (Ok(p), Ok(s)) => Found::Picture(p, s),
            _ => facts(),
        },
        Kind::Pdf => Found::Pdf,
        Kind::Video | Kind::Audio => {
            let open = || StorageFile::GetFileFromPathAsync(&HSTRING::from(&i.path))?.join().and_then(|f| MediaSource::CreateFromStorageFile(&f));
            match open() {
                Ok(s) => Found::Media(s, i.kind == Kind::Video, if i.kind == Kind::Audio { apps::thumbnail(&i.path, 512) } else { None }),
                Err(_) => facts(),
            }
        }
        Kind::Folder | Kind::App | Kind::Link | Kind::Archive | Kind::Disk => facts(),
        _ if super::is_board(&i.path) => match std::fs::read_to_string(&i.path).ok().and_then(|t| super::board::pictures(&t).map(|p| (t, p))) {
            Some((t, p)) => Found::Board(t, p),
            _ => facts(),
        },
        _ => match read(&i.path) {
            Some(t) if i.kind == Kind::Markdown => Found::Rich(markdown::parse(&t)),
            Some(t) => {
                let code = i.kind == Kind::Code || (i.kind == Kind::Other && !ext.is_empty());
                let lines: Vec<String> = t.lines().take(20_000).map(|l| l.replace('\t', "    ")).collect();
                let (tongue, mut state) = (Tongue::of(&ext), Inside::Nothing);
                let tints = lines.iter().map(|l| if code { colouring::line(l, tongue, &mut state) } else { vec![] }).collect();
                Found::Text(lines, tints, code)
            }
            None => facts(),
        },
    }
}
/// A file as text, if it is text: at most the first two megabytes of it.
fn read(path: &str) -> Option<String> {
    use std::io::Read;
    let mut b = vec![];
    std::fs::File::open(path).ok()?.take(2 << 20).read_to_end(&mut b).ok()?;
    let wide = |big: bool| String::from_utf16_lossy(&b[2..].as_chunks::<2>().0.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect::<Vec<_>>());
    if b.starts_with(&[0xff, 0xfe]) {
        return Some(wide(false));
    }
    if b.starts_with(&[0xfe, 0xff]) {
        return Some(wide(true));
    }
    let t = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
    if t.iter().take(8000).any(|c| *c == 0) {
        return None;
    }
    match std::str::from_utf8(t) {
        Ok(s) => Some(s.into()),
        // Cut in the middle of a letter at the end of the two megabytes.
        Err(e) if e.valid_up_to() + 4 > t.len() => Some(String::from_utf8_lossy(&t[..e.valid_up_to()]).into()),
        // From before everybody used UTF-8.
        Err(_) => Some(t.iter().map(|c| *c as char).collect()),
    }
}
/// The size a drawing asks for; a square if it says nothing.
fn svg_size(b: &[u8]) -> (f32, f32) {
    let s = String::from_utf8_lossy(&b[..b.len().min(4000)]).into_owned();
    let Some(tag) = s.find("<svg").map(|i| &s[i..]).map(|t| &t[..t.find('>').unwrap_or(t.len())]) else { return (512.0, 512.0) };
    let value = |name: &str| {
        let i = tag.find(&format!(" {name}=")).or_else(|| tag.find(&format!("\n{name}=")))? + name.len() + 3;
        let q = tag[i - 1..].chars().next()?;
        tag[i..].split(q).next().map(str::to_string)
    };
    let number = |s: String| s.trim_end_matches(|c: char| c.is_alphabetic()).trim().parse::<f32>().ok().filter(|n| *n > 0.0 && !s.ends_with('%'));
    let own = value("width").and_then(number).zip(value("height").and_then(number));
    let boxed = || {
        let v: Vec<f32> = value("viewBox")?.split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
        (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[2], v[3]))
    };
    own.or_else(boxed).unwrap_or((512.0, 512.0))
}

fn mono(at: Range<usize>, color: Option<Color>) -> Run {
    Run { at, mono: true, color, ..Default::default() }
}
pub(super) fn tint(t: Tint, c: &Palette) -> Color {
    let (d, l) = match t {
        Tint::Word => (0xff7ab2, 0xad3da4),
        Tint::String => (0xff8170, 0xd12f1b),
        Tint::Number => (0xd9c97c, 0x272ad8),
        Tint::Comment => (0x7f8c98, 0x707f8c),
        Tint::Name => (0x78c2b3, 0x3e6d8a),
    };
    c.ink(rgb(if c.dark { d } else { l }))
}
/// The colours of a part of a line that begins at byte `from` of it.
fn tinted(s: &str, from: usize, tints: &[(Range<usize>, Tint)], c: &Palette) -> Vec<Run> {
    let mut v = vec![mono(0..s.len(), None)];
    for (r, t) in tints {
        let (a, b) = (r.start.max(from), r.end.min(from + s.len()));
        if a < b {
            v.push(Run { at: a - from..b - from, color: Some(tint(*t, c)), ..Default::default() });
        }
    }
    v
}
/// Lines cut where `n` letters are full.
fn broken(lines: &[String], n: usize) -> Vec<(usize, Range<usize>)> {
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        if l.len() <= n {
            out.push((i, 0..l.len()));
            continue;
        }
        let mut from = 0;
        while from < l.len() || from == 0 {
            let rest = &l[from..];
            let mut end = rest.char_indices().nth(n).map_or(l.len(), |x| from + x.0);
            // Rather between words.
            if end < l.len() {
                if let Some(s) = l[from..end].rfind(' ').filter(|s| *s > rest.len().min(end - from) / 2) {
                    end = from + s + 1;
                }
            }
            out.push((i, from..end));
            if end == from {
                break;
            }
            from = end;
        }
    }
    out
}

/// Pages one below the other, all as wide as the widest allows.
pub fn page_rects(sizes: &[(f32, f32)], w: f32) -> Vec<Rect> {
    let most = sizes.iter().map(|s| s.0).fold(1.0, f32::max);
    let k = (w - 44.0).min(980.0) / most;
    let mut y = 18.0;
    sizes
        .iter()
        .map(|s| {
            let r = rect((w - s.0 * k) / 2.0, y, s.0 * k, s.1 * k);
            y = r.bottom() + 14.0;
            r
        })
        .collect()
}

// Markdown.

fn runs(l: &Line, c: Option<&Palette>) -> Vec<Run> {
    l.marks
        .iter()
        .map(|(r, m)| Run {
            at: r.clone(),
            weight: m.bold.then_some(650),
            italic: m.italic,
            gone: m.gone,
            mono: m.code,
            size: None,
            color: c.filter(|_| m.link).map(|c| c.accent),
            field: c.filter(|_| m.code).map(|c| c.track),
        })
        .collect()
}
const BODY: f32 = 14.5;
pub(super) fn lay(sh: &rancor_compose::painter::Shared, blocks: &[Block], w: f32) -> Vec<Laid> {
    let wide = (w - 72.0).min(720.0);
    let x = (w - wide) / 2.0;
    let mut y = 26.0;
    let mut out: Vec<Laid> = vec![];
    for b in blocks {
        let high = |l: &Line, size: f32, weight: u16, w: f32| sh.rich_size(if l.text.is_empty() { " " } else { &l.text }, size, weight, Some(w), &runs(l, None)).1;
        let (mut size, mut cols, mut rows) = (BODY, vec![], vec![]);
        // Room above, and height.
        let (gap, h, inset) = match b {
            Block::Heading(n, l) => {
                size = [28.0, 22.0, 18.0, 16.0, 14.5, 13.5][(*n as usize - 1).min(5)];
                (if out.is_empty() { 0.0 } else { size * 1.05 }, high(l, size, 700, wide) + if *n <= 2 { 8.0 } else { 0.0 }, 0.0)
            }
            Block::Para(l) => (12.0, high(l, BODY, 400, wide), 0.0),
            Block::Item(d, _, _, l) => {
                let i = 26.0 + *d as f32 * 22.0;
                (if matches!(out.last(), Some(Laid { what: Block::Item(..), .. })) { 5.0 } else { 12.0 }, high(l, BODY, 400, wide - i), i)
            }
            Block::Quote(l) => (14.0, high(l, BODY, 400, wide - 20.0) + 8.0, 20.0),
            Block::Code(_, v) => (14.0, v.len().max(1) as f32 * LINE + 26.0, 0.0),
            Block::Rule => (18.0, 1.0, 0.0),
            Block::Table(t) => {
                let n = t[0].len().max(1);
                // As wide as its longest cell asks for, if all of them have room.
                let ask: Vec<f32> = (0..n).map(|i| t.iter().map(|r| sh.rich_size(&r[i].text, 13.0, 600, None, &runs(&r[i], None)).0 + 24.0).fold(48.0, f32::max)).collect();
                let all: f32 = ask.iter().sum();
                cols = if all <= wide { ask } else { ask.iter().map(|a| (a / all * wide).max(48.0)).collect() };
                rows = t.iter().enumerate().map(|(i, r)| r.iter().zip(&cols).map(|(l, w)| high(l, 13.0, if i == 0 { 600 } else { 400 }, w - 24.0)).fold(17.0, f32::max) + 14.0).collect();
                (14.0, rows.iter().sum(), 0.0)
            }
        };
        y += gap;
        out.push(Laid { r: rect(x + inset, y, wide - inset, h), what: b.clone(), size, cols, rows });
        y += h;
    }
    out
}
pub(super) fn draw_block(p: &Painter, c: &Palette, l: &Laid) {
    let r = l.r;
    let text = |t: &Line, r: Rect, size: f32, weight: u16, col: Color| {
        p.rich(&t.text, r, TextStyle { wrap: true, ..style(size, weight, col, Align::Left) }, &runs(t, Some(c)));
    };
    match &l.what {
        Block::Heading(n, t) => {
            text(t, r, l.size, 700, c.text);
            if *n <= 2 {
                p.fill(rect(r.x, r.bottom() - 1.0, r.w, 1.0), 0.0, c.line);
            }
        }
        Block::Para(t) => text(t, r, l.size, 400, c.text),
        Block::Item(d, mark, done, t) => {
            let m = rect(r.x - 26.0, r.y, 20.0, 20.0);
            match done {
                Some(on) => {
                    let b = rect(m.x + 4.0, r.y + 2.5, 15.0, 15.0);
                    if *on {
                        p.fill(b, 4.5, c.accent);
                        p.icon(g::CHECK, b, 9.0, c.on_accent);
                    } else {
                        p.stroke(b.inset(0.5, 0.5), 4.5, 1.2, c.faint);
                    }
                }
                None if mark == "•" => {
                    let (x, y) = (m.right() - 6.0, r.y + 10.0);
                    if d % 2 == 0 {
                        p.circle(x, y, 2.6, c.dim);
                    } else {
                        p.stroke(rect(x - 2.6, y - 2.6, 5.2, 5.2), 2.6, 1.0, c.dim);
                    }
                }
                None => p.text(mark, rect(m.x - 14.0, r.y, 34.0, 20.0), style(BODY, 400, c.dim, Align::Right)),
            }
            text(t, r, l.size, 400, if *done == Some(true) { c.dim } else { c.text });
        }
        Block::Quote(t) => {
            p.fill(rect(r.x - 20.0, r.y, 3.5, r.h), 1.75, c.accent.alpha(0.6));
            text(t, r.inset(0.0, 4.0), l.size, 400, c.dim);
        }
        Block::Rule => p.fill(r, 0.0, c.line),
        Block::Code(lang, v) => {
            p.fill(r, 10.0, c.well);
            p.stroke(r.inset(0.5, 0.5), 10.0, 1.0, c.line);
            let (t, mut state) = (Tongue::of(lang), Inside::Nothing);
            for (i, s) in v.iter().enumerate() {
                let parts = if lang.is_empty() || lang == "text" { vec![] } else { colouring::line(s, t, &mut state) };
                let q = rect(r.x + 14.0, r.y + 13.0 + i as f32 * LINE, r.w - 22.0, LINE);
                // No wider than the box; the end of a very long line is not worth another one.
                let fits = (q.w / 7.0) as usize;
                let s: String = if s.chars().count() > fits { s.chars().take(fits.saturating_sub(1)).chain(['…']).collect() } else { s.clone() };
                p.rich(&s, q, style(CODE, 400, c.text, Align::Left), &tinted(&s, 0, &parts, c));
            }
        }
        Block::Table(t) => {
            let w: f32 = l.cols.iter().sum();
            let all = rect(r.x, r.y, w, r.h);
            p.fill(rect(all.x, all.y, w, l.rows[0]), 8.0, c.well);
            let mut y = r.y;
            for (i, (row, h)) in t.iter().zip(&l.rows).enumerate() {
                let mut x = r.x;
                for (cell, w) in row.iter().zip(&l.cols) {
                    text(cell, rect(x + 12.0, y + 7.0, w - 24.0, h - 14.0), 13.0, if i == 0 { 600 } else { 400 }, c.text);
                    x += w;
                }
                y += h;
                if i + 1 < t.len() {
                    p.fill(rect(all.x, y - 0.5, w, 1.0), 0.0, c.line);
                }
            }
            p.stroke(all.inset(0.5, 0.5), 8.0, 1.0, c.line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_lines_are_cut_between_words() {
        let v = vec!["short".to_string(), String::new(), "one two three four".into(), "zażółćgęśląjaźń".into()];
        let r = broken(&v, 10);
        let s: Vec<&str> = r.iter().map(|(i, r)| &v[*i][r.clone()]).collect();
        assert_eq!(s, ["short", "", "one two ", "three four", "zażółćgęśl", "ąjaźń"]);
    }
    #[test]
    fn drawings_say_how_big_they_are() {
        let v = |s: &str| svg_size(s.as_bytes());
        assert_eq!(v(r#"<svg xmlns="x" width="24px" height='12'>"#), (24.0, 12.0));
        assert_eq!(v(r#"<?xml?><svg width="100%" height="100%" viewBox="0 0 64 32">"#), (64.0, 32.0));
        assert_eq!(v("<svg>"), (512.0, 512.0));
        assert_eq!(v("no"), (512.0, 512.0));
    }
}

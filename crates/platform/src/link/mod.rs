//! Another computer or an Android phone in the net at home: finding it, getting to know it, and an encrypted line for as
//! long as both are there. Who does not belong to us is not let in, except while somebody here looks for new ones.
mod files;
mod hold;
mod tls;

use crate::{util, util::thread, Post};
pub use hold::pad;
use rancor_core::link::{pair_packet, seen_by_both, Friend, Packet, Pair, Reach, Side, Step, Who, Why, LAST, LONG, PORT, REACH, SHORT};
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Result, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
pub use tls::{forget, Own};
use windows::Win32::Networking::WinSock::{WSAIoctl, SIO_KEEPALIVE_VALS, SOCKET};

/// So many strangers are listened to while we look for new ones, and so many greetings go on at once.
const STRANGERS: usize = 20;
const GREETINGS: usize = 12;
/// While we look for new ones we call every now and then.
const AGAIN: Duration = Duration::from_secs(3);
/// A picture that comes with a notification or a song.
const PICTURE: u64 = 3 << 20;

pub struct Setup {
    pub me: Who,
    pub own: Own,
    pub der: Vec<u8>,
    pub friends: Vec<Friend>,
    /// Where files go.
    pub dir: PathBuf,
    /// Everywhere, or only one of the addresses of this computer itself, for trying it out.
    pub at: Ipv4Addr,
    /// Call these as well.
    pub also: Vec<Ipv4Addr>,
}
pub enum Cmd {
    /// Who belongs to us, and what they may do.
    Friends(Vec<Friend>),
    /// Look for new ones, and let them in as far as asking; or no longer.
    Meet(bool),
    /// We are here. After waking up, and in another net.
    Call,
    Pair(String),
    /// What somebody here says to the code that both show.
    Answer(String, bool),
    /// It does not belong to us any more.
    Leave(String),
    Say(String, Packet),
    Send(String, Vec<String>),
    /// No more of this file.
    Stop(u32),
    /// The pointer may go over to the others right now.
    Free(bool),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Somebody else has the door they all knock on.
    Taken,
    /// Those that could be asked.
    Near(Vec<Who>),
    Here(Who),
    Gone(String),
    /// Both show this. We have to say yes if it asked us.
    Code(String, String, bool),
    Paired(Friend),
    Over(String, Why),
    Left(String),
    /// Where a friend was found.
    At(String, String),
    /// Something it says, and the picture that came with it.
    Got(String, Packet, Option<Vec<u8>>),
    /// A file on its way: its number, from or to whom, whether it comes, its name, how much there is and how much of it is done.
    Load(u32, String, bool, String, u64, u64),
    /// One has come and lies here; or it did not work.
    Came(u32, String, Option<String>),
    Sent(u32, String, bool),
    /// The pointer is over there now, or here again.
    Went(Option<String>),
    /// The other computer stands on this side of ours, says the other one.
    Stands(String, Side),
    /// Somebody over there holds our pointer, or no longer.
    Held(Option<String>),
}

enum In {
    Cmd(Cmd),
    End,
    Called(Who, Ipv4Addr),
    Came(Box<Line>, tls::Reader),
    Tried(String),
    Line(u32, Packet),
    Ended(u32),
    /// Our pointer went over, or came back.
    Went(Option<String>),
}
/// What goes to the writer of a line.
enum Out {
    Packet(Packet),
    Reach(Reach),
}
type Pipe = Sender<Out>;

/// A line to somebody, with whoever they are.
struct Line {
    n: u32,
    who: Who,
    der: Vec<u8>,
    ip: Ipv4Addr,
    out: Pipe,
    sock: TcpStream,
}
impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.sock.shutdown(Shutdown::Both);
    }
}

/// What everybody who opens the door has to know.
struct Shared {
    me: Who,
    own: Own,
    der: Vec<u8>,
    at: Ipv4Addr,
    dir: PathBuf,
    friends: Mutex<Vec<Friend>>,
    meeting: AtomicBool,
    stop: AtomicBool,
    stops: files::Stops,
    greeting: AtomicUsize,
    lines: AtomicUsize,
    tx: Sender<In>,
    post: Post<Event>,
}
impl Shared {
    fn friend(&self, id: &str) -> Option<Friend> {
        self.friends.lock().unwrap().iter().find(|f| f.id == id).cloned()
    }
    /// Is somebody with this name let as far as showing who they are?
    fn welcome(&self, id: &str) -> bool {
        id != self.me.id && (self.meeting.load(SeqCst) || self.friend(id).is_some())
    }
    fn tell(&self, m: In) {
        let _ = self.tx.send(m);
    }
}

fn near(a: Ipv4Addr) -> bool {
    a.is_private() || a.is_loopback() || a.is_link_local()
}
fn four(a: SocketAddr) -> Option<Ipv4Addr> {
    match a.ip() {
        IpAddr::V4(a) if near(a) => Some(a),
        _ => None,
    }
}
/// The hash of a certificate. Never empty for two of them to be the same.
fn print(der: &[u8]) -> Option<String> {
    Some(util::sha256(der)).filter(|s| s.len() == 64)
}
/// Windows looks itself whether the other one is still there, as a computer that was put to sleep does not say so.
fn keep_alive(s: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    let v = [1u32, 20_000, 4000];
    let mut n = 0;
    unsafe {
        WSAIoctl(SOCKET(s.as_raw_socket() as usize), SIO_KEEPALIVE_VALS, Some(v.as_ptr() as *const _), 12, None, 0, &mut n, None, None);
    }
}
/// The first line, before anything is safe. Letter by letter, as the greeting that follows is not ours to read.
fn first(s: &mut TcpStream) -> Result<Vec<u8>> {
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let end = Instant::now() + Duration::from_secs(5);
    let (mut v, mut b) = (vec![], [0u8; 1]);
    while v.len() < SHORT && Instant::now() < end {
        if s.read(&mut b)? == 0 {
            break;
        }
        if b[0] == b'\n' {
            return Ok(v);
        }
        v.push(b[0]);
    }
    Err(ErrorKind::InvalidData.into())
}

/// Only so many at a time.
struct Turn(Arc<Shared>);
impl Turn {
    fn take(s: &Arc<Shared>) -> Option<Turn> {
        let t = Turn(s.clone());
        (s.greeting.fetch_add(1, SeqCst) < GREETINGS).then_some(t)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.0.greeting.fetch_sub(1, SeqCst);
    }
}

/// Somebody knocked: they have found us.
fn let_in(s: &Arc<Shared>, mut sock: TcpStream, ip: Ipv4Addr) -> Option<()> {
    let p = Packet::read(&first(&mut sock).ok()?)?;
    let w = Who::read(&p)?;
    if !Who::meant(&p, &s.me.id) || !s.welcome(&w.id) || w.version != rancor_core::link::VERSION {
        return None;
    }
    greet(s, sock, ip, w, false)
}
/// We heard somebody, and knock.
fn knock(s: &Arc<Shared>, w: Who, ip: Ipv4Addr) -> Option<()> {
    let mut sock = TcpStream::connect_timeout(&SocketAddr::from((ip, w.port)), Duration::from_secs(4)).ok()?;
    sock.set_write_timeout(Some(Duration::from_secs(4))).ok()?;
    sock.write_all(&s.me.knock(&w).line(util::now_ms())).ok()?;
    greet(s, sock, ip, w, true)
}
fn greet(s: &Arc<Shared>, sock: TcpStream, ip: Ipv4Addr, w: Who, server: bool) -> Option<()> {
    keep_alive(&sock);
    let (mut r, mut out, der) = tls::open(sock, &s.own, server).ok()?;
    let print = print(&der)?;
    // The name it goes by is written in its certificate, and a friend is who it was before.
    if tls::inside(&der)?.1 != w.id || s.friend(&w.id).is_some_and(|f| f.print != print) {
        return None;
    }
    out.write_all(&s.me.all().line(util::now_ms())).ok()?;
    r.patience(Some(Duration::from_secs(8))).ok()?;
    let who = Who::read(&Packet::read(&r.line(64 << 10).ok()??)?)?;
    if who.id != w.id || who.version != w.version || who.name.is_empty() {
        return None;
    }
    r.patience(None).ok()?;
    let sock = out.socket().ok()?;
    let (tx, rx) = channel::<Out>();
    let n = s.lines.fetch_add(1, SeqCst) as u32;
    thread("link out", move || {
        while let Ok(m) = rx.recv() {
            // What has gathered meanwhile goes in one piece, and the pointer does not wait for its own past.
            let mut b = vec![];
            let mut moves: Vec<Reach> = vec![];
            for m in std::iter::once(m).chain(rx.try_iter()) {
                match m {
                    Out::Reach(r) => moves.push(r),
                    Out::Packet(p) => {
                        if !moves.is_empty() {
                            b.extend(Reach::pack(&std::mem::take(&mut moves)).line(util::now_ms()));
                        }
                        b.extend(p.line(util::now_ms()));
                    }
                }
            }
            if !moves.is_empty() {
                b.extend(Reach::pack(&moves).line(util::now_ms()));
            }
            if out.write_all(&b).is_err() {
                break;
            }
        }
        if let Ok(s) = out.socket() {
            let _ = s.shutdown(Shutdown::Both);
        }
    });
    s.tell(In::Came(Box::new(Line { n, who: Who { port: w.port, ..who }, der, ip, out: tx, sock }), r));
    Some(())
}
/// Everything the other one says, until it is over.
fn listen(s: Arc<Shared>, n: u32, id: String, der: Vec<u8>, ip: Ipv4Addr, out: Pipe, mut r: tls::Reader) {
    thread("link in", move || {
        let mut held = hold::Held::default();
        loop {
            // Asked anew each time: it may have been sent away since.
            let friend = s.friend(&id);
            let most = if friend.is_some() { LONG } else { SHORT };
            let Ok(Some(line)) = r.line(most) else { break };
            let Some(p) = Packet::read(&line) else { continue };
            let friend = s.friend(&id);
            match friend {
                // The pointer does not take a detour.
                Some(f) if p.kind == REACH => {
                    for m in Reach::read(&p) {
                        match m {
                            Reach::Stands(side) => (s.post)(Event::Stands(id.clone(), side)),
                            Reach::Back(at) => hold::back(&id, Some(at)),
                            Reach::Over => {
                                hold::back(&id, None);
                                if held.let_go() {
                                    (s.post)(Event::Held(None));
                                }
                            }
                            _ if f.reach => {
                                let was = held.on();
                                if let Some(at) = held.take(m, f.side) {
                                    let _ = out.send(Out::Reach(Reach::Back(at)));
                                }
                                if held.on() != was {
                                    (s.post)(Event::Held(held.on().then(|| id.clone())));
                                }
                            }
                            _ if held.let_go() => {
                                (s.post)(Event::Held(None));
                                let _ = out.send(Out::Reach(Reach::Over));
                            }
                            // Not allowed here: it gets its pointer back.
                            Reach::Comes(_) => _ = out.send(Out::Reach(Reach::Over)),
                            _ => {}
                        }
                    }
                }
                Some(_) => match p.load {
                    Some((size, port)) if p.kind == "kdeconnect.share.request" => files::fetch(&s, &id, &der, ip, p, size, port),
                    Some((size, port)) => {
                        let (s, id, der) = (s.clone(), id.clone(), der.clone());
                        thread("link picture", move || {
                            let b = size.filter(|n| *n <= PICTURE).and_then(|n| files::small(&s, &der, ip, port, n).ok());
                            (s.post)(Event::Got(id, p, b));
                        });
                    }
                    None if p.kind == "kdeconnect.pair" => s.tell(In::Line(n, p)),
                    None => (s.post)(Event::Got(id.clone(), p, None)),
                },
                None if p.kind == "kdeconnect.pair" => s.tell(In::Line(n, p)),
                None => {}
            }
        }
        if held.let_go() {
            (s.post)(Event::Held(None));
        }
        s.tell(In::Ended(n));
    });
}

/// Connected to the others for as long as this lives.
pub struct Link(Sender<In>);
impl Link {
    pub fn start(setup: Setup, post: Post<Event>) -> Result<Link> {
        let (tx, rx) = channel();
        let udp = UdpSocket::bind((setup.at, PORT));
        let door = (PORT..LAST).find_map(|p| TcpListener::bind((setup.at, p)).ok()).ok_or(ErrorKind::AddrInUse)?;
        let mut me = setup.me;
        me.port = door.local_addr()?.port();
        let s = Arc::new(Shared {
            me,
            own: setup.own,
            der: setup.der,
            at: setup.at,
            dir: setup.dir,
            friends: Mutex::new(setup.friends),
            meeting: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            stops: files::Stops::default(),
            greeting: AtomicUsize::new(0),
            lines: AtomicUsize::new(1),
            tx: tx.clone(),
            post,
        });
        let door_at = door.local_addr()?;
        let k = s.clone();
        thread("link door", move || {
            for c in door.incoming() {
                if k.stop.load(SeqCst) {
                    break;
                }
                let Ok(c) = c else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let Some(ip) = c.peer_addr().ok().and_then(four) else { continue };
                if let Some(t) = Turn::take(&k) {
                    let s = k.clone();
                    thread("link greeting", move || {
                        let _t = t;
                        let_in(&s, c, ip);
                    });
                }
            }
        });
        let ears = udp.as_ref().ok().and_then(|u| u.local_addr().ok());
        match &udp {
            Ok(u) => {
                let (u, k) = (u.try_clone()?, s.clone());
                thread("link ears", move || {
                    let mut b = vec![0u8; SHORT];
                    while !k.stop.load(SeqCst) {
                        // Windows also reports here that nobody was at home where we called.
                        let Ok((n, from)) = u.recv_from(&mut b) else {
                            std::thread::sleep(Duration::from_millis(20));
                            continue;
                        };
                        let w = Packet::read(&b[..n]).and_then(|p| Who::read(&p));
                        if let (Some(w), Some(ip)) = (w.filter(|w| w.port != 0 && w.version == rancor_core::link::VERSION && k.welcome(&w.id)), four(from)) {
                            k.tell(In::Called(w, ip));
                        }
                    }
                });
            }
            Err(_) => (s.post)(Event::Taken),
        }
        let mut m =
            Middle { s, also: setup.also, udp: udp.ok(), lines: vec![], pairs: HashMap::new(), tried: HashMap::new(), knocking: HashSet::new(), free: true, watch: None, called: Instant::now() };
        let own = tx.clone();
        thread("link", move || {
            m.call();
            loop {
                let due = m.pairs.values().filter_map(|p| p.until()).min().map(|t| Duration::from_secs((t - util::now()).clamp(0, 60) as u64) + Duration::from_millis(100));
                // Somebody who has just begun to look as well did not hear us the first time.
                let again = m.s.meeting.load(SeqCst).then(|| AGAIN.saturating_sub(m.called.elapsed()));
                let got = match [due, again].into_iter().flatten().min() {
                    Some(t) => rx.recv_timeout(t),
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match got {
                    Ok(In::End) | Err(RecvTimeoutError::Disconnected) => break,
                    Ok(x) => m.take(x),
                    Err(RecvTimeoutError::Timeout) => {}
                }
                m.late();
                if m.s.meeting.load(SeqCst) && m.called.elapsed() >= AGAIN {
                    m.call();
                }
            }
            // Wake those who wait for somebody, so that they see it is over.
            m.s.stop.store(true, SeqCst);
            m.watch = None;
            hold::all_back();
            m.lines.clear();
            let own = |a: SocketAddr| SocketAddr::from((if a.ip().is_unspecified() { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { a.ip() }, a.port()));
            let _ = TcpStream::connect_timeout(&own(door_at), Duration::from_millis(300));
            if let (Some(u), Some(a)) = (&m.udp, ears) {
                let _ = u.send_to(b"\n", own(a));
            }
        });
        Ok(Link(own))
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.0.send(In::Cmd(c));
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.0.send(In::End);
    }
}

struct Middle {
    s: Arc<Shared>,
    also: Vec<Ipv4Addr>,
    udp: Option<UdpSocket>,
    /// The newest line to somebody is the last one here. Both may have knocked at the same time; then there are two.
    lines: Vec<Line>,
    pairs: HashMap<String, Pair>,
    tried: HashMap<String, Instant>,
    knocking: HashSet<String>,
    free: bool,
    watch: Option<hold::Watch>,
    called: Instant,
}
impl Middle {
    fn line(&self, id: &str) -> Option<&Line> {
        self.lines.iter().rev().find(|l| l.who.id == id)
    }
    fn say(&self, id: &str, p: Packet) {
        if let Some(l) = self.line(id) {
            let _ = l.out.send(Out::Packet(p));
        }
    }
    /// Tell everybody who is not here yet that we are.
    fn call(&mut self) {
        self.called = Instant::now();
        let Some(u) = &self.udp else { return };
        let b = self.s.me.call().line(util::now_ms());
        let mut to: Vec<Ipv4Addr> = self.also.clone();
        let friends = self.s.friends.lock().unwrap().clone();
        to.extend(friends.iter().filter(|f| self.line(&f.id).is_none()).filter_map(|f| f.at.parse::<Ipv4Addr>().ok()).filter(|a| near(*a) && a.is_loopback() == self.s.at.is_loopback()));
        if self.s.at.is_unspecified() && (self.s.meeting.load(SeqCst) || friends.iter().any(|f| self.line(&f.id).is_none())) {
            let _ = u.set_broadcast(true);
            to.push(Ipv4Addr::BROADCAST);
        }
        to.sort();
        to.dedup();
        for a in to {
            let _ = u.send_to(&b, (a, PORT));
        }
    }
    /// The strangers that could be asked.
    fn near(&self) {
        let mut v: Vec<Who> = vec![];
        for l in &self.lines {
            if self.s.friend(&l.who.id).is_none() && !v.iter().any(|w| w.id == l.who.id) {
                v.push(l.who.clone());
            }
        }
        (self.s.post)(Event::Near(v));
    }
    /// Watch the edges towards those who are here.
    fn edges(&mut self) {
        let v: Vec<(String, Side, Pipe)> = self
            .s
            .friends
            .lock()
            .unwrap()
            .iter()
            .filter(|f| f.reach && self.free)
            .filter_map(|f| self.line(&f.id).filter(|l| l.who.can(REACH)).map(|l| (f.id.clone(), f.side, l.out.clone())))
            .collect();
        let now: Vec<(String, Side)> = v.iter().map(|x| (x.0.clone(), x.1)).collect();
        if self.watch.as_ref().map_or(&[][..], |w| &w.what) == now && self.watch.as_ref().is_none_or(|w| w.lines == self.lines.iter().map(|l| l.n).collect::<Vec<_>>()) {
            return;
        }
        self.watch = None;
        if !v.is_empty() {
            let tx = self.s.tx.clone();
            self.watch = Some(hold::Watch::start(v, self.lines.iter().map(|l| l.n).collect(), move |id| _ = tx.send(In::Went(id))));
        }
    }
    fn steps(&mut self, id: &str, steps: Vec<Step>) {
        for x in steps {
            match x {
                Step::Say(yes, at) => self.say(id, pair_packet(yes, at)),
                Step::Show(at, ask) => {
                    let Some(l) = self.line(id) else { continue };
                    let keys = (tls::inside(&self.s.der), tls::inside(&l.der));
                    let (Some(a), Some(b)) = keys else { continue };
                    let code = util::sha256(&seen_by_both(&a.0, &b.0, at));
                    if code.len() == 64 {
                        (self.s.post)(Event::Code(id.into(), code[..8].to_uppercase(), ask));
                    }
                }
                Step::Done => {
                    let Some((l, p)) = self.line(id).and_then(|l| Some((l, print(&l.der)?))) else { continue };
                    let f = Friend::new(&l.who, p, l.ip.to_string());
                    let who = l.who.clone();
                    {
                        let mut all = self.s.friends.lock().unwrap();
                        all.retain(|x| x.id != f.id);
                        all.push(f.clone());
                    }
                    (self.s.post)(Event::Paired(f));
                    (self.s.post)(Event::Here(who));
                    self.near();
                }
                Step::Over(w) => (self.s.post)(Event::Over(id.into(), w)),
                Step::Left => {
                    self.s.friends.lock().unwrap().retain(|f| f.id != id);
                    (self.s.post)(Event::Left(id.into()));
                    self.edges();
                }
            }
        }
    }
    fn pair(&mut self, id: &str, f: impl FnOnce(&mut Pair) -> Vec<Step>) {
        let is = self.s.friend(id).is_some();
        let p = self.pairs.entry(id.into()).or_insert(if is { Pair::Yes } else { Pair::No });
        let v = f(p);
        if matches!(p, Pair::No | Pair::Yes) {
            self.pairs.remove(id);
        }
        self.steps(id, v);
    }
    fn late(&mut self) {
        let now = util::now();
        let ids: Vec<String> = self.pairs.iter().filter(|p| p.1.until().is_some_and(|t| t <= now)).map(|p| p.0.clone()).collect();
        for id in ids {
            self.pair(&id, |p| p.late(now));
        }
    }
    fn take(&mut self, m: In) {
        match m {
            In::Called(w, ip) => {
                self.tried.retain(|_, t| t.elapsed() < Duration::from_millis(700));
                let full = self.lines.len() >= STRANGERS && self.s.friend(&w.id).is_none();
                if self.line(&w.id).is_some() && self.s.friend(&w.id).is_none() || full || self.tried.contains_key(&w.id) || self.knocking.len() >= GREETINGS {
                    return;
                }
                self.tried.insert(w.id.clone(), Instant::now());
                if !self.knocking.insert(w.id.clone()) {
                    return;
                }
                let s = self.s.clone();
                thread("link knock", move || {
                    let id = w.id.clone();
                    knock(&s, w, ip);
                    s.tell(In::Tried(id));
                });
            }
            In::Tried(id) => _ = self.knocking.remove(&id),
            In::Came(l, r) => {
                let id = l.who.id.clone();
                let friend = self.s.friend(&id);
                if !self.s.welcome(&id) || friend.is_none() && self.lines.len() >= STRANGERS {
                    return;
                }
                let new = self.line(&id).is_none();
                // Two are enough for one that knocked while we did; what is older has been given up over there.
                let mine: Vec<u32> = self.lines.iter().filter(|x| x.who.id == id).map(|x| x.n).collect();
                if mine.len() > 1 {
                    self.lines.retain(|x| x.n != mine[0]);
                }
                listen(self.s.clone(), l.n, id.clone(), l.der.clone(), l.ip, l.out.clone(), r);
                let (who, ip) = (l.who.clone(), l.ip.to_string());
                self.lines.push(*l);
                match friend {
                    Some(f) => {
                        if f.at != ip {
                            (self.s.post)(Event::At(id.clone(), ip));
                        }
                        if new {
                            (self.s.post)(Event::Here(who));
                        }
                        if f.reach {
                            self.say(&id, Reach::Stands(f.side.other()).packet());
                        }
                        self.edges();
                    }
                    None => self.near(),
                }
            }
            In::Line(n, p) => {
                let Some(id) = self.lines.iter().find(|l| l.n == n).map(|l| l.who.id.clone()) else { return };
                let now = util::now();
                self.pair(&id, |x| x.heard(&p, now));
            }
            In::Ended(n) => {
                let Some(i) = self.lines.iter().position(|l| l.n == n) else { return };
                let l = self.lines.remove(i);
                let id = l.who.id.clone();
                if self.line(&id).is_some() {
                    return self.edges();
                }
                hold::back(&id, None);
                if self.pairs.remove(&id).is_some() {
                    (self.s.post)(Event::Over(id.clone(), Why::Late));
                }
                if self.s.friend(&id).is_some() {
                    (self.s.post)(Event::Gone(id));
                    self.edges();
                } else {
                    self.near();
                }
            }
            In::Went(id) => (self.s.post)(Event::Went(id)),
            In::Cmd(c) => self.cmd(c),
            In::End => {}
        }
    }
    fn cmd(&mut self, c: Cmd) {
        match c {
            Cmd::Friends(v) => {
                let old = std::mem::replace(&mut *self.s.friends.lock().unwrap(), v.clone());
                for f in &v {
                    let was = old.iter().find(|o| o.id == f.id);
                    if was.is_none_or(|w| (w.side, w.reach) != (f.side, f.reach)) && f.reach {
                        self.say(&f.id, Reach::Stands(f.side.other()).packet());
                    }
                    if was.is_some_and(|w| w.reach && !f.reach) {
                        hold::back(&f.id, None);
                        self.say(&f.id, Reach::Over.packet());
                    }
                }
                let gone = |id: &str| old.iter().any(|o| o.id == id) && !v.iter().any(|f| f.id == id);
                self.lines.retain(|l| !gone(&l.who.id));
                self.edges();
            }
            Cmd::Meet(on) => {
                self.s.meeting.store(on, SeqCst);
                if on {
                    self.call();
                } else {
                    let ids: Vec<String> = self.pairs.keys().cloned().collect();
                    for id in ids {
                        self.pair(&id, |p| p.answer(false));
                    }
                    let friends: Vec<String> = self.s.friends.lock().unwrap().iter().map(|f| f.id.clone()).collect();
                    self.lines.retain(|l| friends.contains(&l.who.id));
                }
                self.near();
            }
            Cmd::Call => self.call(),
            Cmd::Pair(id) => {
                let now = util::now();
                self.pair(&id, |p| p.ask(now));
            }
            Cmd::Answer(id, yes) => self.pair(&id, |p| p.answer(yes)),
            Cmd::Leave(id) => {
                self.say(&id, pair_packet(false, None));
                self.pairs.remove(&id);
                hold::back(&id, None);
                self.s.friends.lock().unwrap().retain(|f| f.id != id);
                // What was said last still has to get there.
                let gone: Vec<TcpStream> = self.lines.iter().filter(|l| l.who.id == id).filter_map(|l| l.sock.try_clone().ok()).collect();
                thread("link end", move || {
                    std::thread::sleep(Duration::from_millis(400));
                    gone.iter().for_each(|s| _ = s.shutdown(Shutdown::Both));
                });
                self.edges();
            }
            Cmd::Say(id, p) => self.say(&id, p),
            Cmd::Send(id, all) => {
                if let Some(l) = self.line(&id) {
                    files::send(&self.s, &id, &l.der, l.ip, l.out.clone(), all);
                }
            }
            Cmd::Stop(n) => self.s.stops.stop(n),
            Cmd::Free(on) => {
                self.free = on;
                self.edges();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rancor_core::link::{Kind, VERSION};
    use serde_json::json;
    use std::sync::mpsc::Receiver;

    struct One {
        link: Option<Link>,
        id: String,
        rx: Receiver<Event>,
        dir: PathBuf,
    }
    impl One {
        fn new(c: char, at: [u8; 4], also: [u8; 4], friends: Vec<Friend>, own: Option<Vec<u8>>) -> (One, Vec<u8>) {
            let id = c.to_string().repeat(32);
            let (own, der) = match own {
                Some(d) => (Own::load(&id, &d).unwrap(), d),
                None => Own::make(&id).unwrap(),
            };
            let dir = std::env::temp_dir().join(format!("rancor-link-{}-{c}", std::process::id()));
            let me = Who { id: id.clone(), name: format!("Computer {c}"), kind: Kind::Laptop, port: 0, version: VERSION, takes: vec![] };
            let (tx, rx) = channel();
            let tx = Mutex::new(tx);
            let s = Setup { me, own, der: der.clone(), friends, dir: dir.clone(), at: at.into(), also: vec![also.into()] };
            let link = Link::start(s, Arc::new(move |e| _ = tx.lock().unwrap().send(e))).unwrap();
            (One { link: Some(link), id, rx, dir }, der)
        }
        fn say(&self, c: Cmd) {
            self.link.as_ref().unwrap().send(c);
        }
        fn until<T>(&self, what: &str, f: impl Fn(&Event) -> Option<T>) -> T {
            let end = Instant::now() + Duration::from_secs(12);
            loop {
                let e = self.rx.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("{} waits for {what}", self.id));
                if let Some(t) = f(&e) {
                    return t;
                }
            }
        }
        fn quiet(&self, ms: u64, f: impl Fn(&Event) -> bool) -> bool {
            let end = Instant::now() + Duration::from_millis(ms);
            while let Ok(e) = self.rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                if f(&e) {
                    return false;
                }
            }
            true
        }
    }
    /// All of it on this computer itself: nobody else can hear it.
    #[test]
    fn two_computers_meet_agree_and_share() {
        let (a_at, b_at) = ([127, 0, 47, 1], [127, 0, 47, 2]);
        let (a, a_der) = One::new('d', a_at, b_at, vec![], None);
        let (b, b_der) = One::new('e', b_at, a_at, vec![], None);
        // Nobody looks for anybody, so a stranger gets no answer at all.
        a.say(Cmd::Call);
        a.say(Cmd::Meet(true));
        assert!(a.quiet(700, |e| matches!(e, Event::Near(v) if !v.is_empty())));
        b.say(Cmd::Meet(true));
        let near = |e: &Event| matches!(e, Event::Near(v) if v.len() == 1).then_some(());
        a.until("b", near);
        b.until("a", near);
        // What a stranger sends is not looked at.
        a.say(Cmd::Say(b.id.clone(), Packet::new("kdeconnect.clipboard", json!({ "content": "x" }))));
        a.say(Cmd::Pair(b.id.clone()));
        let (one, ask) = a.until("a code", |e| if let Event::Code(_, c, ask) = e { Some((c.clone(), *ask)) } else { None });
        assert!(!ask && one.len() == 8);
        assert_eq!(
            b.until("the same code", |e| if let Event::Code(_, c, ask) = e {
                Some((c.clone(), *ask))
            } else {
                assert!(!matches!(e, Event::Got(..)));
                None
            }),
            (one, true)
        );
        b.say(Cmd::Answer(a.id.clone(), true));
        let friend = |e: &Event| if let Event::Paired(f) = e { Some(f.clone()) } else { None };
        let (fb, fa) = (a.until("a friend", friend), b.until("a friend", friend));
        assert_eq!((fb.id.as_str(), fa.id.as_str(), fa.name.as_str()), (b.id.as_str(), a.id.as_str(), "Computer d"));
        a.say(Cmd::Meet(false));
        b.say(Cmd::Meet(false));

        a.say(Cmd::Say(b.id.clone(), Packet::new("kdeconnect.clipboard", json!({ "content": "żółw" }))));
        assert_eq!(b.until("the text", |e| if let Event::Got(_, p, None) = e { Some(p.text("content").to_string()) } else { None }), "żółw");
        // Two files, one of them empty and one with a name that wants to go elsewhere.
        std::fs::create_dir_all(&a.dir).unwrap();
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 253) as u8).collect();
        let paths = ["one.bin", "two.txt"].map(|n| a.dir.join(n).to_string_lossy().into_owned());
        std::fs::write(&paths[0], &big).unwrap();
        std::fs::write(&paths[1], b"").unwrap();
        a.say(Cmd::Send(b.id.clone(), paths.to_vec()));
        let came = |e: &Event| if let Event::Came(_, _, p) = e { Some(p.clone().expect("a file")) } else { None };
        let got = [b.until("a file", came), b.until("another", came)];
        assert!(std::fs::read(&got[0]).unwrap() == big && std::fs::read(&got[1]).unwrap().is_empty());
        assert!(a.until("the end", |e| if let Event::Sent(_, _, ok) = e { Some(*ok) } else { None }));
        assert_eq!(std::fs::metadata(&got[0]).unwrap().modified().unwrap().duration_since(std::fs::metadata(&paths[0]).unwrap().modified().unwrap()).map_or(0, |d| d.as_millis()), 0);

        // The pointer is not given to anybody who was not allowed to have it.
        a.say(Cmd::Say(b.id.clone(), Reach::Comes(0.5).packet()));
        assert!(b.quiet(400, |e| matches!(e, Event::Held(_))));

        // One of them goes and comes again: no questions, but only with the same certificate.
        let (idb, mut b) = (b.id.clone(), b);
        b.link = None;
        a.until("b gone", |e| matches!(e, Event::Gone(i) if *i == idb).then_some(()));
        let (mut b, _) = One::new('e', b_at, a_at, vec![fa.clone()], Some(b_der));
        a.until("b again", |e| matches!(e, Event::Here(w) if w.id == idb).then_some(()));
        b.until("a again", |e| matches!(e, Event::Here(_)).then_some(()));
        b.link = None;
        a.until("b gone", |e| matches!(e, Event::Gone(_)).then_some(()));
        let (mut liar, _) = One::new('e', b_at, a_at, vec![fa.clone()], None);
        assert!(a.quiet(1500, |e| matches!(e, Event::Here(_))));
        liar.link = None;

        drop(a_der);
        let dirs = [a.dir.clone(), b.dir.clone()];
        drop((a, b, liar));
        std::thread::sleep(Duration::from_millis(200));
        dirs.iter().for_each(|d| _ = std::fs::remove_dir_all(d));
        ['d', 'e'].iter().for_each(|c| forget(&c.to_string().repeat(32)));
    }
}

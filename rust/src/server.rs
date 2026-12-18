// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The sockets, all on one port number (:9017, WBS_OSC_PORT):
//!
//! - UDP: one packet a datagram; the answers go back to the sender's address.
//! - TCP: what the first byte says. 0xC0: OSC 1.1 (SLIP frames); "GET", "HEAD" or "OPTIONS": OSCQuery, the tree as
//!   JSON (GET /faders/3/level, GET /?HOST_INFO, GET /faders?VALUE); anything else: OSC 1.0 (an int32 size before
//!   each packet). The answers go back on the connection, framed as they came.
//!
//! A bundle whose time tag is later than now waits until then (at most SCHEDULE_MAX of them, at most an hour ahead);
//! its messages then go in their order, as OSC 1.0 says. Answers to one address are held to RATE bytes a second.
//!
//! Web pages (OSCQuery): the rule of the Tap port (wbs_common::guard, Tap #53), as the RPC port has it: a request with
//! an `Origin` is answered only for a Ward-Beck page or a page of this machine.

use crate::osc::{self, Message, Packet, SlipReader};
use crate::tree::{self, Peer};
use crate::{lock, subs};
use std::collections::{BinaryHeap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use wbs_common::guard::{self, Verdict};

/// The biggest packet taken (bytes).
pub const MAX_PACKET: usize = 65_507;
/// Most bundles waiting for their time.
pub const SCHEDULE_MAX: usize = 256;
/// Answer bytes a second to one address. Why: a spoofed sender must not turn a small /wbs/list into a flood (UDP).
const RATE: f64 = 256.0 * 1024.0;

static UDP: OnceLock<UdpSocket> = OnceLock::new();

/// How a TCP connection frames its packets.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Framing {
    Slip,
    Size,
}

type Conn = (Arc<Mutex<TcpStream>>, Framing);

fn conns() -> &'static Mutex<HashMap<u64, Conn>> {
    static C: OnceLock<Mutex<HashMap<u64, Conn>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
/// Packets in, bad packets, answers dropped by the rate limit.
pub static PACKETS: AtomicU64 = AtomicU64::new(0);
pub static BAD: AtomicU64 = AtomicU64::new(0);
pub static LIMITED: AtomicU64 = AtomicU64::new(0);

/// How many TCP connections are open.
pub fn tcp_count() -> usize {
    lock(conns()).len()
}

/// Lets `n` bytes go to `ip`, or not (the rate limit: a bucket of RATE bytes a second, one second deep).
fn allow(ip: IpAddr, n: usize) -> bool {
    static B: OnceLock<Mutex<HashMap<IpAddr, (f64, Instant)>>> = OnceLock::new();
    let mut b = lock(B.get_or_init(Default::default));
    let now = Instant::now();
    if b.len() > 4096 {
        b.retain(|_, (_, t)| now.duration_since(*t) < Duration::from_secs(5));
    }
    let (tokens, at) = b.entry(ip).or_insert((RATE, now));
    *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * RATE).min(RATE);
    *at = now;
    if *tokens < n as f64 {
        LIMITED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    *tokens -= n as f64;
    true
}

/// Sends one packet's bytes to `peer` (UDP: at `to`, else at its own address; TCP: on its connection, framed).
pub fn send(peer: &Peer, to: Option<SocketAddr>, bytes: &[u8]) {
    match peer {
        Peer::Udp(a) => {
            let to = to.unwrap_or(*a);
            if to.ip().is_loopback() || allow(to.ip(), bytes.len()) {
                if let Some(s) = UDP.get() {
                    let _ = s.send_to(bytes, to);
                }
            }
        }
        Peer::Tcp(id, _) => {
            let c = lock(conns()).get(id).cloned();
            if let Some((s, f)) = c {
                let framed = if f == Framing::Slip { osc::slip_frame(bytes) } else { osc::size_frame(bytes) };
                let _ = lock(&s).write_all(&framed);
            }
        }
        Peer::Xtm => {}
    }
}

/// Sends a message from the Tap's OSC port to any OSC device (the face's SEND): (bytes sent).
pub fn send_to(to: SocketAddr, m: &Message) -> Result<usize, String> {
    let s = UDP.get().ok_or("the OSC port is not open")?;
    let b = m.encode();
    s.send_to(&b, to).map_err(|e| format!("{to}: {e}"))
}

/// Sends `m` to `to` from a socket of its own (not the OSC port), and gives what comes back within 300 ms.
///
/// Why: the answers to a SEND are shown, never dispatched. Sent from the OSC port, the other side's answers would come
/// in as commands and be answered again: two Taps would echo each other (user, 2026-12-17: "control protocols only
/// pass on real data not data from others"). Another device's value goes on only through LOGIC.
pub fn send_alone(to: SocketAddr, m: &Message) -> Result<(usize, Vec<Message>), String> {
    let s = std::net::UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).map_err(|e| e.to_string())?;
    let n = s.send_to(&m.encode(), to).map_err(|e| format!("{to}: {e}"))?;
    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(300)));
    let mut back = Vec::new();
    let mut buf = vec![0u8; 65_536];
    while let Ok((len, from)) = s.recv_from(&mut buf) {
        if from.ip() != to.ip() || back.len() >= 64 {
            continue;
        }
        if let Ok(Packet::Message(r)) = Packet::decode(&buf[..len]) {
            back.push(r);
        }
    }
    Ok((n, back))
}

/// One packet taken in: decoded, dispatched now or kept for its time, its answers sent back.
pub fn packet(peer: &Peer, bytes: &[u8]) {
    PACKETS.fetch_add(1, Ordering::Relaxed);
    match Packet::decode(bytes) {
        Ok(p) => run(peer, p, 0),
        Err(why) => {
            BAD.fetch_add(1, Ordering::Relaxed);
            crate::log_in(peer, "?", &format!("{} bytes", bytes.len()), &format!("refused: {why}"));
            let e = Message::new("/wbs/error", vec![osc::Arg::Str(String::new()), osc::Arg::Str(why)]);
            send(peer, None, &e.encode());
        }
    }
}

/// Runs a packet: a message at once, a bundle now or at its time (`depth`: inside how many bundles).
pub fn run(peer: &Peer, p: Packet, depth: usize) {
    match p {
        Packet::Message(m) => {
            let done = tree::dispatch(peer, &m);
            crate::log_in(peer, &m.addr, &osc::args_text(&m.args), &done.did);
            if !done.replies.is_empty() {
                let n = done.replies.len() as u64;
                let first = done.replies[0].clone();
                for b in subs::bundles(done.replies) {
                    send(peer, None, &b);
                }
                crate::log_out(peer, &first, n);
            }
        }
        Packet::Bundle(b) => {
            let at = osc::tag_unix(b.time);
            let now = osc::tag_unix(osc::now_tag());
            if b.time != osc::IMMEDIATELY && at > now + 0.001 && depth == 0 {
                if let Err(why) = schedule(peer, b.time, Packet::Bundle(b)) {
                    crate::log_in(peer, "#bundle", "", &format!("refused: {why}"));
                    send(peer, None, &Message::new("/wbs/error", vec![osc::Arg::Str("#bundle".into()), osc::Arg::Str(why)]).encode());
                }
                return;
            }
            for e in b.content {
                run(peer, e, depth + 1);
            }
        }
    }
}

// ── Bundles for later ───────────────────────────────────────────────────────────────────────────────────────────────

struct Later {
    at: u64,
    seq: u64,
    peer: Peer,
    p: Packet,
}
impl PartialEq for Later {
    fn eq(&self, o: &Self) -> bool {
        (self.at, self.seq) == (o.at, o.seq)
    }
}
impl Eq for Later {}
impl PartialOrd for Later {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Later {
    // the soonest first (a max-heap, turned)
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        (o.at, o.seq).cmp(&(self.at, self.seq))
    }
}

fn later() -> &'static (Mutex<BinaryHeap<Later>>, Condvar) {
    static L: OnceLock<(Mutex<BinaryHeap<Later>>, Condvar)> = OnceLock::new();
    L.get_or_init(|| {
        std::thread::Builder::new().name("osc-later".into()).spawn(timer).ok();
        Default::default()
    })
}

/// How many bundles wait for their time.
pub fn waiting() -> usize {
    lock(&later().0).len()
}

fn schedule(peer: &Peer, at: u64, p: Packet) -> Result<(), String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if osc::tag_unix(at) - osc::tag_unix(osc::now_tag()) > 3600.0 {
        return Err("a bundle more than an hour ahead".into());
    }
    let (m, cv) = later();
    let mut q = lock(m);
    if q.len() >= SCHEDULE_MAX {
        return Err(format!("{SCHEDULE_MAX} bundles wait already"));
    }
    q.push(Later { at, seq: SEQ.fetch_add(1, Ordering::Relaxed), peer: peer.clone(), p });
    cv.notify_one();
    Ok(())
}

fn timer() {
    // (the first call to later() starts this thread inside get_or_init; this call waits until that is done)
    let (m, cv) = later();
    let mut q = lock(m);
    loop {
        let now = osc::tag_unix(osc::now_tag());
        let due = q.peek().map(|l| osc::tag_unix(l.at) - now);
        match due {
            Some(d) if d <= 0.0 => {
                let l = q.pop().expect("peeked");
                drop(q);
                run(&l.peer, l.p, 1);
                q = lock(m);
            }
            Some(d) => q = cv.wait_timeout(q, Duration::from_secs_f64(d.min(1.0))).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0),
            None => q = cv.wait(q).unwrap_or_else(|e| e.into_inner()),
        }
    }
}

// ── UDP ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Serves UDP on `s` forever.
pub fn serve_udp(s: UdpSocket) {
    let Ok(r) = s.try_clone() else { return };
    let _ = UDP.set(s);
    let mut buf = vec![0u8; MAX_PACKET];
    loop {
        match r.recv_from(&mut buf) {
            Ok((n, from)) => packet(&Peer::Udp(from), &buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // a "port unreachable" from a sender gone (Windows reports it here): keep on
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

// ── TCP ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Serves TCP on `l` forever: a thread a connection.
pub fn serve_tcp(l: TcpListener) {
    for c in l.incoming().flatten() {
        std::thread::Builder::new().name("osc-conn".into()).spawn(move || conn(c)).ok();
    }
}

fn conn(s: TcpStream) {
    let Ok(far) = s.peer_addr() else { return };
    let local = s.local_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let _ = s.set_nodelay(true);
    let mut first = [0u8; 1];
    let n = s.peek(&mut first).unwrap_or(0);
    if n == 0 {
        return;
    }
    if matches!(first[0], b'G' | b'H' | b'O') {
        return http(s, &far, &local);
    }
    let framing = if first[0] == osc::slip::END { Framing::Slip } else { Framing::Size };
    let id = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let Ok(w) = s.try_clone() else { return };
    lock(conns()).insert(id, (Arc::new(Mutex::new(w)), framing));
    let peer = Peer::Tcp(id, far);
    crate::event(format!("{} connected ({})", far, if framing == Framing::Slip { "OSC 1.1, SLIP" } else { "OSC 1.0, size-framed" }));
    let mut r = BufReader::new(s);
    match framing {
        Framing::Slip => {
            let mut sr = SlipReader::new(MAX_PACKET);
            let mut buf = [0u8; 8192];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for p in sr.feed(&buf[..n]) {
                    match p {
                        Ok(p) => packet(&peer, &p),
                        Err(why) => crate::log_in(&peer, "?", "", &format!("refused: {why}")),
                    }
                }
            }
        }
        Framing::Size => loop {
            let mut len = [0u8; 4];
            if r.read_exact(&mut len).is_err() {
                break;
            }
            let n = i32::from_be_bytes(len);
            if n <= 0 || n as usize > MAX_PACKET {
                crate::log_in(&peer, "?", "", &format!("refused: a packet size of {n}; the connection is closed"));
                break;
            }
            let mut p = vec![0u8; n as usize];
            if r.read_exact(&mut p).is_err() {
                break;
            }
            packet(&peer, &p);
        },
    }
    lock(conns()).remove(&id);
    subs::closed(id);
    crate::event(format!("{far} closed"));
}

// ── OSCQuery (HTTP on the TCP port) ─────────────────────────────────────────────────────────────────────────────────

fn reason(s: u16) -> &'static str {
    match s {
        200 => "OK",
        204 => "No Content",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    }
}

fn verdict(method: &str, origin: Option<&str>, host: Option<&str>, local: &str) -> Verdict {
    if origin.is_none() {
        return Verdict::Allow(guard::cors_headers(None));
    }
    guard::check(method, origin, host, &guard::Policy { bind: local.to_string(), ..guard::policy().clone() })
}

fn write(s: &mut TcpStream, cors: &[(String, String)], status: u16, ctype: &str, body: &str, head_only: bool, keep: bool) -> bool {
    let cors: String = cors.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let head = format!(
        "HTTP/1.1 {status} {}\r\n{cors}Content-Type: {ctype}\r\nContent-Length: {}\r\nServer: WBS-OSC/{}\r\nConnection: {}\r\n\r\n",
        reason(status),
        body.len(),
        env!("CARGO_PKG_VERSION"),
        if keep { "keep-alive" } else { "close" }
    );
    s.write_all(head.as_bytes()).and_then(|_| if head_only { Ok(()) } else { s.write_all(body.as_bytes()) }).and_then(|_| s.flush()).is_ok()
}

/// "%2F" and "+" in a path, decoded.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn http(s: TcpStream, far: &SocketAddr, local: &str) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(mut w) = s.try_clone() else { return };
    let mut r = BufReader::new(s);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut it = line.split_whitespace();
        let (method, target) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("/").to_string());
        let http10 = line.contains("HTTP/1.0");
        let (mut origin, mut host, mut keep, mut len) = (None, None, !http10, 0usize);
        loop {
            let mut h = String::new();
            if r.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "origin" => origin = Some(v.trim().to_string()),
                    "host" => host = Some(v.trim().to_string()),
                    "content-length" => len = v.trim().parse().unwrap_or(0),
                    "connection" => keep = !v.trim().eq_ignore_ascii_case("close") && (!http10 || v.trim().eq_ignore_ascii_case("keep-alive")),
                    _ => {}
                }
            }
        }
        let _ = std::io::copy(&mut r.by_ref().take(len.min(1 << 20) as u64), &mut std::io::sink());
        let cors = match verdict(&method, origin.as_deref(), host.as_deref(), local) {
            Verdict::Allow(h) => h,
            Verdict::Preflight => {
                write(&mut w, &[], 204, "text/plain", "", false, false);
                return;
            }
            Verdict::Refuse(why) => {
                guard::log_refusal(&why, &method, &format!("{target} on the OSC port"), &far.ip().to_string());
                write(&mut w, &[], 403, "text/plain", "only Ward-Beck pages, and pages of this machine, may read the tree\n", false, false);
                return;
            }
        };
        let ok = match method.as_str() {
            "GET" | "HEAD" => {
                let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
                let path = unescape(path);
                let attr = query.split('&').next().unwrap_or("").split('=').next().unwrap_or("").to_ascii_uppercase();
                let (status, v) = tree::oscquery(if path.is_empty() { "/" } else { &path }, &attr);
                let body = if status == 204 { String::new() } else { v.to_string() };
                write(&mut w, &cors, status, "application/json", &body, method == "HEAD", keep)
            }
            "OPTIONS" => write(&mut w, &cors, 204, "text/plain", "", false, keep),
            _ => write(&mut w, &cors, 405, "text/plain", "GET, HEAD or OPTIONS\n", false, false),
        };
        if !ok || !keep {
            return;
        }
    }
}

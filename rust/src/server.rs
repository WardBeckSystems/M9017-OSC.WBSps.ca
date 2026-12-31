// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The sockets, all on one port number (:9017, WBS_OSC_PORT):
//!
//! - UDP (User Datagram Protocol): one packet a datagram; the answers go back to the sender's address.
//! - TCP (Transmission Control Protocol): what the first byte says. 0xC0: OSC (Open Sound Control) 1.1 (SLIP frames);
//!   "GET", "HEAD" or "OPTIONS": OSCQuery, the tree as JSON (JavaScript Object Notation) (GET /faders/3/level, GET /?HOST_INFO, GET /faders?VALUE); anything else: OSC 1.0 (an int32 size before
//!   each packet). The answers go back on the connection, framed as they came.
//!
//! A bundle whose time tag is later than now waits until then (at most SCHEDULE_MAXIMUM of them, at most an hour ahead);
//! its messages then go in their order, as OSC 1.0 says. Answers to one address are held to RATE bytes a second.
//!
//! Web pages (OSCQuery): the rule of the Tap port (wbs_common::guard, Tap #53), as the RPC (Remote Procedure Call) port has it: a request with
//! an `Origin` is answered only for a Ward-Beck page or a page of this machine.

use crate::osc::{self, Message, Packet, SlipReader};
use crate::tree::{self, Peer};
use crate::{lock, subs};
use std::collections::{BinaryHeap, HashMap};
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use wbs_common::guard::{self, Verdict};
use wbs_common::limit::{ConnectionLimit, IDLE_TIMEOUT, MAXIMUM_CONNECTIONS};
use wbs_common::response::Response;
use wbs_common::request::{self, HeadError};

/// The biggest packet taken (bytes).
pub const MAXIMUM_PACKET: usize = 65_507;
/// Most bundles waiting for their time.
pub const SCHEDULE_MAXIMUM: usize = 256;
/// Answer bytes a second to one address. Why: a spoofed sender must not turn a small /wbs/list into a flood (UDP).
const RATE: f64 = 256.0 * 1024.0;

static UDP: OnceLock<UdpSocket> = OnceLock::new();

/// How a TCP connection frames its packets.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Framing {
    Slip,
    Size,
}

type Connection = (Arc<Mutex<TcpStream>>, Framing);

fn connections() -> &'static Mutex<HashMap<u64, Connection>> {
    static CONNECTIONS: OnceLock<Mutex<HashMap<u64, Connection>>> = OnceLock::new();
    CONNECTIONS.get_or_init(Default::default)
}

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);
/// Packets in, bad packets, answers dropped by the rate limit.
pub static PACKETS: AtomicU64 = AtomicU64::new(0);
pub static BAD: AtomicU64 = AtomicU64::new(0);
pub static LIMITED: AtomicU64 = AtomicU64::new(0);

/// How many TCP connections are open.
pub fn tcp_count() -> usize {
    lock(connections()).len()
}

/// Lets `byte_count` bytes go to `internet_address`, or not (the rate limit: a bucket of RATE bytes a second, one
/// second deep).
fn allow(internet_address: IpAddr, byte_count: usize) -> bool {
    static BUCKETS: OnceLock<Mutex<HashMap<IpAddr, (f64, Instant)>>> = OnceLock::new();
    let mut buckets = lock(BUCKETS.get_or_init(Default::default));
    let now = Instant::now();
    if buckets.len() > 4096 {
        buckets.retain(|_, (_, filled_at)| now.duration_since(*filled_at) < Duration::from_secs(5));
    }
    let (tokens, at) = buckets.entry(internet_address).or_insert((RATE, now));
    *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * RATE).min(RATE);
    *at = now;
    if *tokens < byte_count as f64 {
        LIMITED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    *tokens -= byte_count as f64;
    true
}

/// Sends one packet's bytes to `peer` (UDP: at `to`, else at its own address; TCP: on its connection, framed).
pub fn send(peer: &Peer, to: Option<SocketAddr>, bytes: &[u8]) {
    match peer {
        Peer::Udp(sender) => {
            let to = to.unwrap_or(*sender);
            if to.ip().is_loopback() || allow(to.ip(), bytes.len()) {
                if let Some(socket) = UDP.get() {
                    let _ = socket.send_to(bytes, to);
                }
            }
        }
        Peer::Tcp(identifier, _) => {
            let connection = lock(connections()).get(identifier).cloned();
            if let Some((stream, framing)) = connection {
                let framed = if framing == Framing::Slip { osc::slip_frame(bytes) } else { osc::size_frame(bytes) };
                let mut stream = lock(&stream);
                // a peer that takes no bytes is closed: its frame is cut, and its place is needed
                if stream.write_all(&framed).is_err() {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                }
            }
        }
        Peer::Xtm => {}
    }
}

/// Sends a message from the Tap's OSC port to any OSC device (the face's SEND): (bytes sent).
pub fn send_to(to: SocketAddr, message: &Message) -> Result<usize, String> {
    let socket = UDP.get().ok_or("the OSC port is not open")?;
    socket.send_to(&message.encode(), to).map_err(|send_error| format!("{to}: {send_error}"))
}

/// The longest time that `send_alone` waits, and the most answers that it takes. Why: a device that keeps sending held
/// the request of the page for ever.
const LONGEST_WAIT: Duration = Duration::from_secs(1);
const MOST_ANSWERS: usize = 64;

/// The most questions in one packet. Why: each one reads the list of all parameters, and a packet has room for
/// thousands. The sets of a scene are no questions; they have no such limit.
const MOST_QUESTIONS: usize = 256;

/// Counts the messages of `packet` that ask for something: a read (no argument) or a service (/wbs/…).
fn questions(packet: &Packet) -> usize {
    match packet {
        Packet::Message(message) => usize::from(message.arguments.is_empty() || message.address.starts_with(tree::SERVICE)),
        Packet::Bundle(bundle) => bundle.content.iter().map(questions).sum(),
    }
}

/// Decodes a packet, and refuses one with more than MOST_QUESTIONS.
fn decoded(bytes: &[u8]) -> Result<Packet, String> {
    let packet = Packet::decode(bytes)?;
    match questions(&packet) {
        count if count > MOST_QUESTIONS => Err(format!("{count} questions in one bundle: at most {MOST_QUESTIONS}")),
        _ => Ok(packet),
    }
}

/// Sends `message` to `to` from a socket of its own (not the OSC port), and gives what comes back until 300
/// milliseconds are silent (at most MOST_ANSWERS, and at most LONGEST_WAIT).
///
/// Why: the answers to a SEND are shown, never dispatched. Sent from the OSC port, the other side's answers would come
/// in as commands and be answered again: two Taps would echo each other (user, 2026-12-17: "control protocols only
/// pass on real data not data from others"). Another device's value goes on only through LOGIC.
pub fn send_alone(to: SocketAddr, message: &Message) -> Result<(usize, Vec<Message>), String> {
    let socket = std::net::UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).map_err(|bind_error| bind_error.to_string())?;
    let bytes_sent = socket.send_to(&message.encode(), to).map_err(|send_error| format!("{to}: {send_error}"))?;
    let _ = socket.set_read_timeout(Some(std::time::Duration::from_millis(300)));
    let mut back = Vec::new();
    let mut buffer = vec![0u8; 65_536];
    let started = std::time::Instant::now();
    while back.len() < MOST_ANSWERS && started.elapsed() < LONGEST_WAIT {
        let Ok((length, from)) = socket.recv_from(&mut buffer) else { break };
        if from.ip() != to.ip() {
            continue;
        }
        if let Ok(Packet::Message(reply)) = Packet::decode(&buffer[..length]) {
            back.push(reply);
        }
    }
    Ok((bytes_sent, back))
}

/// One packet taken in: decoded, dispatched now or kept for its time, its answers sent back.
pub fn packet(peer: &Peer, bytes: &[u8]) {
    PACKETS.fetch_add(1, Ordering::Relaxed);
    match decoded(bytes) {
        Ok(packet) => run(peer, packet, 0),
        Err(why) => {
            BAD.fetch_add(1, Ordering::Relaxed);
            crate::log_in(peer, "?", &format!("{} bytes", bytes.len()), &format!("refused: {why}"));
            let error = Message::new("/wbs/error", vec![osc::Argument::String(String::new()), osc::Argument::String(why)]);
            send(peer, None, &error.encode());
        }
    }
}

/// Runs a packet: a message at once, a bundle now or at its time (`depth`: inside how many bundles).
pub fn run(peer: &Peer, packet: Packet, depth: usize) {
    match packet {
        Packet::Message(message) => {
            let done = tree::dispatch(peer, &message);
            crate::log_in(peer, &message.address, &osc::arguments_text(&message.arguments), &done.did);
            if !done.replies.is_empty() {
                let reply_count = done.replies.len() as u64;
                let first = done.replies[0].clone();
                for bundle_bytes in subs::bundles(done.replies) {
                    send(peer, None, &bundle_bytes);
                }
                crate::log_out(peer, &first, reply_count);
            }
        }
        Packet::Bundle(bundle) => {
            let at = osc::tag_unix(bundle.time);
            let now = osc::tag_unix(osc::now_tag());
            if bundle.time != osc::IMMEDIATELY && at > now + 0.001 && depth == 0 {
                if let Err(why) = schedule(peer, bundle.time, Packet::Bundle(bundle)) {
                    crate::log_in(peer, "#bundle", "", &format!("refused: {why}"));
                    let error = Message::new("/wbs/error", vec![osc::Argument::String("#bundle".into()), osc::Argument::String(why)]);
                    send(peer, None, &error.encode());
                }
                return;
            }
            for element in bundle.content {
                run(peer, element, depth + 1);
            }
        }
    }
}

// ── Bundles for later ───────────────────────────────────────────────────────────────────────────────────────────────

struct Later {
    at: u64,
    sequence: u64,
    peer: Peer,
    packet: Packet,
}
impl PartialEq for Later {
    fn eq(&self, other: &Self) -> bool {
        (self.at, self.sequence) == (other.at, other.sequence)
    }
}
impl Eq for Later {}
impl PartialOrd for Later {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Later {
    // the soonest first (a maximum-heap, turned)
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (other.at, other.sequence).cmp(&(self.at, self.sequence))
    }
}

fn later() -> &'static (Mutex<BinaryHeap<Later>>, Condvar) {
    static LATER: OnceLock<(Mutex<BinaryHeap<Later>>, Condvar)> = OnceLock::new();
    LATER.get_or_init(|| {
        std::thread::Builder::new().name("osc-later".into()).spawn(timer).ok();
        Default::default()
    })
}

/// How many bundles wait for their time.
pub fn waiting() -> usize {
    lock(&later().0).len()
}

fn schedule(peer: &Peer, at: u64, packet: Packet) -> Result<(), String> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    if osc::tag_unix(at) - osc::tag_unix(osc::now_tag()) > 3600.0 {
        return Err("a bundle more than an hour ahead".into());
    }
    let (heap, wake) = later();
    let mut queue = lock(heap);
    if queue.len() >= SCHEDULE_MAXIMUM {
        return Err(format!("{SCHEDULE_MAXIMUM} bundles wait already"));
    }
    queue.push(Later { at, sequence: SEQUENCE.fetch_add(1, Ordering::Relaxed), peer: peer.clone(), packet });
    wake.notify_one();
    Ok(())
}

fn timer() {
    // (the first call to later() starts this thread inside get_or_init; this call waits until that is done)
    let (heap, wake) = later();
    let mut queue = lock(heap);
    loop {
        let now = osc::tag_unix(osc::now_tag());
        let due = queue.peek().map(|soonest| osc::tag_unix(soonest.at) - now);
        match due {
            Some(seconds_left) if seconds_left <= 0.0 => {
                let soonest = queue.pop().expect("peeked");
                drop(queue);
                // Why: a plugin that fails must not end the timer of every other bundle
                wbs_common::guard(|| run(&soonest.peer, soonest.packet, 1));
                queue = lock(heap);
            }
            Some(seconds_left) => {
                queue = wake
                    .wait_timeout(queue, Duration::from_secs_f64(seconds_left.min(1.0)))
                    .map(|waited| waited.0)
                    .unwrap_or_else(|poisoned| poisoned.into_inner().0)
            }
            None => queue = wake.wait(queue).unwrap_or_else(|poisoned| poisoned.into_inner()),
        }
    }
}

// ── UDP ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Serves UDP on `socket` forever.
pub fn serve_udp(socket: UdpSocket) {
    let Ok(receiver) = socket.try_clone() else { return };
    // Only the OSC port's socket sends the answers and the subscriptions. Why: another listener (the test of a taken
    // port) that got here first took UDP, and every answer then left from its port: a client connected to the OSC
    // port never heard them (flaky a_subscriber_follows_the_changes, Tap #56).
    let _keep = if socket.local_addr().is_ok_and(|local| local.port() == crate::port()) { UDP.set(socket).err() } else { Some(socket) };
    let mut buffer = vec![0u8; MAXIMUM_PACKET];
    loop {
        match receiver.recv_from(&mut buffer) {
            // Why: a plugin that fails must not end the port
            Ok((byte_count, from)) => {
                wbs_common::guard(|| packet(&Peer::Udp(from), &buffer[..byte_count]));
            }
            Err(receive_error) if receive_error.kind() == std::io::ErrorKind::Interrupted => {}
            // a "port unreachable" from a sender gone (Windows reports it here): keep on
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

// ── TCP ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Serves TCP on `listener` forever: a thread a connection, at most MAXIMUM_CONNECTIONS.
pub fn serve_tcp(listener: TcpListener) {
    serve_tcp_with(listener, IDLE_TIMEOUT)
}

/// `serve_tcp` with the silence after which a connection is closed. Why: the test does not wait ten minutes.
pub(crate) fn serve_tcp_with(listener: TcpListener, idle: Duration) {
    ConnectionLimit::new("OSC", MAXIMUM_CONNECTIONS).serve(listener, "osc-conn", move |stream| connection(stream, idle));
}

/// The reads of an OSC connection: a silence as long as its read timeout ends it, unless it is subscribed. Why: a
/// subscriber only listens, and may be silent for as long as it likes (at most `subs::MAXIMUM` of them).
struct IdleReader {
    stream: TcpStream,
    identifier: u64,
}

impl Read for IdleReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match self.stream.read(buffer) {
                Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) && subs::subscribed(self.identifier) => {}
                other => return other,
            }
        }
    }
}

fn connection(stream: TcpStream, idle: Duration) {
    let Ok(far) = stream.peer_addr() else { return };
    let local = stream.local_addr().map(|local| local.ip().to_string()).unwrap_or_default();
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(idle));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut first = [0u8; 1];
    let peeked = stream.peek(&mut first).unwrap_or(0);
    if peeked == 0 {
        return;
    }
    if matches!(first[0], b'G' | b'H' | b'O') {
        return http(stream, &far, &local);
    }
    let framing = if first[0] == osc::slip::END { Framing::Slip } else { Framing::Size };
    let identifier = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let Ok(writer) = stream.try_clone() else { return };
    lock(connections()).insert(identifier, (Arc::new(Mutex::new(writer)), framing));
    let peer = Peer::Tcp(identifier, far);
    crate::event(format!("{} connected ({})", far, if framing == Framing::Slip { "OSC 1.1, SLIP" } else { "OSC 1.0, size-framed" }));
    let mut reader = BufReader::new(IdleReader { stream, identifier });
    match framing {
        Framing::Slip => {
            let mut slip_reader = SlipReader::new(MAXIMUM_PACKET);
            let mut buffer = [0u8; 8192];
            while let Ok(byte_count) = reader.read(&mut buffer) {
                if byte_count == 0 {
                    break;
                }
                for framed in slip_reader.feed(&buffer[..byte_count]) {
                    match framed {
                        Ok(packet_bytes) => packet(&peer, &packet_bytes),
                        Err(why) => crate::log_in(&peer, "?", "", &format!("refused: {why}")),
                    }
                }
            }
        }
        Framing::Size => loop {
            let mut size_bytes = [0u8; 4];
            if reader.read_exact(&mut size_bytes).is_err() {
                break;
            }
            let packet_size = i32::from_be_bytes(size_bytes);
            if packet_size <= 0 || packet_size as usize > MAXIMUM_PACKET {
                crate::log_in(&peer, "?", "", &format!("refused: a packet size of {packet_size}; the connection is closed"));
                break;
            }
            let mut packet_bytes = vec![0u8; packet_size as usize];
            if reader.read_exact(&mut packet_bytes).is_err() {
                break;
            }
            packet(&peer, &packet_bytes);
        },
    }
    lock(connections()).remove(&identifier);
    subs::closed(identifier);
    crate::event(format!("{far} closed"));
}

// ── OSCQuery (HTTP (HyperText Transfer Protocol) on the TCP port) ────────────────────────────────────────────────────

/// The guard's answer for one request: the Host is checked with or without an Origin (Tap #72). `local` is the address
/// the caller reached.
fn verdict(method: &str, origin: Option<&str>, host: Option<&str>, local: &str) -> Verdict {
    guard::check_at(method, origin, host, local)
}

fn write(stream: &mut TcpStream, cors: &[(String, String)], status: u16, content_type: &str, body: &str, head_only: bool, keep: bool) -> bool {
    Response::new(status)
        .headers(cors)
        .header("Content-Type", content_type)
        .header("Content-Length", body.len())
        .header("Server", concat!("WBS-OSC/", env!("CARGO_PKG_VERSION")))
        .header("Connection", if keep { "keep-alive" } else { "close" })
        .send(stream, if head_only { b"" } else { body.as_bytes() })
}

fn http(stream: TcpStream, far: &SocketAddr, local: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(mut writer) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    loop {
        // the head, at most 64 kibibytes (Tap #76)
        let head = match request::read_head(&mut reader) {
            Ok(head) => head,
            Err(HeadError::TooLarge) => return request::refuse_too_large(&mut writer),
            Err(HeadError::Closed) => return,
        };
        let (method, target) = (head.method.clone(), head.target.clone());
        let (origin, host, keep, content_length) = (head.header("origin"), head.header("host"), head.keep_alive(), head.content_length());
        let _ = std::io::copy(&mut reader.by_ref().take(content_length.min(1 << 20) as u64), &mut std::io::sink());
        let cors = match verdict(&method, origin, host, local) {
            Verdict::Allow(headers) => headers,
            Verdict::Preflight => {
                write(&mut writer, &[], 204, "text/plain", "", false, false);
                return;
            }
            Verdict::Refuse(why) => {
                guard::log_refusal(&why, &method, &format!("{target} on the OSC port"), &far.ip().to_string());
                write(&mut writer, &[], 403, "text/plain", "only Ward-Beck pages, and pages of this machine, may read the tree\n", false, false);
                return;
            }
        };
        let ok = match method.as_str() {
            "GET" | "HEAD" => {
                let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
                let path = wbs_common::percent_decode(path);
                let attribute = query.split('&').next().unwrap_or("").split('=').next().unwrap_or("").to_ascii_uppercase();
                let (status, answer) = tree::oscquery(if path.is_empty() { "/" } else { &path }, &attribute);
                let body = if status == 204 { String::new() } else { answer.to_string() };
                write(&mut writer, &cors, status, "application/json", &body, method == "HEAD", keep)
            }
            "OPTIONS" => write(&mut writer, &cors, 204, "text/plain", "", false, keep),
            _ => write(&mut writer, &cors, 405, "text/plain", "GET, HEAD or OPTIONS\n", false, false),
        };
        if !ok || !keep {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that never stops sending does not hold the caller.
    #[test]
    fn a_device_that_keeps_sending_does_not_hold_the_caller() {
        let device = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = device.local_addr().unwrap();
        std::thread::spawn(move || {
            let Ok((_, from)) = device.recv_from(&mut [0u8; 1024]) else { return };
            for _ in 0..100 {
                let _ = device.send_to(&Message::new("/again", Vec::new()).encode(), from);
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = std::time::Instant::now();
        let (_, back) = send_alone(address, &Message::new("/ask", Vec::new())).unwrap();
        assert!(!back.is_empty() && started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    }

    /// A bundle of very many questions is refused; as many sets are taken.
    #[test]
    fn a_bundle_has_a_limit_of_questions() {
        let bundle = |message: Message| {
            let inner = Packet::Bundle(osc::Bundle { time: osc::IMMEDIATELY, content: vec![Packet::Message(message); 300] });
            Packet::Bundle(osc::Bundle { time: osc::IMMEDIATELY, content: vec![inner] }).encode()
        };
        assert!(decoded(&bundle(Message::new("/wbs/list", vec![osc::Argument::String("/*".into())]))).unwrap_err().contains("questions"));
        assert!(decoded(&bundle(Message::new("/faders", Vec::new()))).is_err());
        assert!(decoded(&bundle(Message::new("/faders/1", vec![osc::Argument::Float(0.5)]))).is_ok());
    }
}

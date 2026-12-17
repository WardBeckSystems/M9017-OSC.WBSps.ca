// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Open Sound Control on the wire: OSC 1.0 (Matt Wright, 2002) and the OSC 1.1 additions (Freed and Schmeder, NIME
//! 2009), as written at opensoundcontrol.org (github.com/CNMAT/OpenSoundControl.org, CC BY 4.0, pinned in this repo
//! as spec/OpenSoundControl.org).
//!
//! - Packets: a message (address pattern, type tag string, arguments) or a bundle ("#bundle", a time tag, elements
//!   each with its size; bundles may hold bundles).
//! - Arguments: every type tag of the spec: i f s b (1.0's four), h t d S c r m T F N I and arrays [ ] (the tags of
//!   the "nonstandard" table, required in 1.1). A message with a tag not in the spec is refused, as 1.0 says; one
//!   with no type tag string at all (old senders) is read as having no arguments.
//! - Streams: OSC 1.0's int32 size before each packet, and OSC 1.1's SLIP (RFC 1055, double END) framing.
//! - Address patterns: ? * [abc] [a-z] [!a] {foo,bar}, part by part (1.0), and OSC 1.1's `//`: any number of
//!   containers, none included.
//!
//! Why a separate file: the wire is one job, apart from the tree that answers (tree.rs) and the sockets (server.rs).

use std::fmt::Write as _;

/// The time tag that means "at once" (63 zero bits, then a one).
pub const IMMEDIATELY: u64 = 1;
/// Seconds from 1900-01-01 (NTP, the time tag's epoch) to 1970-01-01 (Unix).
pub const NTP_UNIX: u64 = 2_208_988_800;
/// How deep bundles and arrays may nest. Why: a hostile packet of nested bundles must not run the stack out.
const DEPTH: usize = 16;

/// One argument of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    /// i: int32
    Int(i32),
    /// f: float32
    Float(f32),
    /// s: OSC-string
    Str(String),
    /// b: OSC-blob
    Blob(Vec<u8>),
    /// h: int64
    Long(i64),
    /// t: OSC-timetag
    Time(u64),
    /// d: float64
    Double(f64),
    /// S: an alternate string ("symbol")
    Symbol(String),
    /// c: an ASCII character in 32 bits
    Char(u8),
    /// r: 32-bit RGBA colour
    Rgba(u32),
    /// m: MIDI message: port id, status, data1, data2
    Midi([u8; 4]),
    /// T
    True,
    /// F
    False,
    /// N: nil
    Nil,
    /// I: infinitum (an impulse, a bang)
    Inf,
    /// [ … ]: an array
    Array(Vec<Arg>),
}

/// A message: an address (pattern) and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub addr: String,
    pub args: Vec<Arg>,
}

/// A bundle: a time tag and its elements, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Bundle {
    pub time: u64,
    pub content: Vec<Packet>,
}

/// What one datagram (or one framed piece of a stream) holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Packet {
    Message(Message),
    Bundle(Bundle),
}

impl Message {
    /// A message to `addr` with `args`.
    pub fn new(addr: impl Into<String>, args: Vec<Arg>) -> Message {
        Message { addr: addr.into(), args }
    }
    /// The message's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + self.addr.len());
        put_str(&mut out, &self.addr);
        let mut tags = String::from(",");
        for a in &self.args {
            tags_of(a, &mut tags);
        }
        put_str(&mut out, &tags);
        for a in &self.args {
            put_arg(&mut out, a);
        }
        out
    }
    /// The type tag string (",fi").
    pub fn tags(&self) -> String {
        let mut t = String::from(",");
        for a in &self.args {
            tags_of(a, &mut t);
        }
        t
    }
}

impl Packet {
    /// The packet's bytes.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Packet::Message(m) => m.encode(),
            Packet::Bundle(b) => {
                let mut out = Vec::new();
                put_str(&mut out, "#bundle");
                out.extend_from_slice(&b.time.to_be_bytes());
                for e in &b.content {
                    let bytes = e.encode();
                    out.extend_from_slice(&(bytes.len() as i32).to_be_bytes());
                    out.extend_from_slice(&bytes);
                }
                out
            }
        }
    }
    /// Reads one packet: the whole of `b` (a datagram, or one packet cut from a stream).
    pub fn decode(b: &[u8]) -> Result<Packet, String> {
        decode_at(b, 0)
    }
}

fn tags_of(a: &Arg, t: &mut String) {
    let c = match a {
        Arg::Int(_) => 'i',
        Arg::Float(_) => 'f',
        Arg::Str(_) => 's',
        Arg::Blob(_) => 'b',
        Arg::Long(_) => 'h',
        Arg::Time(_) => 't',
        Arg::Double(_) => 'd',
        Arg::Symbol(_) => 'S',
        Arg::Char(_) => 'c',
        Arg::Rgba(_) => 'r',
        Arg::Midi(_) => 'm',
        Arg::True => 'T',
        Arg::False => 'F',
        Arg::Nil => 'N',
        Arg::Inf => 'I',
        Arg::Array(v) => {
            t.push('[');
            for x in v {
                tags_of(x, t);
            }
            ']'
        }
    };
    t.push(c);
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// An OSC-string: the bytes, a null, then nulls to a multiple of four. A null inside the text ends it there.
fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend(s.bytes().take_while(|b| *b != 0));
    out.push(0);
    pad(out);
}

fn put_arg(out: &mut Vec<u8>, a: &Arg) {
    match a {
        Arg::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Str(s) | Arg::Symbol(s) => put_str(out, s),
        Arg::Blob(b) => {
            out.extend_from_slice(&(b.len() as i32).to_be_bytes());
            out.extend_from_slice(b);
            pad(out);
        }
        Arg::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Time(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Double(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Char(c) => out.extend_from_slice(&(*c as u32).to_be_bytes()),
        Arg::Rgba(v) => out.extend_from_slice(&v.to_be_bytes()),
        Arg::Midi(m) => out.extend_from_slice(m),
        Arg::True | Arg::False | Arg::Nil | Arg::Inf => {}
        Arg::Array(v) => v.iter().for_each(|x| put_arg(out, x)),
    }
}

/// A reader over the bytes of one packet.
struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or_else(|| format!("{what}: the packet ends at byte {}", self.b.len()))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u32(&mut self, what: &str) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4, what)?.try_into().unwrap_or_default()))
    }
    fn u64(&mut self, what: &str) -> Result<u64, String> {
        Ok(u64::from_be_bytes(self.take(8, what)?.try_into().unwrap_or_default()))
    }
    fn string(&mut self, what: &str) -> Result<String, String> {
        let rest = &self.b[self.at.min(self.b.len())..];
        let n = rest.iter().position(|c| *c == 0).ok_or_else(|| format!("{what}: an OSC-string has no null"))?;
        let text = String::from_utf8_lossy(&rest[..n]).into_owned();
        let len = (n + 4) & !3; // the null and the padding
        self.take(len, what)?;
        Ok(text)
    }
}

fn decode_at(b: &[u8], depth: usize) -> Result<Packet, String> {
    if depth > DEPTH {
        return Err(format!("bundles nested deeper than {DEPTH}"));
    }
    if b.is_empty() {
        return Err("an empty packet".into());
    }
    if !b.len().is_multiple_of(4) {
        return Err(format!("a packet of {} bytes: OSC packets are a multiple of four", b.len()));
    }
    let mut r = Rd { b, at: 0 };
    match b[0] {
        b'#' => {
            let tag = r.string("bundle")?;
            if tag != "#bundle" {
                return Err(format!("\"{tag}\": a bundle starts \"#bundle\""));
            }
            let time = r.u64("bundle time tag")?;
            let mut content = Vec::new();
            while r.at < b.len() {
                let n = r.u32("bundle element size")? as usize;
                let e = r.take(n, "bundle element")?;
                content.push(decode_at(e, depth + 1)?);
            }
            Ok(Packet::Bundle(Bundle { time, content }))
        }
        b'/' => {
            let addr = r.string("address")?;
            if r.at >= b.len() {
                return Ok(Packet::Message(Message { addr, args: vec![] })); // no type tag string (old senders)
            }
            if b[r.at] != b',' {
                return Err(format!("{addr}: the type tag string starts with a comma"));
            }
            let tags = r.string("type tags")?;
            let mut it = tags[1..].chars();
            let args = read_args(&mut r, &mut it, &addr, 0)?;
            Ok(Packet::Message(Message { addr, args }))
        }
        c => Err(format!("a packet starts with '/' (a message) or '#' (a bundle), not 0x{c:02x}")),
    }
}

fn read_args(r: &mut Rd, tags: &mut std::str::Chars, addr: &str, depth: usize) -> Result<Vec<Arg>, String> {
    let mut out = Vec::new();
    while let Some(t) = tags.next() {
        out.push(match t {
            'i' => Arg::Int(r.u32(addr)? as i32),
            'f' => Arg::Float(f32::from_bits(r.u32(addr)?)),
            's' => Arg::Str(r.string(addr)?),
            'S' => Arg::Symbol(r.string(addr)?),
            'b' => {
                let n = r.u32(addr)? as usize;
                let v = r.take(n, addr)?.to_vec();
                r.take((4 - n % 4) % 4, addr)?;
                Arg::Blob(v)
            }
            'h' => Arg::Long(r.u64(addr)? as i64),
            't' => Arg::Time(r.u64(addr)?),
            'd' => Arg::Double(f64::from_bits(r.u64(addr)?)),
            'c' => Arg::Char(r.u32(addr)? as u8),
            'r' => Arg::Rgba(r.u32(addr)?),
            'm' => Arg::Midi(r.take(4, addr)?.try_into().unwrap_or_default()),
            'T' => Arg::True,
            'F' => Arg::False,
            'N' => Arg::Nil,
            'I' => Arg::Inf,
            '[' => {
                if depth >= DEPTH {
                    return Err(format!("{addr}: arrays nested deeper than {DEPTH}"));
                }
                Arg::Array(read_args(r, tags, addr, depth + 1)?)
            }
            ']' if depth > 0 => return Ok(out),
            ']' => return Err(format!("{addr}: ']' with no '['")),
            c => return Err(format!("{addr}: type tag '{c}' is not in the OSC spec")),
        });
    }
    if depth > 0 {
        return Err(format!("{addr}: '[' with no ']'"));
    }
    Ok(out)
}

// ── Time tags ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Now as a time tag (seconds since 1900 . fraction).
pub fn now_tag() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    ((d.as_secs() + NTP_UNIX) << 32) | (((d.subsec_nanos() as u64) << 32) / 1_000_000_000)
}

/// A time tag as seconds since 1970 (Unix), fraction kept. IMMEDIATELY is now.
pub fn tag_unix(t: u64) -> f64 {
    if t == IMMEDIATELY {
        return tag_unix(now_tag());
    }
    (t >> 32) as f64 - NTP_UNIX as f64 + (t & 0xffff_ffff) as f64 / 4_294_967_296.0
}

// ── Streams (TCP) ───────────────────────────────────────────────────────────────────────────────────────────────────

/// SLIP's bytes (RFC 1055).
pub mod slip {
    pub const END: u8 = 0xC0;
    pub const ESC: u8 = 0xDB;
    pub const ESC_END: u8 = 0xDC;
    pub const ESC_ESC: u8 = 0xDD;
}

/// One packet framed with SLIP, as OSC 1.1 sends it on a stream: END, the escaped bytes, END.
pub fn slip_frame(p: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(p.len() + 8);
    out.push(slip::END);
    for &c in p {
        match c {
            slip::END => out.extend_from_slice(&[slip::ESC, slip::ESC_END]),
            slip::ESC => out.extend_from_slice(&[slip::ESC, slip::ESC_ESC]),
            c => out.push(c),
        }
    }
    out.push(slip::END);
    out
}

/// One packet framed as OSC 1.0 sends it on a stream: its size (int32), then the packet.
pub fn size_frame(p: &[u8]) -> Vec<u8> {
    let mut out = (p.len() as i32).to_be_bytes().to_vec();
    out.extend_from_slice(p);
    out
}

/// Cuts SLIP-framed packets from a stream, bytes as they come.
#[derive(Default)]
pub struct SlipReader {
    buf: Vec<u8>,
    esc: bool,
    /// most bytes in one packet (bigger ones are dropped whole)
    pub max: usize,
    over: bool,
}

impl SlipReader {
    /// A reader that keeps packets up to `max` bytes.
    pub fn new(max: usize) -> SlipReader {
        SlipReader { max, ..Default::default() }
    }
    /// Feeds bytes; gives each packet that they end (an empty frame, END END, is no packet). A packet over `max`
    /// gives Err in its place.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Result<Vec<u8>, String>> {
        let mut out = Vec::new();
        for &c in bytes {
            if c == slip::END {
                if self.over {
                    out.push(Err(format!("a SLIP packet over {} bytes", self.max)));
                } else if !self.buf.is_empty() {
                    out.push(Ok(std::mem::take(&mut self.buf)));
                }
                self.buf.clear();
                self.esc = false;
                self.over = false;
                continue;
            }
            let c = if self.esc {
                self.esc = false;
                match c {
                    slip::ESC_END => slip::END,
                    slip::ESC_ESC => slip::ESC,
                    c => c, // a protocol error: RFC 1055 keeps the byte
                }
            } else if c == slip::ESC {
                self.esc = true;
                continue;
            } else {
                c
            };
            if self.buf.len() >= self.max {
                self.over = true;
            } else {
                self.buf.push(c);
            }
        }
        out
    }
}

// ── Address patterns ────────────────────────────────────────────────────────────────────────────────────────────────

/// True when `pattern` has none of the pattern characters (? * [ ] { }) and no `//`: it names one address.
pub fn is_literal(pattern: &str) -> bool {
    !pattern.contains(['?', '*', '[', ']', '{', '}']) && !pattern.contains("//")
}

/// Tells if the address pattern `pattern` matches the address `addr` (both start with '/').
///
/// OSC 1.0: the same number of parts, each part matched by its pattern. OSC 1.1: `//` matches any number of
/// containers (none included), so "//level" matches "/faders/3/level".
pub fn matches(pattern: &str, addr: &str) -> bool {
    let (Some(p), Some(a)) = (pattern.strip_prefix('/'), addr.strip_prefix('/')) else { return false };
    let pp: Vec<&str> = p.split('/').collect();
    let ap: Vec<&str> = a.split('/').collect();
    parts(&pp, &ap)
}

fn parts(p: &[&str], a: &[&str]) -> bool {
    match p.split_first() {
        None => a.is_empty(),
        // an empty part: `//` (or a leading one): any number of containers, then the rest
        Some((first, rest)) if first.is_empty() && !rest.is_empty() => (0..=a.len()).any(|i| parts(rest, &a[i..])),
        Some((first, rest)) => match a.split_first() {
            Some((x, ar)) => part(first.as_bytes(), x.as_bytes()) && parts(rest, ar),
            None => false,
        },
    }
}

/// One part of a pattern against one part of an address.
pub fn part(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => {
            let rest = &p[1..];
            (0..=s.len()).any(|i| part(rest, &s[i..]))
        }
        Some(b'?') => !s.is_empty() && part(&p[1..], &s[1..]),
        Some(b'[') => {
            let Some(close) = p.iter().position(|c| *c == b']') else { return false };
            let Some(&c) = s.first() else { return false };
            let mut set = &p[1..close];
            let negate = set.first() == Some(&b'!');
            if negate {
                set = &set[1..];
            }
            let mut hit = false;
            let mut i = 0;
            while i < set.len() {
                // a minus between two characters is a range; at the end it is itself
                if i + 2 < set.len() && set[i + 1] == b'-' {
                    let (lo, hi) = (set[i].min(set[i + 2]), set[i].max(set[i + 2]));
                    hit |= (lo..=hi).contains(&c);
                    i += 3;
                } else {
                    hit |= set[i] == c;
                    i += 1;
                }
            }
            hit != negate && part(&p[close + 1..], &s[1..])
        }
        Some(b'{') => {
            let Some(close) = p.iter().position(|c| *c == b'}') else { return false };
            let rest = &p[close + 1..];
            p[1..close].split(|c| *c == b',').any(|alt| s.starts_with(alt) && part(rest, &s[alt.len()..]))
        }
        Some(&c) => s.first() == Some(&c) && part(&p[1..], &s[1..]),
    }
}

/// A name that a container or method may have: printable ASCII but none of ' ' # * , / ? [ ] { } (OSC 1.0).
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.bytes().all(|c| c.is_ascii_graphic() && !b"#*,/?[]{}".contains(&c))
}

// ── Text ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// An argument as short text for the monitor ("440", "\"hello\"", "T", "blob 12 bytes").
pub fn arg_text(a: &Arg) -> String {
    match a {
        Arg::Int(v) => v.to_string(),
        Arg::Float(v) => format!("{v}"),
        Arg::Str(s) => format!("\"{s}\""),
        Arg::Symbol(s) => format!("'{s}"),
        Arg::Blob(b) => format!("blob {} bytes", b.len()),
        Arg::Long(v) => format!("{v}h"),
        Arg::Time(t) if *t == IMMEDIATELY => "at once".into(),
        Arg::Time(t) => format!("t{:.3}", tag_unix(*t)),
        Arg::Double(v) => format!("{v}d"),
        Arg::Char(c) => format!("'{}'", *c as char),
        Arg::Rgba(v) => format!("#{v:08x}"),
        Arg::Midi(m) => format!("midi {:02x} {:02x} {:02x} {:02x}", m[0], m[1], m[2], m[3]),
        Arg::True => "T".into(),
        Arg::False => "F".into(),
        Arg::Nil => "N".into(),
        Arg::Inf => "I".into(),
        Arg::Array(v) => format!("[{}]", v.iter().map(arg_text).collect::<Vec<_>>().join(" ")),
    }
}

/// The arguments as one line of text.
pub fn args_text(args: &[Arg]) -> String {
    let mut s = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let _ = write!(s, "{}", arg_text(a));
    }
    s
}

/// An argument as JSON (numbers as numbers, T/F as booleans, N as null, strings as text, the rest as text).
pub fn arg_json(a: &Arg) -> serde_json::Value {
    use serde_json::json;
    match a {
        Arg::Int(v) => json!(v),
        // the shortest text of the float32 ("0.1", not 0.10000000149011612)
        Arg::Float(v) => format!("{v}").parse::<f64>().map(|x| json!(x)).unwrap_or(json!(null)),
        Arg::Long(v) => json!(v),
        Arg::Double(v) => json!(v),
        Arg::Str(s) | Arg::Symbol(s) => json!(s),
        Arg::Char(c) => json!((*c as char).to_string()),
        Arg::True => json!(true),
        Arg::False => json!(false),
        Arg::Nil => json!(null),
        Arg::Inf => json!("I"),
        Arg::Array(v) => json!(v.iter().map(arg_json).collect::<Vec<_>>()),
        other => json!(arg_text(other)),
    }
}

/// JSON as an argument: a whole number → i (h when it does not fit), any other number → f, true/false → T/F,
/// null → N, text → s, an array → [ ].
pub fn json_arg(v: &serde_json::Value) -> Arg {
    use serde_json::Value;
    match v {
        Value::Bool(true) => Arg::True,
        Value::Bool(false) => Arg::False,
        Value::Null => Arg::Nil,
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Arg::Int(i as i32),
            Some(i) => Arg::Long(i),
            None => Arg::Float(n.as_f64().unwrap_or(0.0) as f32),
        },
        Value::String(s) => Arg::Str(s.clone()),
        Value::Array(a) => Arg::Array(a.iter().map(json_arg).collect()),
        Value::Object(_) => Arg::Str(v.to_string()),
    }
}

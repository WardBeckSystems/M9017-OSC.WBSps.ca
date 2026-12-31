// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Open Sound Control on the wire: OSC (Open Sound Control) 1.0 (Matt Wright, 2002) and the OSC 1.1 additions (Freed
//! and Schmeder, NIME 2009), as written at opensoundcontrol.org (github.com/CNMAT/OpenSoundControl.org, CC BY 4.0,
//! pinned in this repository as spec/OpenSoundControl.org).
//!
//! - Packets: a message (address pattern, type tag string, arguments) or a bundle ("#bundle", a time tag, elements
//!   each with its size; bundles may hold bundles).
//! - Arguments: every type tag of the specification: i f s b (1.0's four), h t d S c r m T F N I and arrays [ ] (the
//!   tags of the "nonstandard" table, required in 1.1). A message with a tag not in the specification is refused, as
//!   1.0 says; one with no type tag string at all (old senders) is read as having no arguments.
//! - Streams: OSC 1.0's int32 size before each packet, and OSC 1.1's SLIP (RFC 1055, double END) framing.
//! - Address patterns: ? * [abc] [a-z] [!a] {foo,bar}, part by part (1.0), and OSC 1.1's `//`: any number of
//!   containers, none included.
//!
//! Why a separate file: the wire is one job, apart from the tree that answers (tree.rs) and the sockets (server.rs).

use std::fmt::Write as _;

/// The time tag that means "at once" (63 zero bits, then a one).
pub const IMMEDIATELY: u64 = 1;
/// Seconds from 1900-01-01 (NTP (Network Time Protocol), the time tag's epoch) to 1970-01-01 (Unix).
pub const NTP_UNIX: u64 = 2_208_988_800;
/// How deep bundles and arrays may nest. Why: a hostile packet of nested bundles must not run the stack out.
const DEPTH: usize = 16;

/// One argument of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Argument {
    /// i: int32
    Int(i32),
    /// f: float32
    Float(f32),
    /// s: OSC-string
    String(String),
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
    /// c: an ASCII (American Standard Code for Information Interchange) character in 32 bits
    Char(u8),
    /// r: 32-bit RGBA (Red Green Blue Alpha) colour
    Rgba(u32),
    /// m: MIDI (Musical Instrument Digital Interface) message: port identifier, status, data1, data2
    Midi([u8; 4]),
    /// T
    True,
    /// F
    False,
    /// N: nil
    Nil,
    /// I: infinitum (an impulse, a bang)
    Infinitum,
    /// [ … ]: an array
    Array(Vec<Argument>),
}

/// A message: an address (pattern) and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub address: String,
    pub arguments: Vec<Argument>,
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
    /// A message to `address` with `arguments`.
    pub fn new(address: impl Into<String>, arguments: Vec<Argument>) -> Message {
        Message { address: address.into(), arguments }
    }
    /// The message's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + self.address.len());
        put_string(&mut out, &self.address);
        put_string(&mut out, &self.tags());
        for argument in &self.arguments {
            put_argument(&mut out, argument);
        }
        out
    }
    /// The type tag string (",fi").
    pub fn tags(&self) -> String {
        let mut tags = String::from(",");
        for argument in &self.arguments {
            tags_of(argument, &mut tags);
        }
        tags
    }
}

impl Packet {
    /// The packet's bytes.
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Packet::Message(message) => message.encode(),
            Packet::Bundle(bundle) => {
                let mut out = Vec::new();
                put_string(&mut out, "#bundle");
                out.extend_from_slice(&bundle.time.to_be_bytes());
                for element in &bundle.content {
                    let bytes = element.encode();
                    out.extend_from_slice(&(bytes.len() as i32).to_be_bytes());
                    out.extend_from_slice(&bytes);
                }
                out
            }
        }
    }
    /// Reads one packet: the whole of `bytes` (a datagram, or one packet cut from a stream).
    pub fn decode(bytes: &[u8]) -> Result<Packet, String> {
        decode_at(bytes, 0)
    }
}

fn tags_of(argument: &Argument, tags: &mut String) {
    let tag = match argument {
        Argument::Int(_) => 'i',
        Argument::Float(_) => 'f',
        Argument::String(_) => 's',
        Argument::Blob(_) => 'b',
        Argument::Long(_) => 'h',
        Argument::Time(_) => 't',
        Argument::Double(_) => 'd',
        Argument::Symbol(_) => 'S',
        Argument::Char(_) => 'c',
        Argument::Rgba(_) => 'r',
        Argument::Midi(_) => 'm',
        Argument::True => 'T',
        Argument::False => 'F',
        Argument::Nil => 'N',
        Argument::Infinitum => 'I',
        Argument::Array(items) => {
            tags.push('[');
            for item in items {
                tags_of(item, tags);
            }
            ']'
        }
    };
    tags.push(tag);
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// An OSC-string: the bytes, a null, then nulls to a multiple of four. A null inside the text ends it there.
fn put_string(out: &mut Vec<u8>, text: &str) {
    out.extend(text.bytes().take_while(|byte| *byte != 0));
    out.push(0);
    pad(out);
}

fn put_argument(out: &mut Vec<u8>, argument: &Argument) {
    match argument {
        Argument::Int(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::Float(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::String(text) | Argument::Symbol(text) => put_string(out, text),
        Argument::Blob(blob) => {
            out.extend_from_slice(&(blob.len() as i32).to_be_bytes());
            out.extend_from_slice(blob);
            pad(out);
        }
        Argument::Long(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::Time(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::Double(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::Char(character) => out.extend_from_slice(&(*character as u32).to_be_bytes()),
        Argument::Rgba(value) => out.extend_from_slice(&value.to_be_bytes()),
        Argument::Midi(midi) => out.extend_from_slice(midi),
        Argument::True | Argument::False | Argument::Nil | Argument::Infinitum => {}
        Argument::Array(items) => items.iter().for_each(|item| put_argument(out, item)),
    }
}

/// A reader over the bytes of one packet.
struct PacketReader<'bytes> {
    bytes: &'bytes [u8],
    at: usize,
}

impl<'bytes> PacketReader<'bytes> {
    fn take(&mut self, byte_count: usize, what: &str) -> Result<&'bytes [u8], String> {
        let end = self
            .at
            .checked_add(byte_count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| format!("{what}: the packet ends at byte {}", self.bytes.len()))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }
    fn unsigned_32(&mut self, what: &str) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4, what)?.try_into().unwrap_or_default()))
    }
    fn unsigned_64(&mut self, what: &str) -> Result<u64, String> {
        Ok(u64::from_be_bytes(self.take(8, what)?.try_into().unwrap_or_default()))
    }
    fn string(&mut self, what: &str) -> Result<String, String> {
        let rest = &self.bytes[self.at.min(self.bytes.len())..];
        let null_at = rest.iter().position(|byte| *byte == 0).ok_or_else(|| format!("{what}: an OSC-string has no null"))?;
        let text = String::from_utf8_lossy(&rest[..null_at]).into_owned();
        let padded_length = (null_at + 4) & !3; // the null and the padding
        self.take(padded_length, what)?;
        Ok(text)
    }
}

fn decode_at(bytes: &[u8], depth: usize) -> Result<Packet, String> {
    if depth > DEPTH {
        return Err(format!("bundles nested deeper than {DEPTH}"));
    }
    if bytes.is_empty() {
        return Err("an empty packet".into());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(format!("a packet of {} bytes: OSC packets are a multiple of four", bytes.len()));
    }
    let mut reader = PacketReader { bytes, at: 0 };
    match bytes[0] {
        b'#' => {
            let tag = reader.string("bundle")?;
            if tag != "#bundle" {
                return Err(format!("\"{tag}\": a bundle starts \"#bundle\""));
            }
            let time = reader.unsigned_64("bundle time tag")?;
            let mut content = Vec::new();
            while reader.at < bytes.len() {
                let element_size = reader.unsigned_32("bundle element size")? as usize;
                let element = reader.take(element_size, "bundle element")?;
                content.push(decode_at(element, depth + 1)?);
            }
            Ok(Packet::Bundle(Bundle { time, content }))
        }
        b'/' => {
            let address = reader.string("address")?;
            if reader.at >= bytes.len() {
                return Ok(Packet::Message(Message { address, arguments: vec![] })); // no type tag string (old senders)
            }
            if bytes[reader.at] != b',' {
                return Err(format!("{address}: the type tag string starts with a comma"));
            }
            let tags = reader.string("type tags")?;
            let mut tag_characters = tags[1..].chars();
            let arguments = read_arguments(&mut reader, &mut tag_characters, &address, 0)?;
            Ok(Packet::Message(Message { address, arguments }))
        }
        first_byte => Err(format!("a packet starts with '/' (a message) or '#' (a bundle), not 0x{first_byte:02x}")),
    }
}

fn read_arguments(reader: &mut PacketReader, tags: &mut std::str::Chars, address: &str, depth: usize) -> Result<Vec<Argument>, String> {
    let mut out = Vec::new();
    while let Some(tag) = tags.next() {
        out.push(match tag {
            'i' => Argument::Int(reader.unsigned_32(address)? as i32),
            'f' => Argument::Float(f32::from_bits(reader.unsigned_32(address)?)),
            's' => Argument::String(reader.string(address)?),
            'S' => Argument::Symbol(reader.string(address)?),
            'b' => {
                let blob_size = reader.unsigned_32(address)? as usize;
                let blob = reader.take(blob_size, address)?.to_vec();
                reader.take((4 - blob_size % 4) % 4, address)?;
                Argument::Blob(blob)
            }
            'h' => Argument::Long(reader.unsigned_64(address)? as i64),
            't' => Argument::Time(reader.unsigned_64(address)?),
            'd' => Argument::Double(f64::from_bits(reader.unsigned_64(address)?)),
            'c' => Argument::Char(reader.unsigned_32(address)? as u8),
            'r' => Argument::Rgba(reader.unsigned_32(address)?),
            'm' => Argument::Midi(reader.take(4, address)?.try_into().unwrap_or_default()),
            'T' => Argument::True,
            'F' => Argument::False,
            'N' => Argument::Nil,
            'I' => Argument::Infinitum,
            '[' => {
                if depth >= DEPTH {
                    return Err(format!("{address}: arrays nested deeper than {DEPTH}"));
                }
                Argument::Array(read_arguments(reader, tags, address, depth + 1)?)
            }
            ']' if depth > 0 => return Ok(out),
            ']' => return Err(format!("{address}: ']' with no '['")),
            unknown => return Err(format!("{address}: type tag '{unknown}' is not in the OSC spec")),
        });
    }
    if depth > 0 {
        return Err(format!("{address}: '[' with no ']'"));
    }
    Ok(out)
}

// ── Time tags ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// Now as a time tag (seconds since 1900 . fraction).
pub fn now_tag() -> u64 {
    let since_unix_epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    ((since_unix_epoch.as_secs() + NTP_UNIX) << 32) | (((since_unix_epoch.subsec_nanos() as u64) << 32) / 1_000_000_000)
}

/// A time tag as seconds since 1970 (Unix), fraction kept. IMMEDIATELY is now.
pub fn tag_unix(time_tag: u64) -> f64 {
    if time_tag == IMMEDIATELY {
        return tag_unix(now_tag());
    }
    (time_tag >> 32) as f64 - NTP_UNIX as f64 + (time_tag & 0xffff_ffff) as f64 / 4_294_967_296.0
}

// ── Streams (TCP (Transmission Control Protocol)) ───────────────────────────────────────────────────────────────────

/// SLIP's bytes (RFC 1055).
pub mod slip {
    pub const END: u8 = 0xC0;
    pub const ESCAPE: u8 = 0xDB;
    pub const ESCAPED_END: u8 = 0xDC;
    pub const ESCAPED_ESCAPE: u8 = 0xDD;
}

/// One packet framed with SLIP, as OSC 1.1 sends it on a stream: END, the escaped bytes, END.
pub fn slip_frame(packet: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(packet.len() + 8);
    out.push(slip::END);
    for &byte in packet {
        match byte {
            slip::END => out.extend_from_slice(&[slip::ESCAPE, slip::ESCAPED_END]),
            slip::ESCAPE => out.extend_from_slice(&[slip::ESCAPE, slip::ESCAPED_ESCAPE]),
            byte => out.push(byte),
        }
    }
    out.push(slip::END);
    out
}

/// One packet framed as OSC 1.0 sends it on a stream: its size (int32), then the packet.
pub fn size_frame(packet: &[u8]) -> Vec<u8> {
    let mut out = (packet.len() as i32).to_be_bytes().to_vec();
    out.extend_from_slice(packet);
    out
}

/// Cuts SLIP-framed packets from a stream, bytes as they come.
#[derive(Default)]
pub struct SlipReader {
    buffer: Vec<u8>,
    escaping: bool,
    /// most bytes in one packet (bigger ones are dropped whole)
    pub maximum: usize,
    over: bool,
}

impl SlipReader {
    /// A reader that keeps packets up to `maximum` bytes.
    pub fn new(maximum: usize) -> SlipReader {
        SlipReader { maximum, ..Default::default() }
    }
    /// Feeds bytes; gives each packet that they end (an empty frame, END END, is no packet). A packet over `maximum`
    /// gives Err in its place.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Result<Vec<u8>, String>> {
        let mut out = Vec::new();
        for &byte in bytes {
            if byte == slip::END {
                if self.over {
                    out.push(Err(format!("a SLIP packet over {} bytes", self.maximum)));
                } else if !self.buffer.is_empty() {
                    out.push(Ok(std::mem::take(&mut self.buffer)));
                }
                self.buffer.clear();
                self.escaping = false;
                self.over = false;
                continue;
            }
            let byte = if self.escaping {
                self.escaping = false;
                match byte {
                    slip::ESCAPED_END => slip::END,
                    slip::ESCAPED_ESCAPE => slip::ESCAPE,
                    byte => byte, // a protocol error: RFC 1055 keeps the byte
                }
            } else if byte == slip::ESCAPE {
                self.escaping = true;
                continue;
            } else {
                byte
            };
            if self.buffer.len() >= self.maximum {
                self.over = true;
            } else {
                self.buffer.push(byte);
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

/// The longest address pattern, in bytes. Why: a pattern is matched against every address of the Tap.
pub const LONGEST_PATTERN: usize = 1024;

/// Tells if the address pattern `pattern` matches the address `address` (both start with '/').
///
/// OSC 1.0: the same number of parts, each part matched by its pattern. OSC 1.1: `//` matches any number of
/// containers (none included), so "//level" matches "/faders/3/level".
///
/// A pattern longer than LONGEST_PATTERN matches nothing.
pub fn matches(pattern: &str, address: &str) -> bool {
    if pattern.len() > LONGEST_PATTERN {
        return false;
    }
    let (Some(pattern_rest), Some(address_rest)) = (pattern.strip_prefix('/'), address.strip_prefix('/')) else { return false };
    let pattern_parts: Vec<&str> = pattern_rest.split('/').collect();
    let address_parts: Vec<&str> = address_rest.split('/').collect();
    parts(&pattern_parts, &address_parts)
}

/// Matches the parts of a pattern against the parts of an address, in one pass over the pattern: `open` holds, for each
/// number of address parts, if the pattern so far can match exactly that many.
///
/// Why: a match that tries each length and goes back takes a time that doubles with each `*` or `//`, and a pattern
/// comes from any sender on the network.
fn parts(pattern_parts: &[&str], address_parts: &[&str]) -> bool {
    let mut open = vec![false; address_parts.len() + 1];
    open[0] = true;
    for (index, pattern_part) in pattern_parts.iter().enumerate() {
        // an empty part: `//` (or a leading one): any number of containers, then the rest
        if pattern_part.is_empty() && index + 1 < pattern_parts.len() {
            open_to_the_end(&mut open);
            continue;
        }
        for matched in (0..address_parts.len()).rev() {
            open[matched + 1] = open[matched] && part(pattern_part.as_bytes(), address_parts[matched].as_bytes());
        }
        open[0] = false;
    }
    open[address_parts.len()]
}

/// Opens every place after the first open one. Why: a `*` and a `//` match any length, none included.
fn open_to_the_end(open: &mut [bool]) {
    if let Some(first) = open.iter().position(|is_open| *is_open) {
        open[first..].fill(true);
    }
}

/// One part of a pattern against one part of an address. `open` holds, for each length of the text, if the pattern so
/// far can match exactly that much of it.
pub fn part(pattern: &[u8], text: &[u8]) -> bool {
    let mut open = vec![false; text.len() + 1];
    open[0] = true;
    let mut pattern = pattern;
    while let Some(&symbol) = pattern.first() {
        let mut used = 1;
        match symbol {
            b'*' => open_to_the_end(&mut open),
            b'{' => {
                let Some(close) = pattern.iter().position(|byte| *byte == b'}') else { return false };
                let before = std::mem::replace(&mut open, vec![false; text.len() + 1]);
                for alternative in pattern[1..close].split(|byte| *byte == b',') {
                    for start in 0..=text.len() {
                        if before[start] && text[start..].starts_with(alternative) {
                            open[start + alternative.len()] = true;
                        }
                    }
                }
                used = close + 1;
            }
            _ => {
                let mut set = None;
                if symbol == b'[' {
                    let Some(close) = pattern.iter().position(|byte| *byte == b']') else { return false };
                    set = Some(&pattern[1..close]);
                    used = close + 1;
                }
                for start in (0..text.len()).rev() {
                    let character = text[start];
                    open[start + 1] = open[start] && set.map_or(symbol == b'?' || symbol == character, |set| in_set(set, character));
                }
                open[0] = false;
            }
        }
        if !open.contains(&true) {
            return false;
        }
        pattern = &pattern[used..];
    }
    open[text.len()]
}

/// Tells if `character` is in the set of a `[…]`: single characters and ranges, the opposite after a `!`.
fn in_set(set: &[u8], character: u8) -> bool {
    let (negate, set) = set.strip_prefix(b"!").map_or((false, set), |rest| (true, rest));
    let mut hit = false;
    let mut set_index = 0;
    while set_index < set.len() {
        // a minus between two characters is a range; at the end it is itself
        if set_index + 2 < set.len() && set[set_index + 1] == b'-' {
            let (low, high) = (set[set_index].min(set[set_index + 2]), set[set_index].max(set[set_index + 2]));
            hit |= (low..=high).contains(&character);
            set_index += 3;
        } else {
            hit |= set[set_index] == character;
            set_index += 1;
        }
    }
    hit != negate
}

/// A name that a container or method may have: printable ASCII but none of ' ' # * , / ? [ ] { } (OSC 1.0).
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_graphic() && !b"#*,/?[]{}".contains(&byte))
}

// ── Text ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// An argument as short text for the monitor ("440", "\"hello\"", "T", "blob 12 bytes").
pub fn argument_text(argument: &Argument) -> String {
    match argument {
        Argument::Int(value) => value.to_string(),
        Argument::Float(value) => format!("{value}"),
        Argument::String(text) => format!("\"{text}\""),
        Argument::Symbol(text) => format!("'{text}"),
        Argument::Blob(blob) => format!("blob {} bytes", blob.len()),
        Argument::Long(value) => format!("{value}h"),
        Argument::Time(time_tag) if *time_tag == IMMEDIATELY => "at once".into(),
        Argument::Time(time_tag) => format!("t{:.3}", tag_unix(*time_tag)),
        Argument::Double(value) => format!("{value}d"),
        Argument::Char(character) => format!("'{}'", *character as char),
        Argument::Rgba(value) => format!("#{value:08x}"),
        Argument::Midi(midi) => format!("midi {:02x} {:02x} {:02x} {:02x}", midi[0], midi[1], midi[2], midi[3]),
        Argument::True => "T".into(),
        Argument::False => "F".into(),
        Argument::Nil => "N".into(),
        Argument::Infinitum => "I".into(),
        Argument::Array(items) => format!("[{}]", items.iter().map(argument_text).collect::<Vec<_>>().join(" ")),
    }
}

/// The arguments as one line of text.
pub fn arguments_text(arguments: &[Argument]) -> String {
    let mut line = String::new();
    for (argument_index, argument) in arguments.iter().enumerate() {
        if argument_index > 0 {
            line.push(' ');
        }
        let _ = write!(line, "{}", argument_text(argument));
    }
    line
}

/// An argument as JSON (JavaScript Object Notation): numbers as numbers, T/F as booleans, N as null, strings as text,
/// the rest as text.
pub fn argument_json(argument: &Argument) -> serde_json::Value {
    use serde_json::json;
    match argument {
        Argument::Int(value) => json!(value),
        // the shortest text of the float32 ("0.1", not 0.10000000149011612)
        Argument::Float(value) => format!("{value}").parse::<f64>().map(|number| json!(number)).unwrap_or(json!(null)),
        Argument::Long(value) => json!(value),
        Argument::Double(value) => json!(value),
        Argument::String(text) | Argument::Symbol(text) => json!(text),
        Argument::Char(character) => json!((*character as char).to_string()),
        Argument::True => json!(true),
        Argument::False => json!(false),
        Argument::Nil => json!(null),
        Argument::Infinitum => json!("I"),
        Argument::Array(items) => json!(items.iter().map(argument_json).collect::<Vec<_>>()),
        other => json!(argument_text(other)),
    }
}

/// JSON as an argument: a whole number → i (h when it does not fit), any other number → f, true/false → T/F,
/// null → N, text → s, an array → [ ].
pub fn json_argument(value: &serde_json::Value) -> Argument {
    use serde_json::Value;
    match value {
        Value::Bool(true) => Argument::True,
        Value::Bool(false) => Argument::False,
        Value::Null => Argument::Nil,
        Value::Number(number) => match number.as_i64() {
            Some(whole) if i32::try_from(whole).is_ok() => Argument::Int(whole as i32),
            Some(whole) => Argument::Long(whole),
            None => Argument::Float(number.as_f64().unwrap_or(0.0) as f32),
        },
        Value::String(text) => Argument::String(text.clone()),
        Value::Array(items) => Argument::Array(items.iter().map(json_argument).collect()),
        Value::Object(_) => Argument::String(value.to_string()),
    }
}

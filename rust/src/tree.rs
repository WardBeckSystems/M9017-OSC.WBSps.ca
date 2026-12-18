// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The OSC address space: the tree of the Tap, the same tree that IS-12, Ember+, ST 2138, SNMP and RPC serve (the
//! parameter registry, wbs_plugin::params). Each parameter is an OSC method at "/" + its path:
//!
//!   /faders/3/level            no arguments: its value comes back (the same address, the value as the argument)
//!   /faders/3/level -6.5       one argument: set (CONTROL on); the new value comes back
//!   /coms/talkback/all/off     an action: fired by a message with no argument, or a true one (1, 1.0, T, I);
//!                              a false one (0, 0.0, F: a button let go) does nothing
//!   /faders/*/on, //level      a pattern: every parameter that it matches (OSC 1.0 rules, and 1.1's `//`); a
//!                              pattern never fires an action (only its own address does)
//!
//! A value goes out as: bool → i 0/1, a whole-step number → i, any other number → f, an option or text → s, no
//! value yet → N. A value comes in as any of i f h d T F s (an option by its name or its number from 0).
//!
//! The service's own methods are under /wbs (no parameter has a module of that name):
//!
//!   /wbs/ping                  → /wbs/pong
//!   /wbs/version               → /wbs/version "WBS OSC 1.0" "<Tap version>"
//!   /wbs/control               → /wbs/control T|F: sets and fires work only while CONTROL is on (set at the XTM)
//!   /wbs/list                  → /wbs/list "faders" "coms" …: the modules (the containers under the root)
//!   /wbs/list <pattern>        → /wbs/list <address>… (64 a message), then /wbs/list/end <count>
//!   /wbs/info <address>        → /wbs/info <address> <label> <kind> <access r|w|rw|fire> [min max unit | options…]
//!   /wbs/subscribe [pattern] [port]  every change that matches (default: all) is sent to the sender (UDP: at its
//!                              address, or at `port` of it, for 60 s: send it again to keep it; TCP: while connected)
//!                              → /wbs/subscribed <pattern> <seconds>
//!   /wbs/unsubscribe           → /wbs/unsubscribed
//!
//! A message that goes wrong answers /wbs/error <address> <why>.

use crate::osc::{self, Arg, Message};
use serde_json::{json, Value};
use wbs_plugin::params::{self, Entry, Kind, Param};

/// This protocol's name and version (/wbs/version).
pub const PROTOCOL: &str = "WBS OSC 1.0";
/// Addresses in one /wbs/list answer. Why: a datagram stays under ~2 KB, below any path's MTU after IP fragments.
const LIST_CHUNK: usize = 32;
/// Most parameters one message may set or read. Why: "//*" with an argument must not set the whole console.
pub const MATCH_MAX: usize = 512;
/// The service's container.
pub const SERVICE: &str = "/wbs/";

/// Who sent a message, for the subscriptions and the log.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Peer {
    /// a UDP sender
    Udp(std::net::SocketAddr),
    /// a TCP connection (its id), with its far address
    Tcp(u64, std::net::SocketAddr),
    /// the XTM's own face (POST /api/osc {"message"})
    Xtm,
}

impl Peer {
    /// The address as text ("10.0.0.5:8000", "XTM").
    pub fn text(&self) -> String {
        match self {
            Peer::Udp(a) => a.to_string(),
            Peer::Tcp(_, a) => format!("{a} tcp"),
            Peer::Xtm => "XTM".into(),
        }
    }
}

/// A parameter's OSC address.
pub fn address(p: &Param) -> String {
    format!("/{}", p.path)
}

/// Each parameter that `pattern` matches (a literal address: that one alone, quickly).
pub fn matching(pattern: &str) -> Vec<Entry> {
    if osc::is_literal(pattern) {
        return pattern.strip_prefix('/').and_then(params::find_served).into_iter().collect();
    }
    params::served().into_iter().filter(|e| osc::matches(pattern, &address(&e.param))).collect()
}

/// The modules: the first part of every path, in the registry's order.
pub fn modules() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in params::served() {
        let m = e.param.path.split('/').next().unwrap_or("").to_string();
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

/// The OSC type tag a parameter's value travels as.
pub fn tag(p: &Param) -> char {
    match p.kind {
        Kind::Bool => 'i',
        Kind::Number { step, .. } if step >= 1.0 => 'i',
        Kind::Number { .. } => 'f',
        Kind::Enum(_) | Kind::Text => 's',
        Kind::Action => 'I',
    }
}

/// A value as an argument, by its parameter's kind.
pub fn value_arg(p: &Param, v: &Value) -> Arg {
    match (&p.kind, v) {
        (_, Value::Null) => Arg::Nil,
        (Kind::Bool, v) => Arg::Int(truthy_json(v) as i32),
        (Kind::Number { step, .. }, Value::Number(n)) if *step >= 1.0 => Arg::Int(n.as_f64().unwrap_or(0.0).round() as i32),
        (Kind::Number { .. }, Value::Number(n)) => Arg::Float(n.as_f64().unwrap_or(0.0) as f32),
        (_, Value::String(s)) => Arg::Str(s.clone()),
        (_, v) => osc::json_arg(v),
    }
}

fn truthy_json(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(s) => matches!(s.to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"),
        _ => false,
    }
}

/// Is an argument "pressed": 1, 1.0, T, I, a non-empty word that is not off/false/0.
pub fn truthy(a: &Arg) -> bool {
    match a {
        Arg::Int(v) => *v != 0,
        Arg::Long(v) => *v != 0,
        Arg::Float(v) => *v >= 0.5,
        Arg::Double(v) => *v >= 0.5,
        Arg::True | Arg::Inf => true,
        Arg::False | Arg::Nil => false,
        Arg::Str(s) | Arg::Symbol(s) => !matches!(s.to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"),
        Arg::Array(v) => v.first().is_some_and(truthy),
        _ => true,
    }
}

fn number(a: &Arg) -> Option<f64> {
    match a {
        Arg::Int(v) => Some(*v as f64),
        Arg::Long(v) => Some(*v as f64),
        Arg::Float(v) => format!("{v}").parse().ok(),
        Arg::Double(v) => Some(*v),
        Arg::True => Some(1.0),
        Arg::False => Some(0.0),
        Arg::Str(s) | Arg::Symbol(s) => s.trim().parse().ok(),
        Arg::Array(v) => v.first().and_then(number),
        _ => None,
    }
}

/// An argument as the value of a parameter (its kind's JSON), or why it cannot be.
pub fn arg_value(p: &Param, a: &Arg) -> Result<Value, String> {
    match &p.kind {
        Kind::Bool => Ok(json!(truthy(a))),
        Kind::Number { .. } => number(a).map(|n| json!(n)).ok_or_else(|| format!("{} is a number, not {}", p.path, osc::arg_text(a))),
        Kind::Enum(opts) => match a {
            Arg::Str(s) | Arg::Symbol(s) => {
                opts.iter().find(|o| o.eq_ignore_ascii_case(s)).map(|o| json!(o)).ok_or_else(|| format!("{}: one of {}", p.path, opts.join(", ")))
            }
            other => {
                let i = number(other).ok_or_else(|| format!("{}: an option's name or number", p.path))?;
                opts.get(i.round().max(0.0) as usize).map(|o| json!(o)).ok_or_else(|| format!("{}: options 0 … {}", p.path, opts.len().saturating_sub(1)))
            }
        },
        Kind::Text => Ok(match a {
            Arg::Str(s) | Arg::Symbol(s) => json!(s),
            other => json!(osc::arg_text(other)),
        }),
        Kind::Action => Ok(Value::Null),
    }
}

fn access(p: &Param) -> &'static str {
    match (p.kind == Kind::Action, p.get.is_some(), p.set.is_some()) {
        (true, _, _) => "fire",
        (_, true, true) => "rw",
        (_, true, false) => "r",
        (_, false, true) => "w",
        _ => "",
    }
}

fn err(addr: &str, why: impl Into<String>) -> Message {
    Message::new("/wbs/error", vec![Arg::Str(addr.into()), Arg::Str(why.into())])
}

/// What one message did, for the monitor: the answers to send back, and a word of what happened.
pub struct Done {
    pub replies: Vec<Message>,
    pub did: String,
}

/// One message, dispatched: the parameters it reads, sets or fires, or a service method. `peer` is the sender (the
/// subscriptions are its).
pub fn dispatch(peer: &Peer, m: &Message) -> Done {
    if m.addr == "/wbs" || m.addr.starts_with(SERVICE) {
        return service(peer, m);
    }
    if !m.addr.starts_with('/') {
        return Done { replies: vec![err(&m.addr, "an address starts with /")], did: "refused".into() };
    }
    let found = matching(&m.addr);
    if found.is_empty() {
        return Done { replies: vec![err(&m.addr, "no such address (/wbs/list lists them)")], did: "no such address".into() };
    }
    if found.len() > MATCH_MAX && !m.args.is_empty() {
        return Done { replies: vec![err(&m.addr, format!("{} parameters match: at most {MATCH_MAX} are set at once", found.len()))], did: "too many".into() };
    }
    let mut replies = Vec::new();
    let (mut read, mut set, mut fired, mut errors) = (0, 0, 0, 0);
    let mut last_err = String::new();
    let wants_value = m.args.is_empty();
    if wants_value {
        params::want();
    }
    let literal = osc::is_literal(&m.addr);
    for e in found.iter().take(MATCH_MAX) {
        let p = &e.param;
        let a = address(p);
        if p.kind == Kind::Action {
            // a pattern reads and sets; it never fires (a "/coms/*" read must not press every key)
            if !literal {
                continue;
            }
            // an action fires on a message with no argument or a true one; a false one (a button let go) is nothing
            if m.args.first().is_some_and(|x| !truthy(x)) {
                continue;
            }
            match fire(p) {
                Ok(()) => fired += 1,
                Err(why) => {
                    errors += 1;
                    replies.push(err(&a, &why));
                    last_err = why;
                }
            }
            continue;
        }
        if wants_value {
            if p.get.is_none() {
                continue;
            }
            replies.push(Message::new(a, vec![value_arg(p, &e.value)]));
            read += 1;
            continue;
        }
        let before = e.value.clone();
        match arg_value(p, &m.args[0]).and_then(|v| set_value(p, &v)) {
            // No echo when nothing changed: a value that comes back (another service's echo) ends there.
            Ok(now) if now == before => set += 1,
            Ok(now) => {
                set += 1;
                replies.push(Message::new(a, vec![value_arg(p, &now)]));
            }
            Err(why) => {
                errors += 1;
                replies.push(err(&a, &why));
                last_err = why;
            }
        }
    }
    let mut did = Vec::new();
    if read > 0 {
        did.push(format!("read {read}"));
    }
    if set > 0 {
        did.push(format!("set {set}"));
    }
    if fired > 0 {
        did.push(format!("fired {fired}"));
    }
    if errors > 0 {
        did.push(if errors == 1 { last_err } else { format!("{errors} refused: {last_err}") });
    }
    if did.is_empty() {
        did.push("nothing (a button let go)".into());
    }
    Done { replies, did: did.join(", ") }
}

fn set_value(p: &Param, v: &Value) -> Result<Value, String> {
    if !crate::control() {
        return Err("CONTROL is off: OSC is read only".into());
    }
    if p.set.is_none() {
        return Err(format!("{} is read only", p.path));
    }
    params::set(&p.path, v)?;
    Ok(params::value(&p.path))
}

fn fire(p: &Param) -> Result<(), String> {
    if !crate::control() {
        return Err("CONTROL is off: OSC is read only".into());
    }
    if p.set.is_none() {
        return Err(format!("{} has nothing to fire", p.path));
    }
    params::set(&p.path, &Value::Null).map(|_| ())
}

fn text_arg(m: &Message, i: usize) -> Option<String> {
    match m.args.get(i) {
        Some(Arg::Str(s) | Arg::Symbol(s)) => Some(s.clone()),
        _ => None,
    }
}

/// Tells if `m` is an answer of another OSC service (its pong, error, version, list or info reply), not a question.
///
/// Why: an answer is never answered. Two Taps that answered each other's answers would do so with no end, a feedback
/// cascade (user, 2026-12-17: "control protocols only pass on real data not data from others").
pub fn is_answer(m: &Message) -> bool {
    match m.addr.as_str() {
        "/wbs/pong" | "/wbs/error" | "/wbs/subscribed" | "/wbs/unsubscribed" | "/wbs/list/end" => true,
        "/wbs/version" | "/wbs/control" => !m.args.is_empty(),
        "/wbs/list" => m.args.len() > 1,
        "/wbs/info" => m.args.len() > 1,
        _ => false,
    }
}

fn service(peer: &Peer, m: &Message) -> Done {
    let one = |r: Message, did: &str| Done { replies: vec![r], did: did.into() };
    if is_answer(m) {
        return Done { replies: Vec::new(), did: "an answer: not answered".into() };
    }
    match m.addr.as_str() {
        "/wbs/ping" => one(Message::new("/wbs/pong", m.args.clone()), "pong"),
        "/wbs/version" => one(Message::new("/wbs/version", vec![Arg::Str(PROTOCOL.into()), Arg::Str(env!("CARGO_PKG_VERSION").into())]), "version"),
        "/wbs/control" => one(Message::new("/wbs/control", vec![if crate::control() { Arg::True } else { Arg::False }]), "control"),
        "/wbs/list" => match text_arg(m, 0) {
            None => one(Message::new("/wbs/list", modules().into_iter().map(Arg::Str).collect()), "modules"),
            Some(pat) => {
                let pat = if pat.starts_with('/') { pat } else { format!("/{pat}") };
                let all: Vec<String> = matching(&pat).iter().map(|e| address(&e.param)).collect();
                let mut replies: Vec<Message> = all.chunks(LIST_CHUNK).map(|c| Message::new("/wbs/list", c.iter().cloned().map(Arg::Str).collect())).collect();
                replies.push(Message::new("/wbs/list/end", vec![Arg::Int(all.len() as i32)]));
                Done { replies, did: format!("listed {}", all.len()) }
            }
        },
        "/wbs/info" => {
            let Some(a) = text_arg(m, 0) else { return one(err(&m.addr, "/wbs/info <address>"), "refused") };
            let a = if a.starts_with('/') { a } else { format!("/{a}") };
            let Some(e) = a.strip_prefix('/').and_then(params::find_served) else { return one(err(&a, "no such address"), "no such address") };
            let p = &e.param;
            let mut args = vec![Arg::Str(a.clone()), Arg::Str(p.label.clone()), Arg::Str(p.kind.name().into()), Arg::Str(access(p).into()), Arg::Str(tag(p).to_string())];
            match &p.kind {
                Kind::Number { min, max, unit, .. } => args.extend([Arg::Float(*min as f32), Arg::Float(*max as f32), Arg::Str(unit.to_string())]),
                Kind::Enum(o) => args.extend(o.iter().cloned().map(Arg::Str)),
                _ => {}
            }
            one(Message::new("/wbs/info", args), "info")
        }
        "/wbs/subscribe" => {
            let pat = text_arg(m, 0).map(|p| if p.starts_with('/') { p } else { format!("/{p}") }).unwrap_or_else(|| "//*".into());
            let port = m.args.iter().find_map(|a| match a {
                Arg::Int(p) if (1..=65535).contains(p) => Some(*p as u16),
                _ => None,
            });
            match crate::subs::add(peer, &pat, port) {
                Ok(secs) => one(Message::new("/wbs/subscribed", vec![Arg::Str(pat), Arg::Int(secs as i32)]), "subscribed"),
                Err(why) => one(err(&m.addr, why), "refused"),
            }
        }
        "/wbs/unsubscribe" => {
            crate::subs::remove(peer);
            one(Message::new("/wbs/unsubscribed", vec![]), "unsubscribed")
        }
        // No error back: the other side may be a service too, and errors would go back and forth.
        _ => Done { replies: Vec::new(), did: "no such method (not answered)".into() },
    }
}

// ── OSCQuery (the tree as JSON over HTTP, on the TCP port) ──────────────────────────────────────────────────────────

/// The OSCQuery node of one parameter.
fn method_node(e: &Entry) -> Value {
    let p = &e.param;
    let mut n = serde_json::Map::new();
    n.insert("FULL_PATH".into(), json!(address(p)));
    n.insert("DESCRIPTION".into(), json!(p.label));
    let acc = match access(p) {
        "r" => 1,
        "w" | "fire" => 2,
        "rw" => 3,
        _ => 0,
    };
    n.insert("ACCESS".into(), json!(acc));
    let t = tag(p);
    n.insert("TYPE".into(), json!(t.to_string()));
    match &p.kind {
        Kind::Number { min, max, unit, .. } => {
            n.insert("RANGE".into(), json!([{"MIN": min, "MAX": max}]));
            if !unit.is_empty() {
                n.insert("UNIT".into(), json!([unit]));
            }
        }
        Kind::Enum(o) => {
            n.insert("RANGE".into(), json!([{"VALS": o}]));
        }
        Kind::Bool => {
            n.insert("RANGE".into(), json!([{"MIN": 0, "MAX": 1}]));
        }
        _ => {}
    }
    if t != 'I' && p.get.is_some() {
        n.insert("VALUE".into(), json!([osc::arg_json(&value_arg(p, &e.value))]));
    }
    Value::Object(n)
}

/// The OSCQuery answer for `path` (and an attribute query, "VALUE", "RANGE" …): (status, JSON).
pub fn oscquery(path: &str, attr: &str) -> (u16, Value) {
    let path = if path.len() > 1 { path.trim_end_matches('/') } else { path };
    if attr == "HOST_INFO" {
        return (200, host_info());
    }
    params::want();
    if let Some(e) = path.strip_prefix('/').filter(|p| !p.is_empty()).and_then(params::find_served) {
        let n = method_node(&e);
        return if attr.is_empty() { (200, n) } else { n.get(attr).map(|v| (200, json!({attr: v}))).unwrap_or((204, Value::Null)) };
    }
    // a container: every parameter under it, as a tree
    let prefix = if path == "/" { "/".to_string() } else { format!("{path}/") };
    let mut root = json!({"FULL_PATH": path, "ACCESS": 0, "CONTENTS": {}});
    let mut any = false;
    for e in params::served() {
        let a = address(&e.param);
        let Some(rest) = a.strip_prefix(&prefix) else { continue };
        any = true;
        let mut node = &mut root;
        let mut full = path.trim_end_matches('/').to_string();
        let parts: Vec<&str> = rest.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            full = format!("{full}/{part}");
            let contents = node["CONTENTS"].as_object_mut().expect("a container has CONTENTS");
            if i + 1 == parts.len() {
                match contents.get_mut(*part).and_then(Value::as_object_mut) {
                    // a container there already (a parameter and a container at one address): both, in one node
                    Some(have) => {
                        if let Value::Object(m) = method_node(&e) {
                            have.extend(m);
                        }
                    }
                    None => {
                        contents.insert(part.to_string(), method_node(&e));
                    }
                }
                break;
            }
            node = contents.entry(part.to_string()).or_insert_with(|| json!({"FULL_PATH": full, "ACCESS": 0, "CONTENTS": {}}));
            if !node["CONTENTS"].is_object() {
                // a parameter and a container at one address: the container wins the CONTENTS, the value stays
                node["CONTENTS"] = json!({});
            }
        }
    }
    if !any && path != "/" {
        return (404, json!({"error": format!("no address {path}")}));
    }
    if !attr.is_empty() {
        return root.get(attr).map(|v| (200, json!({attr: v}))).unwrap_or((204, Value::Null));
    }
    (200, root)
}

/// OSCQuery's HOST_INFO: the name, the OSC port and transports, the attributes this server gives.
pub fn host_info() -> Value {
    let port = crate::serving().map(|s| s.0).unwrap_or_else(crate::port);
    json!({
        "NAME": format!("WBS OSC {}", crate::host_name()),
        "OSC_PORT": port,
        "OSC_TRANSPORT": "UDP",
        "EXTENSIONS": {"ACCESS": true, "VALUE": true, "RANGE": true, "DESCRIPTION": true, "TYPE": true, "UNIT": true,
                       "FULL_PATH": true, "CONTENTS": true, "LISTEN": false, "PATH_CHANGED": false, "TAGS": false, "CRITICAL": false,
                       "CLIPMODE": false, "OVERLOADS": false, "EXTENDED_TYPE": false, "HTML": false, "ECHO": false}
    })
}

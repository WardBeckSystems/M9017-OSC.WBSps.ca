// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The OSC (Open Sound Control) address space: the tree of the Tap, the same tree that IS-12, Ember+, ST 2138, SNMP
//! (Simple Network Management Protocol) and RPC (Remote Procedure Call) serve (the parameter registry,
//! `wbs_plugin::params`). Each parameter is an OSC method at "/" + its path:
//!
//!   /faders/3/level            no arguments: its value comes back (the same address, the value as the argument)
//!   /faders/3/level -6.5       one argument: set (CONTROL on); the new value comes back
//!   /coms/talkback/all/off     an action: fired by a message with no argument, or a true one (1, 1.0, T, I);
//!                              a false one (0, 0.0, F: a button let go) does nothing
//!   /faders/*/on, //level      a pattern: every parameter that it matches (OSC 1.0 rules, and 1.1's `//`); a
//!                              pattern never fires an action (only its own address does)
//!
//! A value goes out as: boolean → i 0/1, a whole-step number → i, any other number → f, an option or text → s, no
//! value yet → N. A value comes in as any of i f h d T F s (an option by its name or its number from 0).
//!
//! The service's own methods are under /wbs (no parameter has a module of that name):
//!
//!   /wbs/ping                  → /wbs/pong
//!   /wbs/version               → /wbs/version "WBS OSC 1.0" "<Tap version>"
//!   /wbs/control               → /wbs/control T|F: sets and fires work only while CONTROL is on (set at the XTM
//!                              (Ward-Beck XTM console))
//!   /wbs/list                  → /wbs/list "faders" "coms" …: the modules (the containers under the root)
//!   /wbs/list <pattern>        → /wbs/list <address>… (64 a message), then /wbs/list/end <count>
//!   /wbs/info <address>        → /wbs/info <address> <label> <kind> <access `r`|`w`|`rw`|fire> [minimum maximum unit | options…]
//!   /wbs/subscribe [pattern] [port]  every change that matches (default: all) is sent to the sender (UDP (User
//!                              Datagram Protocol): at its address, or at `port` of it, for 60 seconds: send it again
//!                              to keep it; TCP (Transmission Control Protocol): while connected)
//!                              → /wbs/subscribed <pattern> <seconds>; and /wbs/list/changed <count> each time
//!                              the tree grows (a module started: list again)
//!   /wbs/unsubscribe           → /wbs/unsubscribed
//!
//! A message that goes wrong answers /wbs/error <address> <why>.

use crate::osc::{self, Argument, Message};
use serde_json::{json, Value};
use wbs_plugin::params::{self, Entry, Kind, Parameter};

/// This protocol's name and version (/wbs/version).
pub const PROTOCOL: &str = "WBS OSC 1.0";
/// Addresses in one /wbs/list answer. Why: a datagram stays under about 2 kilobytes, below any path's MTU
/// (Maximum Transmission Unit) after IP (Internet Protocol) fragments.
const LIST_CHUNK: usize = 32;
/// Most parameters one message may set or read. Why: "//*" with an argument must not set the whole console.
pub const MATCH_MAXIMUM: usize = 512;
/// The service's container.
pub const SERVICE: &str = "/wbs/";

/// Who sent a message, for the subscriptions and the log.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Peer {
    /// a UDP sender
    Udp(std::net::SocketAddr),
    /// a TCP connection (its identifier), with its far address
    Tcp(u64, std::net::SocketAddr),
    /// the XTM's own face (POST /api/osc {"message"})
    Xtm,
}

impl Peer {
    /// Tells if this sender may set and fire: the XTM's own face always, else `WBS_CONTROL_PEERS` decides
    /// (wbs_common::guard::control_write_allowed). OSC carries no token. A UDP sender address can be forged.
    pub fn may_write(&self) -> bool {
        match self {
            Peer::Udp(sender) => wbs_common::guard::control_write_allowed(Some(sender.ip()), None),
            Peer::Tcp(_, far) => wbs_common::guard::control_write_allowed(Some(far.ip()), None),
            Peer::Xtm => true,
        }
    }

    /// The address as text ("10.0.0.5:8000", "XTM").
    pub fn text(&self) -> String {
        match self {
            Peer::Udp(sender) => sender.to_string(),
            Peer::Tcp(_, far) => format!("{far} tcp"),
            Peer::Xtm => "XTM".into(),
        }
    }
}

/// A parameter's OSC address.
pub fn address(parameter: &Parameter) -> String {
    format!("/{}", parameter.path)
}

/// Each parameter that `pattern` matches (a literal address: that one alone, quickly).
pub fn matching(pattern: &str) -> Vec<Entry> {
    if osc::is_literal(pattern) {
        return pattern.strip_prefix('/').and_then(params::find_served).into_iter().collect();
    }
    params::served().into_iter().filter(|entry| osc::matches(pattern, &address(&entry.param))).collect()
}

/// The modules: the first part of every path, in the registry's order.
pub fn modules() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in params::served() {
        let module = entry.param.path.split('/').next().unwrap_or("").to_string();
        if !out.contains(&module) {
            out.push(module);
        }
    }
    out
}

/// The OSC type tag a parameter's value travels as.
pub fn tag(parameter: &Parameter) -> char {
    match parameter.kind {
        Kind::Bool => 'i',
        Kind::Number { step, .. } if step >= 1.0 => 'i',
        Kind::Number { .. } => 'f',
        Kind::Enum(_) | Kind::Text => 's',
        Kind::Action => 'I',
    }
}

/// A value as an argument, by its parameter's kind.
pub fn value_argument(parameter: &Parameter, value: &Value) -> Argument {
    match (&parameter.kind, value) {
        (_, Value::Null) => Argument::Nil,
        (Kind::Bool, value) => Argument::Int(truthy_json(value) as i32),
        (Kind::Number { step, .. }, Value::Number(number)) if *step >= 1.0 => Argument::Int(number.as_f64().unwrap_or(0.0).round() as i32),
        (Kind::Number { .. }, Value::Number(number)) => Argument::Float(number.as_f64().unwrap_or(0.0) as f32),
        (_, Value::String(text)) => Argument::String(text.clone()),
        (_, value) => osc::json_argument(value),
    }
}

fn truthy_json(value: &Value) -> bool {
    match value {
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(text) => matches!(text.to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"),
        _ => false,
    }
}

/// Is an argument "pressed": 1, 1.0, T, I, a non-empty word that is not off/false/0.
pub fn truthy(argument: &Argument) -> bool {
    match argument {
        Argument::Int(value) => *value != 0,
        Argument::Long(value) => *value != 0,
        Argument::Float(value) => *value >= 0.5,
        Argument::Double(value) => *value >= 0.5,
        Argument::True | Argument::Infinitum => true,
        Argument::False | Argument::Nil => false,
        Argument::String(text) | Argument::Symbol(text) => !matches!(text.to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"),
        Argument::Array(items) => items.first().is_some_and(truthy),
        _ => true,
    }
}

fn number(argument: &Argument) -> Option<f64> {
    match argument {
        Argument::Int(value) => Some(*value as f64),
        Argument::Long(value) => Some(*value as f64),
        Argument::Float(value) => format!("{value}").parse().ok(),
        Argument::Double(value) => Some(*value),
        Argument::True => Some(1.0),
        Argument::False => Some(0.0),
        Argument::String(text) | Argument::Symbol(text) => text.trim().parse().ok(),
        Argument::Array(items) => items.first().and_then(number),
        _ => None,
    }
}

/// An argument as the value of a parameter (its kind's JSON (JavaScript Object Notation)), or why it cannot be.
pub fn argument_value(parameter: &Parameter, argument: &Argument) -> Result<Value, String> {
    match &parameter.kind {
        Kind::Bool => Ok(json!(truthy(argument))),
        Kind::Number { .. } => number(argument)
            .map(|number| json!(number))
            .ok_or_else(|| format!("{} is a number, not {}", parameter.path, osc::argument_text(argument))),
        Kind::Enum(options) => match argument {
            Argument::String(text) | Argument::Symbol(text) => options
                .iter()
                .find(|option| option.eq_ignore_ascii_case(text))
                .map(|option| json!(option))
                .ok_or_else(|| format!("{}: one of {}", parameter.path, options.join(", "))),
            other => {
                let option_number = number(other).ok_or_else(|| format!("{}: an option's name or number", parameter.path))?;
                options
                    .get(option_number.round().max(0.0) as usize)
                    .map(|option| json!(option))
                    .ok_or_else(|| format!("{}: options 0 … {}", parameter.path, options.len().saturating_sub(1)))
            }
        },
        Kind::Text => Ok(match argument {
            Argument::String(text) | Argument::Symbol(text) => json!(text),
            other => json!(osc::argument_text(other)),
        }),
        Kind::Action => Ok(Value::Null),
    }
}

fn access(parameter: &Parameter) -> &'static str {
    match (parameter.kind == Kind::Action, parameter.get.is_some(), parameter.set.is_some()) {
        (true, _, _) => "fire",
        (_, true, true) => "rw",
        (_, true, false) => "r",
        (_, false, true) => "w",
        _ => "",
    }
}

fn error_message(address: &str, why: impl Into<String>) -> Message {
    Message::new("/wbs/error", vec![Argument::String(address.into()), Argument::String(why.into())])
}

/// What one message did, for the monitor: the answers to send back, and a word of what happened.
pub struct Done {
    pub replies: Vec<Message>,
    pub did: String,
}

/// One message, dispatched: the parameters it reads, sets or fires, or a service method. `peer` is the sender (the
/// subscriptions are its).
pub fn dispatch(peer: &Peer, message: &Message) -> Done {
    if message.address == "/wbs" || message.address.starts_with(SERVICE) {
        return service(peer, message);
    }
    if !message.address.starts_with('/') {
        return Done { replies: vec![error_message(&message.address, "an address starts with /")], did: "refused".into() };
    }
    let found = matching(&message.address);
    if found.is_empty() {
        return Done { replies: vec![error_message(&message.address, "no such address (/wbs/list lists them)")], did: "no such address".into() };
    }
    if found.len() > MATCH_MAXIMUM && !message.arguments.is_empty() {
        let why = format!("{} parameters match: at most {MATCH_MAXIMUM} are set at once", found.len());
        return Done { replies: vec![error_message(&message.address, why)], did: "too many".into() };
    }
    let mut replies = Vec::new();
    let (mut read, mut set, mut fired, mut errors) = (0, 0, 0, 0);
    let mut last_error = String::new();
    let wants_value = message.arguments.is_empty();
    if wants_value {
        params::want();
    }
    let literal = osc::is_literal(&message.address);
    for entry in found.iter().take(MATCH_MAXIMUM) {
        let parameter = &entry.param;
        let parameter_address = address(parameter);
        if parameter.kind == Kind::Action {
            // a pattern reads and sets; it never fires (a "/coms/*" read must not press every key)
            if !literal {
                continue;
            }
            // an action fires on a message with no argument or a true one; a false one (a button let go) is nothing
            if message.arguments.first().is_some_and(|first| !truthy(first)) {
                continue;
            }
            match allowed(peer).and_then(|()| fire(parameter)) {
                Ok(()) => fired += 1,
                Err(why) => {
                    errors += 1;
                    replies.push(error_message(&parameter_address, &why));
                    last_error = why;
                }
            }
            continue;
        }
        if wants_value {
            if parameter.get.is_none() {
                continue;
            }
            replies.push(Message::new(parameter_address, vec![value_argument(parameter, &entry.value)]));
            read += 1;
            continue;
        }
        let before = entry.value.clone();
        match allowed(peer).and_then(|()| argument_value(parameter, &message.arguments[0])).and_then(|value| set_value(parameter, &value)) {
            // No echo when nothing changed: a value that comes back (another service's echo) ends there.
            Ok(now) if now == before => set += 1,
            Ok(now) => {
                set += 1;
                replies.push(Message::new(parameter_address, vec![value_argument(parameter, &now)]));
            }
            Err(why) => {
                errors += 1;
                replies.push(error_message(&parameter_address, &why));
                last_error = why;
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
        did.push(if errors == 1 { last_error } else { format!("{errors} refused: {last_error}") });
    }
    if did.is_empty() {
        did.push("nothing (a button let go)".into());
    }
    Done { replies, did: did.join(", ") }
}

/// Refuses a set or a fire from a sender that `WBS_CONTROL_PEERS` does not allow. Why: dispatch() asks before it acts.
fn allowed(peer: &Peer) -> Result<(), String> {
    peer.may_write().then_some(()).ok_or_else(|| wbs_common::guard::CONTROL_PEER_REFUSAL.to_string())
}

fn set_value(parameter: &Parameter, value: &Value) -> Result<Value, String> {
    if !crate::control() {
        return Err("CONTROL is off: OSC is read only".into());
    }
    if parameter.set.is_none() {
        return Err(format!("{} is read only", parameter.path));
    }
    params::set(&parameter.path, value)?;
    Ok(params::value(&parameter.path))
}

fn fire(parameter: &Parameter) -> Result<(), String> {
    if !crate::control() {
        return Err("CONTROL is off: OSC is read only".into());
    }
    if parameter.set.is_none() {
        return Err(format!("{} has nothing to fire", parameter.path));
    }
    params::set(&parameter.path, &Value::Null).map(|_| ())
}

fn text_argument(message: &Message, argument_index: usize) -> Option<String> {
    match message.arguments.get(argument_index) {
        Some(Argument::String(text) | Argument::Symbol(text)) => Some(text.clone()),
        _ => None,
    }
}

/// Tells if `message` is an answer of another OSC service (its pong, error, version, list or information reply), not a
/// question.
///
/// Why: an answer is never answered. Two Taps that answered each other's answers would do so with no end, a feedback
/// cascade (user, 2026-12-17: "control protocols only pass on real data not data from others").
pub fn is_answer(message: &Message) -> bool {
    match message.address.as_str() {
        "/wbs/pong" | "/wbs/error" | "/wbs/subscribed" | "/wbs/unsubscribed" | "/wbs/list/end" | "/wbs/list/changed" => true,
        "/wbs/version" | "/wbs/control" => !message.arguments.is_empty(),
        "/wbs/list" => message.arguments.len() > 1,
        "/wbs/info" => message.arguments.len() > 1,
        _ => false,
    }
}

/// A pattern or address with its leading '/' (one sent without it gets it).
fn rooted(text: String) -> String {
    if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    }
}

fn service(peer: &Peer, message: &Message) -> Done {
    let one = |reply: Message, did: &str| Done { replies: vec![reply], did: did.into() };
    if is_answer(message) {
        return Done { replies: Vec::new(), did: "an answer: not answered".into() };
    }
    match message.address.as_str() {
        "/wbs/ping" => one(Message::new("/wbs/pong", message.arguments.clone()), "pong"),
        "/wbs/version" => {
            let version = vec![Argument::String(PROTOCOL.into()), Argument::String(env!("CARGO_PKG_VERSION").into())];
            one(Message::new("/wbs/version", version), "version")
        }
        "/wbs/control" => one(Message::new("/wbs/control", vec![if crate::control() { Argument::True } else { Argument::False }]), "control"),
        "/wbs/list" => match text_argument(message, 0) {
            None => one(Message::new("/wbs/list", modules().into_iter().map(Argument::String).collect()), "modules"),
            Some(pattern) => {
                let pattern = rooted(pattern);
                let all: Vec<String> = matching(&pattern).iter().map(|entry| address(&entry.param)).collect();
                let mut replies: Vec<Message> =
                    all.chunks(LIST_CHUNK).map(|chunk| Message::new("/wbs/list", chunk.iter().cloned().map(Argument::String).collect())).collect();
                replies.push(Message::new("/wbs/list/end", vec![Argument::Int(all.len() as i32)]));
                Done { replies, did: format!("listed {}", all.len()) }
            }
        },
        "/wbs/info" => {
            let Some(asked) = text_argument(message, 0) else { return one(error_message(&message.address, "/wbs/info <address>"), "refused") };
            let asked = rooted(asked);
            let Some(entry) = asked.strip_prefix('/').and_then(params::find_served) else {
                return one(error_message(&asked, "no such address"), "no such address");
            };
            let parameter = &entry.param;
            let mut arguments = vec![
                Argument::String(asked.clone()),
                Argument::String(parameter.label.clone()),
                Argument::String(parameter.kind.name().into()),
                Argument::String(access(parameter).into()),
                Argument::String(tag(parameter).to_string()),
            ];
            match &parameter.kind {
                Kind::Number { min: minimum, max: maximum, unit, .. } => {
                    arguments.extend([Argument::Float(*minimum as f32), Argument::Float(*maximum as f32), Argument::String(unit.to_string())])
                }
                Kind::Enum(options) => arguments.extend(options.iter().cloned().map(Argument::String)),
                _ => {}
            }
            one(Message::new("/wbs/info", arguments), "info")
        }
        "/wbs/subscribe" => {
            let pattern = text_argument(message, 0).map(rooted).unwrap_or_else(|| "//*".into());
            let port = message.arguments.iter().find_map(|argument| match argument {
                Argument::Int(port) if (1..=65535).contains(port) => Some(*port as u16),
                _ => None,
            });
            match crate::subs::add(peer, &pattern, port) {
                Ok(seconds) => one(Message::new("/wbs/subscribed", vec![Argument::String(pattern), Argument::Int(seconds as i32)]), "subscribed"),
                Err(why) => one(error_message(&message.address, why), "refused"),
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

// ── OSCQuery (the tree as JSON over HTTP (HyperText Transfer Protocol), on the TCP port) ───────────────────────────

/// The OSCQuery node of one parameter.
fn method_node(entry: &Entry) -> Value {
    let parameter = &entry.param;
    let mut node = serde_json::Map::new();
    node.insert("FULL_PATH".into(), json!(address(parameter)));
    node.insert("DESCRIPTION".into(), json!(parameter.label));
    let access_number = match access(parameter) {
        "r" => 1,
        "w" | "fire" => 2,
        "rw" => 3,
        _ => 0,
    };
    node.insert("ACCESS".into(), json!(access_number));
    let type_tag = tag(parameter);
    node.insert("TYPE".into(), json!(type_tag.to_string()));
    match &parameter.kind {
        Kind::Number { min: minimum, max: maximum, unit, .. } => {
            node.insert("RANGE".into(), json!([{"MIN": minimum, "MAX": maximum}]));
            if !unit.is_empty() {
                node.insert("UNIT".into(), json!([unit]));
            }
        }
        Kind::Enum(options) => {
            node.insert("RANGE".into(), json!([{"VALS": options}]));
        }
        Kind::Bool => {
            node.insert("RANGE".into(), json!([{"MIN": 0, "MAX": 1}]));
        }
        _ => {}
    }
    if type_tag != 'I' && parameter.get.is_some() {
        node.insert("VALUE".into(), json!([osc::argument_json(&value_argument(parameter, &entry.value))]));
    }
    Value::Object(node)
}

/// The OSCQuery answer for `path` (and an attribute query, "VALUE", "RANGE" …): (status, JSON).
pub fn oscquery(path: &str, attribute: &str) -> (u16, Value) {
    let path = if path.len() > 1 { path.trim_end_matches('/') } else { path };
    if attribute == "HOST_INFO" {
        return (200, host_information());
    }
    params::want();
    if let Some(entry) = path.strip_prefix('/').filter(|rest| !rest.is_empty()).and_then(params::find_served) {
        let node = method_node(&entry);
        return if attribute.is_empty() {
            (200, node)
        } else {
            node.get(attribute).map(|value| (200, json!({attribute: value}))).unwrap_or((204, Value::Null))
        };
    }
    // a container: every parameter under it, as a tree
    let prefix = if path == "/" { "/".to_string() } else { format!("{path}/") };
    let mut root = json!({"FULL_PATH": path, "ACCESS": 0, "CONTENTS": {}});
    let mut any = false;
    for entry in params::served() {
        let parameter_address = address(&entry.param);
        let Some(rest) = parameter_address.strip_prefix(&prefix) else { continue };
        any = true;
        let mut node = &mut root;
        let mut full = path.trim_end_matches('/').to_string();
        let parts: Vec<&str> = rest.split('/').collect();
        for (part_index, part) in parts.iter().enumerate() {
            full = format!("{full}/{part}");
            let contents = node["CONTENTS"].as_object_mut().expect("a container has CONTENTS");
            if part_index + 1 == parts.len() {
                match contents.get_mut(*part).and_then(Value::as_object_mut) {
                    // a container there already (a parameter and a container at one address): both, in one node
                    Some(have) => {
                        if let Value::Object(method) = method_node(&entry) {
                            have.extend(method);
                        }
                    }
                    None => {
                        contents.insert(part.to_string(), method_node(&entry));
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
    if !attribute.is_empty() {
        return root.get(attribute).map(|value| (200, json!({attribute: value}))).unwrap_or((204, Value::Null));
    }
    (200, root)
}

/// OSCQuery's HOST_INFO: the name, the OSC port and transports, the attributes this server gives.
pub fn host_information() -> Value {
    let port = crate::serving().map(|served| served.0).unwrap_or_else(crate::port);
    json!({
        "NAME": format!("WBS OSC {}", crate::host_name()),
        "OSC_PORT": port,
        "OSC_TRANSPORT": "UDP",
        "EXTENSIONS": {"ACCESS": true, "VALUE": true, "RANGE": true, "DESCRIPTION": true, "TYPE": true, "UNIT": true,
                       "FULL_PATH": true, "CONTENTS": true, "LISTEN": false, "PATH_CHANGED": false, "TAGS": false, "CRITICAL": false,
                       "CLIPMODE": false, "OVERLOADS": false, "EXTENDED_TYPE": false, "HTML": false, "ECHO": false}
    })
}

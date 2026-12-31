// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! OSC (Open Sound Control) as one more protocol of the Tap's tree (the XTM's (Ward-Beck XTM console's) CONTROL → OSC;
//! user, 2026-12-17: "a module that wraps this sdk https://github.com/CNMAT/OpenSoundControl.org.git into a control
//! like midi and ember and all the others. I would like OSC to be just another protocol of the tree").
//!
//! The tree is the one that NMOS (Networked Media Open Specifications) IS-12, Ember+, SMPTE (Society of Motion Picture
//! and Television Engineers) ST 2138, SNMP (Simple Network Management Protocol) and RPC (Remote Procedure Call) serve:
//! the parameter registry (`wbs_plugin::params`), every module's controls. Here each parameter is an OSC method at "/" plus
//! its path, read by a message with no argument, set by one with an argument, its changes sent to subscribers
//! (tree.rs, subs.rs).
//!
//! - osc.rs: the wire (OSC 1.0 and 1.1: every type tag, bundles, time tags, SLIP, address patterns with `//`).
//! - tree.rs: the address space and the /wbs service methods; OSCQuery's JSON (JavaScript Object Notation) of the tree.
//! - server.rs: UDP (User Datagram Protocol) and TCP (Transmission Control Protocol) (SLIP or size-framed, and OSCQuery
//!   on HTTP (HyperText Transfer Protocol)) on :9017 (WBS_OSC_PORT; IS-07 :9013, IS-12 :9014, ST 2138 :9015, RPC
//!   :9016); bundles kept for their time.
//! - subs.rs: the subscribers and the thread that sends them the changes.
//!
//! Writes only while CONTROL is on (on by default; a saved choice in osc.json beside the log wins). Served on every interface, and
//! announced on Bonjour as `_osc._udp` and `_oscjson._tcp`, while the install profile announces; else on this machine
//! only (127.0.0.1). WBS_OSC_LIVE=1 serves every interface anyway.
//!
//!   GET  /api/osc            {port, serving, local_only, control, protocol, addresses, modules, packets, bad, limited,
//!                             waiting, tcp, subscribers, events, announced}
//!   GET  /api/osc/monitor?since=n   {rows: [{`n`, `t`, `dir` in|out, peer, `addr`, `args`, did}], next, paused}
//!   POST /api/osc            {"control": `bool`} | {"drop": subscriber index}
//!                            | {"message": {"address", "args": [..]}}: as if sent by a client (the XTM's TRY)
//!                            | {"send": {"host", "port", "address", "args": [..]}}: sent from the Tap's OSC port to a device
//!   POST /api/osc/monitor    {"pause": `bool`} | {"clear": true}

pub mod osc;
mod plugin;
pub mod server;
pub mod subs;
pub mod tree;
pub use plugin::plug;

use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tree::Peer;
use wbs_common::bind::Binding;
use wbs_common::now_seconds;

/// The monitor keeps this many rows, and none older than five minutes (the analysers' rule).
const ROWS: usize = 2000;
const ROW_AGE: f64 = 300.0;
const EVENTS: usize = 40;
/// The Bonjour services.
pub const SERVICE_UDP: &str = "_osc._udp.local.";
pub const SERVICE_JSON: &str = "_oscjson._tcp.local.";

pub(crate) fn lock<Guarded>(mutex: &Mutex<Guarded>) -> MutexGuard<'_, Guarded> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The port number (UDP and TCP): WBS_OSC_PORT, else 9017.
pub fn port() -> u16 {
    std::env::var("WBS_OSC_PORT").ok().and_then(|text| text.trim().parse().ok()).unwrap_or(9017)
}

/// Serve this machine only: the install profile announces nothing, or a dry run (WBS_OSC_LIVE=1: every interface).
pub fn quiet() -> bool {
    !wbs_common::profile::announce_with(Some("WBS_OSC_LIVE"))
}

/// This machine's name, for OSCQuery and Bonjour.
pub fn host_name() -> String {
    wbs_sdp::host_name()
}

struct State {
    control: bool,
    paused: bool,
    rows: VecDeque<Value>,
    sequence: u64,
    events: VecDeque<(f64, String)>,
    messages_in: u64,
    messages_out: u64,
}

fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_OSC_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("osc.json"))
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    lock(STATE.get_or_init(|| {
        let saved: Value = std::fs::read_to_string(save_path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
        Mutex::new(State {
            control: saved["control"].as_bool().unwrap_or(true),
            paused: false,
            rows: VecDeque::new(),
            sequence: 0,
            events: VecDeque::new(),
            messages_in: 0,
            messages_out: 0,
        })
    }))
}

/// CONTROL: sets and fires work only while it is on.
pub fn control() -> bool {
    state().control
}

/// Turns CONTROL on or off, and keeps it in osc.json.
pub fn set_control(on: bool) {
    let mut current = state();
    if current.control == on {
        return;
    }
    current.control = on;
    drop(current);
    if let Err(write_error) = std::fs::write(save_path(), serde_json::to_string_pretty(&json!({"control": on})).unwrap_or_default()) {
        wbs_log::warn("OSC", &format!("save {}: {write_error}", save_path().display()));
    }
    event(format!("CONTROL {}", if on { "on: clients may set" } else { "off: read only" }));
}

pub(crate) fn event(message: String) {
    wbs_log::information("OSC", &message);
    let mut current = state();
    current.events.push_back((now_seconds(), message));
    while current.events.len() > EVENTS {
        current.events.pop_front();
    }
}

/// The longest text of one field of the monitor, in characters.
const LONGEST_FIELD: usize = 400;

/// Gives a text for the monitor, cut at LONGEST_FIELD. Why: the monitor keeps 2000 rows, and one packet can hold 65
/// kilobytes of text.
pub(crate) fn clip(text: &str) -> String {
    text.char_indices().nth(LONGEST_FIELD).map_or_else(|| text.to_string(), |(end, _)| format!("{}…", &text[..end]))
}

fn row(current: &mut State, direction: &str, peer: &Peer, address: &str, arguments: &str, did: &str) {
    let now = now_seconds();
    current.sequence += 1;
    if current.paused {
        return;
    }
    current.rows.push_back(json!({"n": current.sequence, "t": now, "dir": direction, "peer": peer.text(), "addr": clip(address), "args": clip(arguments), "did": clip(did)}));
    while current.rows.len() > ROWS || current.rows.front().is_some_and(|oldest| now - oldest["t"].as_f64().unwrap_or(now) > ROW_AGE) {
        current.rows.pop_front();
    }
}

/// A message in, for the monitor.
pub(crate) fn log_in(peer: &Peer, address: &str, arguments: &str, did: &str) {
    let mut current = state();
    current.messages_in += 1;
    row(&mut current, "in", peer, address, arguments, did);
}

/// Messages out (`message_count` of them, the first shown), for the monitor.
pub(crate) fn log_out(peer: &Peer, first: &osc::Message, message_count: u64) {
    let mut current = state();
    current.messages_out += message_count;
    let more = if message_count > 1 { format!("and {} more", message_count - 1) } else { String::new() };
    row(&mut current, "out", peer, &first.address, &osc::arguments_text(&first.arguments), &more);
}

/// The port, bound at the start or tried again each 30 seconds while taken (Tap #74).
static SERVING: OnceLock<Arc<Binding>> = OnceLock::new();

/// (port, this machine only) while served.
pub fn serving() -> Option<(u16, bool)> {
    SERVING.get().and_then(|binding| binding.served())
}

/// True while the port is taken by another program (the face says PORT TAKEN).
pub fn port_taken() -> bool {
    SERVING.get().is_some_and(|binding| binding.port_taken())
}

static ANNOUNCED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Binds UDP and TCP on the port and serves each on a thread. The plugin calls it once, when the Tap starts. A port
/// taken now is tried again each 30 seconds (Tap #74).
pub fn start() {
    // every interface only where the profile's firewall opens :9017 (linux/tap-ports.tsv, Tap #83)
    let _ = SERVING.set(listen(port(), !wbs_common::profile::lan("osc", Some("WBS_OSC_LIVE")), wbs_common::bind::RETRY));
}

/// Binds UDP and TCP on `port_number` (both, or neither: a half-bound port is tried again), each `every` until free,
/// and serves them. Why: start() and the test of a taken port.
pub(crate) fn listen(port_number: u16, local: bool, every: std::time::Duration) -> Arc<Binding> {
    let interface = if local { "127.0.0.1" } else { "0.0.0.0" };
    let bind = move || -> std::io::Result<_> {
        Ok((std::net::UdpSocket::bind((interface, port_number))?, std::net::TcpListener::bind((interface, port_number))?))
    };
    wbs_common::bind::keep_bound_every(every, "OSC", "OSC", port_number, local, bind, move |(udp_socket, tcp_listener)| {
        std::thread::Builder::new().name("osc-udp".into()).spawn(move || server::serve_udp(udp_socket)).ok();
        std::thread::Builder::new().name("osc-tcp".into()).spawn(move || server::serve_tcp(tcp_listener)).ok();
        wbs_log::information("OSC", &format!("OSC on UDP and TCP {}:{port_number}", if local { "127.0.0.1" } else { "every interface" }));
        if !local {
            announce(port_number);
        }
    })
}

/// Announces the server on Bonjour: `_osc._udp` (OSC) and `_oscjson._tcp` (OSCQuery).
fn announce(port_number: u16) {
    let daemon = match wbs_net::service_daemon() {
        Ok(daemon) => daemon,
        Err(daemon_error) => return wbs_log::warn("OSC", &format!("Bonjour off: {daemon_error}")),
    };
    let name = format!("WBS OSC {}", host_name());
    let mut announced = lock(&ANNOUNCED);
    for service in [SERVICE_UDP, SERVICE_JSON] {
        let properties = [("txtvers", "1"), ("tree", "WBS")];
        if let Ok(information) = mdns_sd::ServiceInfo::new(service, &name, &wbs_sdp::mdns_host(), wbs_net::host_ip_version_4().to_string(), port_number, &properties[..]) {
            let full = information.get_fullname().to_string();
            if daemon.register(information).is_ok() {
                announced.push(full);
            }
        }
    }
    // the daemon lives as long as the Tap: it answers the queries
    std::mem::forget(daemon);
}

/// Its device for GET /api/plugins: the server. Counters only.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let (control, messages_in, messages_out) = {
        let current = state();
        (current.control, current.messages_in, current.messages_out)
    };
    vec![wbs_plugin::Device {
        id: "server".into(),
        label: "OSC SERVER".into(),
        kind: "osc-server".into(),
        on: serving().is_some(),
        endpoints: vec!["/api/osc#control".into(), "/api/osc/monitor".into()],
        extra: json!({"port": serving().map(|served| served.0).unwrap_or_else(port), "local_only": serving().map(|served| served.1), "port_taken": port_taken(),
                      "control": control, "in": messages_in, "out": messages_out, "subscribers": subs::count()}),
        ..Default::default()
    }]
}

/// The count of the addresses of the tree: the parameters that a control protocol serves, counted again only when the
/// registry grew. Why: the page polls the status, and the number must be the tree's (never with a protocol's own).
fn served_count() -> usize {
    static COUNTED: Mutex<(usize, usize)> = Mutex::new((usize::MAX, 0));
    let mut counted = COUNTED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let registry_count = wbs_plugin::params::count();
    if counted.0 != registry_count {
        *counted = (registry_count, wbs_plugin::params::served().len());
    }
    counted.1
}

/// GET /api/osc
pub fn status() -> Value {
    use std::sync::atomic::Ordering::Relaxed;
    let addresses = served_count();
    let current = state();
    json!({
        "port": serving().map(|served| served.0).unwrap_or_else(port),
        "serving": serving().is_some(),
        "port_taken": port_taken(),
        "local_only": serving().map(|served| served.1),
        "control": current.control,
        "protocol": tree::PROTOCOL,
        "addresses": addresses,
        "packets": server::PACKETS.load(Relaxed),
        "bad": server::BAD.load(Relaxed),
        "limited": server::LIMITED.load(Relaxed),
        "in": current.messages_in,
        "out": current.messages_out,
        "waiting": server::waiting(),
        "tcp": server::tcp_count(),
        "subscribers": subs::json(),
        "announced": *lock(&ANNOUNCED),
        "events": current.events.iter().rev().map(|(time, message)| json!({"t": time, "msg": message})).collect::<Vec<_>>(),
    })
}

/// GET /api/osc/monitor?since=n
pub fn monitor(query: &str) -> Value {
    let since: u64 = query.split('&').find_map(|pair| pair.strip_prefix("since=")).and_then(|text| text.parse().ok()).unwrap_or(0);
    let current = state();
    let rows: Vec<&Value> = current.rows.iter().filter(|row| row["n"].as_u64().unwrap_or(0) > since).collect();
    // the first look gets the last 200 only
    let rows: Vec<&Value> = if since == 0 { rows.iter().rev().take(200).rev().copied().collect() } else { rows };
    json!({"rows": rows, "next": current.sequence, "paused": current.paused, "now": now_seconds()})
}

/// POST /api/osc/monitor
pub fn post_monitor(request: &Map<String, Value>) -> Result<Value, String> {
    let mut current = state();
    if let Some(pause) = request.get("pause").and_then(Value::as_bool) {
        current.paused = pause;
    }
    if request.get("clear").and_then(Value::as_bool) == Some(true) {
        current.rows.clear();
    }
    let (next, paused) = (current.sequence, current.paused);
    Ok(json!({"next": next, "paused": paused, "rows": []}))
}

fn arguments_of(value: &Value) -> Vec<osc::Argument> {
    match value {
        Value::Array(items) => items.iter().map(osc::json_argument).collect(),
        Value::Null => vec![],
        value => vec![osc::json_argument(value)],
    }
}

/// A reply as the face shows it: its address, its arguments as JSON, and as text.
fn reply_json(reply: &osc::Message) -> Value {
    json!({"address": reply.address, "args": reply.arguments.iter().map(osc::argument_json).collect::<Vec<_>>(), "text": osc::arguments_text(&reply.arguments)})
}

/// POST /api/osc
pub fn post(request: &Map<String, Value>) -> Result<Value, String> {
    if let Some(on) = request.get("control").and_then(Value::as_bool) {
        set_control(on);
    }
    if let Some(subscriber_index) = request.get("drop").and_then(Value::as_u64) {
        if let Some(who) = subs::drop_at(subscriber_index as usize) {
            event(format!("{who} dropped from the XTM"));
        }
    }
    if let Some(message_request) = request.get("message") {
        let address = message_request["address"].as_str().ok_or("message.address: an OSC address")?;
        let message = osc::Message::new(address, arguments_of(&message_request["args"]));
        let done = tree::dispatch(&Peer::Xtm, &message);
        log_in(&Peer::Xtm, address, &osc::arguments_text(&message.arguments), &done.did);
        let replies: Vec<Value> = done.replies.iter().map(reply_json).collect();
        return Ok(json!({"did": done.did, "replies": replies}));
    }
    if let Some(send_request) = request.get("send") {
        let host = send_request["host"].as_str().ok_or("send.host: a device's address")?;
        let port_number = send_request["port"].as_u64().filter(|number| (1..=65535).contains(number)).ok_or("send.port: 1 … 65535")? as u16;
        let address = send_request["address"].as_str().filter(|address| address.starts_with('/')).ok_or("send.address: an OSC address (/…)")?;
        use std::net::ToSocketAddrs;
        let to = (host, port_number)
            .to_socket_addrs()
            .map_err(|resolve_error| format!("{host}: {resolve_error}"))?
            .next()
            .ok_or_else(|| format!("{host}: no address"))?;
        let message = osc::Message::new(address, arguments_of(&send_request["args"]));
        let (bytes_sent, back) = server::send_alone(to, &message)?;
        {
            let mut current = state();
            current.messages_out += 1;
            row(&mut current, "out", &Peer::Udp(to), address, &osc::arguments_text(&message.arguments), "sent from the XTM");
            for reply in &back {
                row(&mut current, "in", &Peer::Udp(to), &reply.address, &osc::arguments_text(&reply.arguments), "its answer: shown only");
            }
        }
        let replies: Vec<Value> = back.iter().map(reply_json).collect();
        return Ok(json!({"sent": bytes_sent, "to": to.to_string(), "replies": replies}));
    }
    Ok(status())
}

#[cfg(test)]
mod tests;

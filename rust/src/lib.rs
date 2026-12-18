// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! OSC: Open Sound Control as one more protocol of the Tap's tree (the XTM's CONTROL → OSC; user, 2026-12-17: "a
//! module that wraps this sdk https://github.com/CNMAT/OpenSoundControl.org.git into a control like midi and ember and
//! all the others. I would like OSC to be just another protocol of the tree").
//!
//! The tree is the one that NMOS IS-12, Ember+, SMPTE ST 2138, SNMP and RPC serve: the parameter registry
//! (wbs_plugin::params), every module's controls. Here each parameter is an OSC method at "/" + its path, read by a
//! message with no argument, set by one with an argument, its changes sent to subscribers (tree.rs, subs.rs).
//!
//! - osc.rs: the wire (OSC 1.0 and 1.1: every type tag, bundles, time tags, SLIP, address patterns with `//`).
//! - tree.rs: the address space and the /wbs service methods; OSCQuery's JSON of the tree.
//! - server.rs: UDP and TCP (SLIP or size-framed, and OSCQuery on HTTP) on :9017 (WBS_OSC_PORT; IS-07 :9013, IS-12
//!   :9014, ST 2138 :9015, RPC :9016); bundles kept for their time.
//! - subs.rs: the subscribers and the thread that sends them the changes.
//!
//! Writes only while CONTROL is on (off by default, kept in osc.json beside the log). Served on every interface, and
//! announced on Bonjour as `_osc._udp` and `_oscjson._tcp`, while the install profile announces; else on this machine
//! only (127.0.0.1). WBS_OSC_LIVE=1 serves every interface anyway.
//!
//!   GET  /api/osc            {port, serving, local_only, control, protocol, addresses, modules, packets, bad, limited,
//!                             waiting, tcp, subscribers, events, announced}
//!   GET  /api/osc/monitor?since=n   {rows: [{n, t, dir in|out, peer, addr, args, did}], next, paused}
//!   POST /api/osc            {"control": bool} | {"drop": subscriber index}
//!                            | {"message": {"address", "args": [..]}}: as if sent by a client (the XTM's TRY)
//!                            | {"send": {"host", "port", "address", "args": [..]}}: sent from the Tap's OSC port to a device
//!   POST /api/osc/monitor    {"pause": bool} | {"clear": true}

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
use wbs_common::now_f64;

/// The monitor keeps this many rows, and none older than five minutes (the analysers' rule).
const ROWS: usize = 2000;
const ROW_AGE: f64 = 300.0;
const EVENTS: usize = 40;
/// The Bonjour services.
pub const SERVICE_UDP: &str = "_osc._udp.local.";
pub const SERVICE_JSON: &str = "_oscjson._tcp.local.";

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The port number (UDP and TCP): WBS_OSC_PORT, else 9017.
pub fn port() -> u16 {
    std::env::var("WBS_OSC_PORT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(9017)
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
    seq: u64,
    events: VecDeque<(f64, String)>,
    msgs_in: u64,
    msgs_out: u64,
}

fn save_path() -> std::path::PathBuf {
    std::env::var("WBS_OSC_FILE").map(Into::into).unwrap_or_else(|_| wbs_log::log_path().with_file_name("osc.json"))
}

fn state() -> MutexGuard<'static, State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    lock(S.get_or_init(|| {
        let v: Value = std::fs::read_to_string(save_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        Mutex::new(State { control: v["control"].as_bool().unwrap_or(false), paused: false, rows: VecDeque::new(), seq: 0, events: VecDeque::new(), msgs_in: 0, msgs_out: 0 })
    }))
}

/// CONTROL: sets and fires work only while it is on.
pub fn control() -> bool {
    state().control
}

/// Turns CONTROL on or off, and keeps it in osc.json.
pub fn set_control(on: bool) {
    let mut st = state();
    if st.control == on {
        return;
    }
    st.control = on;
    drop(st);
    if let Err(e) = std::fs::write(save_path(), serde_json::to_string_pretty(&json!({"control": on})).unwrap_or_default()) {
        wbs_log::warn("OSC", &format!("save {}: {e}", save_path().display()));
    }
    event(format!("CONTROL {}", if on { "on: clients may set" } else { "off: read only" }));
}

pub(crate) fn event(msg: String) {
    wbs_log::info("OSC", &msg);
    let mut st = state();
    st.events.push_back((now_f64(), msg));
    while st.events.len() > EVENTS {
        st.events.pop_front();
    }
}

fn row(st: &mut State, dir: &str, peer: &Peer, addr: &str, args: &str, did: &str) {
    let now = now_f64();
    st.seq += 1;
    if st.paused {
        return;
    }
    st.rows.push_back(json!({"n": st.seq, "t": now, "dir": dir, "peer": peer.text(), "addr": addr, "args": args, "did": did}));
    while st.rows.len() > ROWS || st.rows.front().is_some_and(|r| now - r["t"].as_f64().unwrap_or(now) > ROW_AGE) {
        st.rows.pop_front();
    }
}

/// A message in, for the monitor.
pub(crate) fn log_in(peer: &Peer, addr: &str, args: &str, did: &str) {
    let mut st = state();
    st.msgs_in += 1;
    row(&mut st, "in", peer, addr, args, did);
}

/// Messages out (`n` of them, the first shown), for the monitor.
pub(crate) fn log_out(peer: &Peer, first: &osc::Message, n: u64) {
    let mut st = state();
    st.msgs_out += n;
    let more = if n > 1 { format!("and {} more", n - 1) } else { String::new() };
    row(&mut st, "out", peer, &first.addr, &osc::args_text(&first.args), &more);
}

/// The port, bound at the start or tried again each 30 s while taken (Tap #74).
static SERVING: OnceLock<Arc<Binding>> = OnceLock::new();

/// (port, this machine only) while served.
pub fn serving() -> Option<(u16, bool)> {
    SERVING.get().and_then(|b| b.served())
}

/// True while the port is taken by another program (the face says PORT TAKEN).
pub fn port_taken() -> bool {
    SERVING.get().is_some_and(|b| b.port_taken())
}

static ANNOUNCED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Binds UDP and TCP on the port and serves each on a thread. The plugin calls it once, when the Tap starts. A port
/// taken now is tried again each 30 s (Tap #74).
pub fn start() {
    // every interface only where the profile's firewall opens :9017 (linux/tap-ports.tsv, Tap #83)
    let _ = SERVING.set(listen(port(), !wbs_common::profile::lan("osc", Some("WBS_OSC_LIVE")), wbs_common::bind::RETRY));
}

/// Binds UDP and TCP on `p` (both, or neither: a half-bound port is tried again), each `every` until free, and serves
/// them. Why: start() and the test of a taken port.
pub(crate) fn listen(p: u16, local: bool, every: std::time::Duration) -> Arc<Binding> {
    let ip = if local { "127.0.0.1" } else { "0.0.0.0" };
    let bind = move || -> std::io::Result<_> { Ok((std::net::UdpSocket::bind((ip, p))?, std::net::TcpListener::bind((ip, p))?)) };
    wbs_common::bind::keep_bound_every(every, "OSC", "OSC", p, local, bind, move |(u, t)| {
        std::thread::Builder::new().name("osc-udp".into()).spawn(move || server::serve_udp(u)).ok();
        std::thread::Builder::new().name("osc-tcp".into()).spawn(move || server::serve_tcp(t)).ok();
        wbs_log::info("OSC", &format!("OSC on UDP and TCP {}:{p}", if local { "127.0.0.1" } else { "every interface" }));
        if !local {
            announce(p);
        }
    })
}

/// Announces the server on Bonjour: `_osc._udp` (OSC) and `_oscjson._tcp` (OSCQuery).
fn announce(p: u16) {
    let d = match mdns_sd::ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => return wbs_log::warn("OSC", &format!("Bonjour off: {e}")),
    };
    let name = format!("WBS OSC {}", host_name());
    let mut a = lock(&ANNOUNCED);
    for svc in [SERVICE_UDP, SERVICE_JSON] {
        let props = [("txtvers", "1"), ("tree", "WBS")];
        if let Ok(info) = mdns_sd::ServiceInfo::new(svc, &name, &wbs_sdp::mdns_host(), wbs_net::host_v4().to_string(), p, &props[..]) {
            let full = info.get_fullname().to_string();
            if d.register(info).is_ok() {
                a.push(full);
            }
        }
    }
    // the daemon lives as long as the Tap: it answers the queries
    std::mem::forget(d);
}

/// Its device for GET /api/plugins: the server. Counters only.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let (control, i, o) = {
        let st = state();
        (st.control, st.msgs_in, st.msgs_out)
    };
    vec![wbs_plugin::Device {
        id: "server".into(),
        label: "OSC SERVER".into(),
        kind: "osc-server".into(),
        on: serving().is_some(),
        endpoints: vec!["/api/osc#control".into(), "/api/osc/monitor".into()],
        extra: json!({"port": serving().map(|s| s.0).unwrap_or_else(port), "local_only": serving().map(|s| s.1), "port_taken": port_taken(), "control": control,
                      "in": i, "out": o, "subscribers": subs::count()}),
        ..Default::default()
    }]
}

/// GET /api/osc
pub fn status() -> Value {
    use std::sync::atomic::Ordering::Relaxed;
    let addresses = wbs_plugin::params::count();
    let st = state();
    json!({
        "port": serving().map(|s| s.0).unwrap_or_else(port),
        "serving": serving().is_some(),
        "port_taken": port_taken(),
        "local_only": serving().map(|s| s.1),
        "control": st.control,
        "protocol": tree::PROTOCOL,
        "addresses": addresses,
        "packets": server::PACKETS.load(Relaxed),
        "bad": server::BAD.load(Relaxed),
        "limited": server::LIMITED.load(Relaxed),
        "in": st.msgs_in,
        "out": st.msgs_out,
        "waiting": server::waiting(),
        "tcp": server::tcp_count(),
        "subscribers": subs::json(),
        "announced": *lock(&ANNOUNCED),
        "events": st.events.iter().rev().map(|(t, m)| json!({"t": t, "msg": m})).collect::<Vec<_>>(),
    })
}

/// GET /api/osc/monitor?since=n
pub fn monitor(query: &str) -> Value {
    let since: u64 = query.split('&').find_map(|kv| kv.strip_prefix("since=")).and_then(|v| v.parse().ok()).unwrap_or(0);
    let st = state();
    let rows: Vec<&Value> = st.rows.iter().filter(|r| r["n"].as_u64().unwrap_or(0) > since).collect();
    // the first look gets the last 200 only
    let rows: Vec<&Value> = if since == 0 { rows.iter().rev().take(200).rev().copied().collect() } else { rows };
    json!({"rows": rows, "next": st.seq, "paused": st.paused, "now": now_f64()})
}

/// POST /api/osc/monitor
pub fn post_monitor(d: &Map<String, Value>) -> Result<Value, String> {
    let mut st = state();
    if let Some(p) = d.get("pause").and_then(Value::as_bool) {
        st.paused = p;
    }
    if d.get("clear").and_then(Value::as_bool) == Some(true) {
        st.rows.clear();
    }
    let (n, paused) = (st.seq, st.paused);
    Ok(json!({"next": n, "paused": paused, "rows": []}))
}

fn args_of(v: &Value) -> Vec<osc::Arg> {
    match v {
        Value::Array(a) => a.iter().map(osc::json_arg).collect(),
        Value::Null => vec![],
        v => vec![osc::json_arg(v)],
    }
}

/// POST /api/osc
pub fn post(d: &Map<String, Value>) -> Result<Value, String> {
    if let Some(on) = d.get("control").and_then(Value::as_bool) {
        set_control(on);
    }
    if let Some(i) = d.get("drop").and_then(Value::as_u64) {
        if let Some(who) = subs::drop_at(i as usize) {
            event(format!("{who} dropped from the XTM"));
        }
    }
    if let Some(m) = d.get("message") {
        let addr = m["address"].as_str().ok_or("message.address: an OSC address")?;
        let msg = osc::Message::new(addr, args_of(&m["args"]));
        let done = tree::dispatch(&Peer::Xtm, &msg);
        log_in(&Peer::Xtm, addr, &osc::args_text(&msg.args), &done.did);
        let replies: Vec<Value> = done.replies.iter().map(|r| json!({"address": r.addr, "args": r.args.iter().map(osc::arg_json).collect::<Vec<_>>(), "text": osc::args_text(&r.args)})).collect();
        return Ok(json!({"did": done.did, "replies": replies}));
    }
    if let Some(s) = d.get("send") {
        let host = s["host"].as_str().ok_or("send.host: a device's address")?;
        let p = s["port"].as_u64().filter(|p| (1..=65535).contains(p)).ok_or("send.port: 1 … 65535")? as u16;
        let addr = s["address"].as_str().filter(|a| a.starts_with('/')).ok_or("send.address: an OSC address (/…)")?;
        use std::net::ToSocketAddrs;
        let to = (host, p).to_socket_addrs().map_err(|e| format!("{host}: {e}"))?.next().ok_or_else(|| format!("{host}: no address"))?;
        let msg = osc::Message::new(addr, args_of(&s["args"]));
        let (n, back) = server::send_alone(to, &msg)?;
        {
            let mut st = state();
            st.msgs_out += 1;
            row(&mut st, "out", &Peer::Udp(to), addr, &osc::args_text(&msg.args), "sent from the XTM");
            for r in &back {
                row(&mut st, "in", &Peer::Udp(to), &r.addr, &osc::args_text(&r.args), "its answer: shown only");
            }
        }
        let replies: Vec<Value> = back.iter().map(|r| json!({"address": r.addr, "args": r.args.iter().map(osc::arg_json).collect::<Vec<_>>(), "text": osc::args_text(&r.args)})).collect();
        return Ok(json!({"sent": n, "to": to.to_string(), "replies": replies}));
    }
    Ok(status())
}

#[cfg(test)]
mod tests;

// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Subscriptions: a sender that sent /wbs/subscribe gets every change of the parameters that its pattern matches, as
//! the same messages that a read answers (the address, the value). A control surface's faders and keys follow the
//! console that way.
//!
//! - UDP: sent to the sender's address (or another port of the same address), for LEASE; /wbs/subscribe again renews
//!   it (as a mixing desk's "remote" keep-alive). Never another address: a subscriber speaks for itself only.
//! - TCP: on that connection, while it is open.
//!
//! One thread reads the registry's changes every TICK while anyone is subscribed (params::since), and sends them in
//! bundles (at once) of up to BUNDLE bytes. At most MAX subscribers.

use crate::osc::{self, Bundle, Message, Packet};
use crate::tree::{self, Peer};
use crate::{lock, server};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::params;

/// How long a UDP subscription lasts without a renewal (s).
pub const LEASE: u64 = 60;
/// Most subscribers. Why: each is sent every change.
pub const MAX: usize = 16;
const TICK: Duration = Duration::from_millis(50);
/// Most bytes in one bundle of changes. Why: one datagram stays under a usual MTU.
const BUNDLE: usize = 1200;

/// One subscriber.
pub struct Sub {
    pub peer: Peer,
    /// where the changes go (UDP)
    pub to: Option<std::net::SocketAddr>,
    pub pattern: String,
    pub until: Option<Instant>,
    pub sent: u64,
    pub since: Instant,
}

fn list() -> &'static Mutex<Vec<Sub>> {
    static L: OnceLock<Mutex<Vec<Sub>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

/// Adds (or renews) the subscription of `peer`: its lease in seconds (0: while connected).
pub fn add(peer: &Peer, pattern: &str, port: Option<u16>) -> Result<u64, String> {
    if !pattern.starts_with('/') {
        return Err("a pattern starts with /".into());
    }
    let to = match peer {
        Peer::Udp(a) => Some(std::net::SocketAddr::new(a.ip(), port.unwrap_or(a.port()))),
        Peer::Tcp(..) => None,
        Peer::Xtm => return Err("the XTM does not subscribe".into()),
    };
    let lease = if to.is_some() { LEASE } else { 0 };
    let until = to.map(|_| Instant::now() + Duration::from_secs(LEASE));
    let mut l = lock(list());
    if let Some(s) = l.iter_mut().find(|s| s.peer == *peer || (s.to.is_some() && s.to == to)) {
        s.pattern = pattern.to_string();
        s.until = until;
        s.to = to;
        s.peer = peer.clone();
        return Ok(lease);
    }
    if l.len() >= MAX {
        return Err(format!("{MAX} subscribers already: /wbs/unsubscribe one first"));
    }
    l.push(Sub { peer: peer.clone(), to, pattern: pattern.to_string(), until, sent: 0, since: Instant::now() });
    drop(l);
    crate::event(format!("{} subscribed to {pattern}", peer.text()));
    start_pump();
    Ok(lease)
}

/// Ends the subscription of `peer` (a UDP one: also by its address).
pub fn remove(peer: &Peer) -> bool {
    let mut l = lock(list());
    let n = l.len();
    l.retain(|s| s.peer != *peer);
    let gone = l.len() != n;
    drop(l);
    if gone {
        crate::event(format!("{} unsubscribed", peer.text()));
    }
    gone
}

/// Drops subscriber number `i` (the face's DROP).
pub fn drop_at(i: usize) -> Option<String> {
    let mut l = lock(list());
    (i < l.len()).then(|| l.remove(i).peer.text())
}

/// Ends every subscription of TCP connection `id` (it closed).
pub fn closed(id: u64) {
    lock(list()).retain(|s| !matches!(s.peer, Peer::Tcp(c, _) if c == id));
}

/// How many are subscribed.
pub fn count() -> usize {
    lock(list()).len()
}

/// The subscribers for GET /api/osc.
pub fn json() -> serde_json::Value {
    let now = Instant::now();
    serde_json::Value::Array(
        lock(list())
            .iter()
            .map(|s| {
                serde_json::json!({
                    "peer": s.peer.text(),
                    "to": s.to.map(|t| t.to_string()),
                    "pattern": s.pattern,
                    "sent": s.sent,
                    "for_s": now.duration_since(s.since).as_secs(),
                    "left_s": s.until.map(|u| u.saturating_duration_since(now).as_secs()),
                })
            })
            .collect(),
    )
}

/// Starts the thread on the first subscription. The revision it starts from is taken here, in the subscriber's
/// thread, before /wbs/subscribed is answered. Why: taken in the new thread, it could come after a change that the
/// subscriber made or waited for once it heard /wbs/subscribed, and that change was never sent (flaky
/// a_subscriber_follows_the_changes, 1 run in 5; 5 in 5 with the thread's start held back 30 ms).
fn start_pump() {
    static ON: OnceLock<()> = OnceLock::new();
    ON.get_or_init(|| {
        let rev = params::since(u64::MAX).0;
        std::thread::Builder::new().name("osc-subs".into()).spawn(move || pump(rev)).ok();
    });
}

/// Packs messages into bundles of at most BUNDLE bytes each (a message bigger than that goes alone).
pub fn bundles(msgs: Vec<Message>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut cur: Vec<Packet> = Vec::new();
    let mut size = 16;
    for m in msgs {
        let n = m.encode().len() + 4;
        if !cur.is_empty() && size + n > BUNDLE {
            out.push(Packet::Bundle(Bundle { time: osc::IMMEDIATELY, content: std::mem::take(&mut cur) }).encode());
            size = 16;
        }
        size += n;
        cur.push(Packet::Message(m));
    }
    if cur.len() == 1 {
        out.push(cur.pop().map(|p| p.encode()).unwrap_or_default());
    } else if !cur.is_empty() {
        out.push(Packet::Bundle(Bundle { time: osc::IMMEDIATELY, content: cur }).encode());
    }
    out
}

fn pump(mut rev: u64) {
    loop {
        std::thread::sleep(TICK);
        {
            let now = Instant::now();
            let mut l = lock(list());
            let before = l.len();
            l.retain(|s| s.until.is_none_or(|u| u > now));
            if l.len() != before {
                drop(l);
                crate::event(format!("{} subscription(s) ran out (no /wbs/subscribe within {LEASE} s)", before - count()));
            }
        }
        // The revision is taken BEFORE the count: a subscriber added after the count, whose first change came before
        // this line, would else be skipped (the subscriber never heard it; Tap release gate 26.12.19).
        let idle_rev = params::since(u64::MAX).0;
        if count() == 0 {
            rev = idle_rev;
            continue;
        }
        params::want();
        let (now_rev, changed) = params::since(rev);
        rev = now_rev;
        if changed.is_empty() {
            continue;
        }
        let msgs: Vec<(String, Message)> = changed
            .iter()
            .filter(|e| e.param.get.is_some())
            .map(|e| {
                let a = tree::address(&e.param);
                (a.clone(), Message::new(a, vec![tree::value_arg(&e.param, &e.value)]))
            })
            .collect();
        let subs: Vec<(Peer, Option<std::net::SocketAddr>, String)> = lock(list()).iter().map(|s| (s.peer.clone(), s.to, s.pattern.clone())).collect();
        for (peer, to, pattern) in subs {
            let mine: Vec<Message> = msgs.iter().filter(|(a, _)| osc::matches(&pattern, a)).map(|(_, m)| m.clone()).collect();
            if mine.is_empty() {
                continue;
            }
            let n = mine.len() as u64;
            let first = mine[0].clone();
            for b in bundles(mine) {
                server::send(&peer, to, &b);
            }
            crate::log_out(&peer, &first, n);
            if let Some(s) = lock(list()).iter_mut().find(|s| s.peer == peer) {
                s.sent += n;
            }
        }
    }
}

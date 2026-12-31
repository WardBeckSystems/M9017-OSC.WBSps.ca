// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Subscriptions: a sender that sent /wbs/subscribe gets every change of the parameters that its pattern matches, as
//! the same messages that a read answers (the address, the value). A control surface's faders and keys follow the
//! console that way.
//!
//! - UDP (User Datagram Protocol): sent to the sender's address (or another port of the same address), for LEASE; /wbs/subscribe again renews
//!   it (as a mixing desk's "remote" keep-alive). Never another address: a subscriber speaks for itself only.
//! - TCP (Transmission Control Protocol): on that connection, while it is open.
//!
//! One thread reads the registry's changes every TICK while anyone is subscribed (`params::since`), and sends them in
//! bundles (at once) of up to BUNDLE bytes. At most MAXIMUM subscribers.

use crate::osc::{self, Bundle, Message, Packet};
use crate::tree::{self, Peer};
use crate::{lock, server};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::params;

/// How long a UDP subscription lasts without a renewal (seconds).
pub const LEASE: u64 = 60;
/// Most subscribers. Why: each is sent every change.
pub const MAXIMUM: usize = 16;
const TICK: Duration = Duration::from_millis(50);
/// Most bytes in one bundle of changes. Why: one datagram stays under a usual MTU (Maximum Transmission Unit).
const BUNDLE: usize = 1200;

/// One subscriber.
pub struct Subscriber {
    pub peer: Peer,
    /// where the changes go (UDP)
    pub to: Option<std::net::SocketAddr>,
    pub pattern: String,
    pub until: Option<Instant>,
    pub sent: u64,
    pub since: Instant,
}

fn list() -> &'static Mutex<Vec<Subscriber>> {
    static LIST: OnceLock<Mutex<Vec<Subscriber>>> = OnceLock::new();
    LIST.get_or_init(Default::default)
}

/// Adds (or renews) the subscription of `peer`: its lease in seconds (0: while connected).
pub fn add(peer: &Peer, pattern: &str, port: Option<u16>) -> Result<u64, String> {
    if !pattern.starts_with('/') {
        return Err("a pattern starts with /".into());
    }
    let to = match peer {
        Peer::Udp(sender) => Some(std::net::SocketAddr::new(sender.ip(), port.unwrap_or(sender.port()))),
        Peer::Tcp(..) => None,
        Peer::Xtm => return Err("the XTM does not subscribe".into()),
    };
    let lease = if to.is_some() { LEASE } else { 0 };
    let until = to.map(|_| Instant::now() + Duration::from_secs(LEASE));
    let mut subscribers = lock(list());
    if let Some(subscriber) = subscribers.iter_mut().find(|subscriber| subscriber.peer == *peer || (subscriber.to.is_some() && subscriber.to == to)) {
        subscriber.pattern = pattern.to_string();
        subscriber.until = until;
        subscriber.to = to;
        subscriber.peer = peer.clone();
        return Ok(lease);
    }
    if subscribers.len() >= MAXIMUM {
        return Err(format!("{MAXIMUM} subscribers already: /wbs/unsubscribe one first"));
    }
    subscribers.push(Subscriber { peer: peer.clone(), to, pattern: pattern.to_string(), until, sent: 0, since: Instant::now() });
    drop(subscribers);
    crate::event(format!("{} subscribed to {pattern}", peer.text()));
    start_pump();
    Ok(lease)
}

/// Ends the subscription of `peer` (a UDP one: also by its address).
pub fn remove(peer: &Peer) -> bool {
    let mut subscribers = lock(list());
    let count_before = subscribers.len();
    subscribers.retain(|subscriber| subscriber.peer != *peer);
    let gone = subscribers.len() != count_before;
    drop(subscribers);
    if gone {
        crate::event(format!("{} unsubscribed", peer.text()));
    }
    gone
}

/// Drops subscriber number `subscriber_index` (the face's DROP).
pub fn drop_at(subscriber_index: usize) -> Option<String> {
    let mut subscribers = lock(list());
    (subscriber_index < subscribers.len()).then(|| subscribers.remove(subscriber_index).peer.text())
}

/// Tells if TCP connection `identifier` is subscribed. Why: a subscribed connection is not closed for its silence.
pub fn subscribed(identifier: u64) -> bool {
    lock(list()).iter().any(|subscriber| matches!(subscriber.peer, Peer::Tcp(connection, _) if connection == identifier))
}

/// Ends every subscription of TCP connection `identifier` (it closed).
pub fn closed(identifier: u64) {
    lock(list()).retain(|subscriber| !matches!(subscriber.peer, Peer::Tcp(connection, _) if connection == identifier));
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
            .map(|subscriber| {
                serde_json::json!({
                    "peer": subscriber.peer.text(),
                    "to": subscriber.to.map(|to| to.to_string()),
                    "pattern": subscriber.pattern,
                    "sent": subscriber.sent,
                    "for_s": now.duration_since(subscriber.since).as_secs(),
                    "left_s": subscriber.until.map(|until| until.saturating_duration_since(now).as_secs()),
                })
            })
            .collect(),
    )
}

/// Starts the thread on the first subscription. The revision it starts from is taken here, in the subscriber's
/// thread, before /wbs/subscribed is answered. Why: taken in the new thread, it could come after a change that the
/// subscriber made or waited for once it heard /wbs/subscribed, and that change was never sent (flaky
/// a_subscriber_follows_the_changes, 1 run in 5; 5 in 5 with the thread's start held back 30 milliseconds).
fn start_pump() {
    static ON: OnceLock<()> = OnceLock::new();
    ON.get_or_init(|| {
        let revision = params::since(u64::MAX).0;
        // (the size of the tree too: a parameter that joins right after /wbs/subscribed must be told)
        let counted = params::count();
        std::thread::Builder::new().name("osc-subs".into()).spawn(move || pump(revision, counted)).ok();
    });
}

/// Packs messages into bundles of at most BUNDLE bytes each (a message bigger than that goes alone).
pub fn bundles(messages: Vec<Message>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut current: Vec<Packet> = Vec::new();
    let mut size = 16;
    for message in messages {
        let element_size = message.encode().len() + 4;
        if !current.is_empty() && size + element_size > BUNDLE {
            out.push(Packet::Bundle(Bundle { time: osc::IMMEDIATELY, content: std::mem::take(&mut current) }).encode());
            size = 16;
        }
        size += element_size;
        current.push(Packet::Message(message));
    }
    if current.len() == 1 {
        out.push(current.pop().map(|packet| packet.encode()).unwrap_or_default());
    } else if !current.is_empty() {
        out.push(Packet::Bundle(Bundle { time: osc::IMMEDIATELY, content: current }).encode());
    }
    out
}

/// Tells every subscriber one time, with the new size, when the tree grew since `counted` (the registry only grows):
/// the subscriber then lists again what it wants.
///
/// Why: XTM (Ward-Beck XTM console) issue 260: the same notice that RPC (Remote Procedure Call) and IS-12 give.
fn tell_growth(counted: &mut usize) {
    if params::count() == *counted {
        return;
    }
    *counted = params::count();
    let grown = Message::new("/wbs/list/changed", vec![osc::Argument::Int(params::served().len() as i32)]).encode();
    let targets: Vec<(Peer, Option<std::net::SocketAddr>)> = lock(list()).iter().map(|subscriber| (subscriber.peer.clone(), subscriber.to)).collect();
    for (peer, to) in targets {
        server::send(&peer, to, &grown);
    }
}

/// `counted`: the count of the registry at the last look.
fn pump(mut revision: u64, mut counted: usize) {
    loop {
        std::thread::sleep(TICK);
        {
            let now = Instant::now();
            let mut subscribers = lock(list());
            let before = subscribers.len();
            subscribers.retain(|subscriber| subscriber.until.is_none_or(|until| until > now));
            if subscribers.len() != before {
                drop(subscribers);
                crate::event(format!("{} subscription(s) ran out (no /wbs/subscribe within {LEASE} s)", before - count()));
            }
        }
        // The revision is taken BEFORE the count: a subscriber added after the count, whose first change came before
        // this line, would else be skipped (the subscriber never heard it; Tap release gate 26.12.19).
        let idle_revision = params::since(u64::MAX).0;
        let idle_counted = params::count();
        if count() == 0 {
            revision = idle_revision;
            counted = idle_counted;
            continue;
        }
        params::want();
        tell_growth(&mut counted);
        // only what the tree holds: never a control protocol's own parameter
        let (now_revision, changed) = params::since_served(revision);
        revision = now_revision;
        if changed.is_empty() {
            continue;
        }
        let messages: Vec<(String, Message)> = changed
            .iter()
            .filter(|change| change.param.get.is_some())
            .map(|change| {
                let address = tree::address(&change.param);
                (address.clone(), Message::new(address, vec![tree::value_argument(&change.param, &change.value)]))
            })
            .collect();
        let targets: Vec<(Peer, Option<std::net::SocketAddr>, String)> =
            lock(list()).iter().map(|subscriber| (subscriber.peer.clone(), subscriber.to, subscriber.pattern.clone())).collect();
        for (peer, to, pattern) in targets {
            let mine: Vec<Message> =
                messages.iter().filter(|(address, _)| osc::matches(&pattern, address)).map(|(_, message)| message.clone()).collect();
            if mine.is_empty() {
                continue;
            }
            let message_count = mine.len() as u64;
            let first = mine[0].clone();
            for bundle_bytes in bundles(mine) {
                server::send(&peer, to, &bundle_bytes);
            }
            crate::log_out(&peer, &first, message_count);
            if let Some(subscriber) = lock(list()).iter_mut().find(|subscriber| subscriber.peer == peer) {
                subscriber.sent += message_count;
            }
        }
    }
}

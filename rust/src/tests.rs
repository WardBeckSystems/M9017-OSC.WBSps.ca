// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The wire against the spec's own examples (opensoundcontrol.org, spec-1_0-examples), every type tag both ways, the
//! patterns, SLIP; then a test module's parameters read, set and fired as OSC addresses, over UDP, TCP (SLIP and
//! size-framed) and OSCQuery, a subscriber that follows a change, and a bundle kept for its time.

use super::osc::*;
use super::tree::{self, Peer};
use super::*;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::Once;
use std::time::Duration;
use wbs_plugin::params::Param;
use wbs_plugin::{json_reply, Plugin, RouteResult};

// ── The wire ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The spec's two message examples, byte for byte (spec-1_0-examples.md, "OSC Message Examples").
fn spec_messages() -> Vec<(Message, Vec<u8>)> {
    vec![
        (
            Message::new("/oscillator/4/frequency", vec![Arg::Float(440.0)]),
            vec![
                0x2f, 0x6f, 0x73, 0x63, 0x69, 0x6c, 0x6c, 0x61, 0x74, 0x6f, 0x72, 0x2f, 0x34, 0x2f, 0x66, 0x72, 0x65, 0x71, 0x75, 0x65, 0x6e, 0x63, 0x79, 0x00, 0x2c, 0x66, 0x00, 0x00,
                0x43, 0xdc, 0x00, 0x00,
            ],
        ),
        (
            Message::new("/foo", vec![Arg::Int(1000), Arg::Int(-1), Arg::Str("hello".into()), Arg::Float(1.234), Arg::Float(5.678)]),
            vec![
                0x2f, 0x66, 0x6f, 0x6f, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x69, 0x69, 0x73, 0x66, 0x66, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe8, 0xff, 0xff, 0xff, 0xff, 0x68, 0x65, 0x6c, 0x6c,
                0x6f, 0x00, 0x00, 0x00, 0x3f, 0x9d, 0xf3, 0xb6, 0x40, 0xb5, 0xb2, 0x2d,
            ],
        ),
    ]
}

#[test]
fn the_spec_examples_byte_for_byte() {
    for (m, bytes) in spec_messages() {
        assert_eq!(m.encode(), bytes, "{} encodes as the spec shows", m.addr);
        assert_eq!(Packet::decode(&bytes).unwrap(), Packet::Message(m.clone()), "{} decodes", m.addr);
    }
    // OSC-strings: "OSC" in four bytes, "data" in eight
    assert_eq!(Message::new("OSC", vec![]).encode()[..4], *b"OSC\0");
    assert_eq!(Message::new("data", vec![]).encode()[..8], *b"data\0\0\0\0");
    // type tag strings
    assert_eq!(Message::new("/x", vec![Arg::Int(1), Arg::Int(2), Arg::Str("s".into()), Arg::Float(1.0), Arg::Float(2.0), Arg::Float(3.0)]).tags(), ",iisfff");
    assert_eq!(Message::new("/x", vec![]).tags(), ",");
    assert_eq!(Message::new("/x", vec![Arg::Int(1), Arg::Blob(vec![]), Arg::Blob(vec![1])]).tags(), ",ibb");
}

/// The hex of each example as printed in the spec repo's own page, when the submodule is there (spec/OpenSoundControl.org).
#[test]
fn the_spec_page_itself_when_it_is_checked_out() {
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/OpenSoundControl.org/spec-1_0-examples.md");
    let Ok(text) = std::fs::read_to_string(&page) else {
        eprintln!("spec/OpenSoundControl.org is not checked out: the bytes above stand in for it");
        return;
    };
    // the dumps are lines of "2f (/)  6f (o) …": every two-digit hex before " (" in the "OSC Message Examples" section
    let section = text.split("## []{#argument}").nth(1).and_then(|s| s.split("## ").next()).expect("the message examples");
    let dumps: Vec<Vec<u8>> = section
        .split("\n\n<!-- -->")
        .map(|part| {
            part.lines()
                .filter(|l| l.starts_with("      ") && l.contains(" ("))
                .flat_map(|l| {
                    l.split(')').filter_map(|cell| cell.split(" (").next().map(str::trim)).filter(|h| !h.is_empty()).map(|h| u8::from_str_radix(h, 16).expect("hex")).collect::<Vec<_>>()
                })
                .collect()
        })
        .filter(|d: &Vec<u8>| !d.is_empty())
        .collect();
    let want: Vec<Vec<u8>> = spec_messages().into_iter().map(|(_, b)| b).collect();
    assert_eq!(dumps, want, "the page's bytes are the bytes this crate makes");
}

#[test]
fn every_type_tag_both_ways() {
    let m = Message::new(
        "/all",
        vec![
            Arg::Int(-7),
            Arg::Float(0.25),
            Arg::Str("abc".into()),
            Arg::Blob(vec![1, 2, 3, 4, 5]),
            Arg::Long(-1 << 40),
            Arg::Time(IMMEDIATELY),
            Arg::Double(1e-9),
            Arg::Symbol("sym".into()),
            Arg::Char(b'x'),
            Arg::Rgba(0x11223344),
            Arg::Midi([0, 0x90, 60, 100]),
            Arg::True,
            Arg::False,
            Arg::Nil,
            Arg::Inf,
            Arg::Array(vec![Arg::Int(1), Arg::Array(vec![Arg::Str("in".into())]), Arg::True]),
        ],
    );
    assert_eq!(m.tags(), ",ifsbhtdScrmTFNI[i[s]T]");
    let b = m.encode();
    assert_eq!(b.len() % 4, 0);
    assert_eq!(Packet::decode(&b).unwrap(), Packet::Message(m));
}

#[test]
fn bundles_nest_and_keep_their_order() {
    let inner = Packet::Bundle(Bundle { time: IMMEDIATELY, content: vec![Packet::Message(Message::new("/b", vec![Arg::Int(2)]))] });
    let p = Packet::Bundle(Bundle { time: now_tag(), content: vec![Packet::Message(Message::new("/a", vec![Arg::Int(1)])), inner, Packet::Message(Message::new("/c", vec![]))] });
    let b = p.encode();
    assert_eq!(&b[..8], b"#bundle\0");
    assert_eq!(Packet::decode(&b).unwrap(), p);
}

#[test]
fn bad_packets_are_refused_not_panicked_on() {
    for bad in [&b""[..], b"/ab", b"/abc", b"/a\0\0,q\0\0", b"/a\0\0,i\0\0\0\0", b"/a\0\0,[i\0\0\0\0\0\0", b"#bundl\0\0", b"#bundle\0\0\0\0\0\0\0\0\x01\0\0\0x", b"x\0\0\0"] {
        assert!(Packet::decode(bad).is_err(), "{bad:?} refused");
    }
    // bundles nested deeper than allowed
    let mut p = Packet::Message(Message::new("/deep", vec![]));
    for _ in 0..40 {
        p = Packet::Bundle(Bundle { time: IMMEDIATELY, content: vec![p] });
    }
    assert!(Packet::decode(&p.encode()).is_err());
    // no type tag string (old senders): no arguments
    assert_eq!(Packet::decode(b"/old\0\0\0\0").unwrap(), Packet::Message(Message::new("/old", vec![])));
}

#[test]
fn patterns_as_the_spec_says() {
    // the spec's own: the parts of "/?/b/*c", the bundle example's [1-2] and *
    assert!(matches("/?/b/*c", "/a/b/abc"));
    assert!(!matches("/?/b/*c", "/aa/b/abc"));
    assert!(matches("/second/[1-2]", "/second/1") && matches("/second/[1-2]", "/second/2") && !matches("/second/[1-2]", "/second/3"));
    assert!(matches("/third/*", "/third/a") && !matches("/third/*", "/third/a/b"));
    // [!…], a minus at the end, {…}
    assert!(matches("/ch/[!0-4]", "/ch/7") && !matches("/ch/[!0-4]", "/ch/3"));
    assert!(matches("/x/[a-]", "/x/-") && matches("/x/[a-]", "/x/a"));
    assert!(matches("/faders/{3,12}/level", "/faders/12/level") && !matches("/faders/{3,12}/level", "/faders/1/level"));
    assert!(matches("/f*s/*/l?vel", "/faders/9/level"));
    // OSC 1.1: // is any number of containers, none included
    assert!(matches("//level", "/faders/3/level") && matches("//level", "/level") && matches("/faders//on", "/faders/3/on"));
    assert!(!matches("//level", "/faders/3/levels"));
    assert!(is_literal("/faders/3/level") && !is_literal("/faders/*/level") && !is_literal("//level"));
    assert!(valid_name("level") && !valid_name("le vel") && !valid_name("a*"));
}

#[test]
fn slip_frames_across_reads() {
    let p = vec![b'/', slip::END, slip::ESC, 0, 1, 2, 3, 4];
    let f = slip_frame(&p);
    assert_eq!(f, vec![slip::END, b'/', slip::ESC, slip::ESC_END, slip::ESC, slip::ESC_ESC, 0, 1, 2, 3, 4, slip::END]);
    let mut r = SlipReader::new(64);
    let mut got = Vec::new();
    for chunk in f.chunks(3).chain([&f[..], &[slip::END, slip::END][..]]) {
        got.extend(r.feed(chunk));
    }
    assert_eq!(got, vec![Ok(p.clone()), Ok(p)]);
    let mut small = SlipReader::new(4);
    assert!(small.feed(&slip_frame(&[1; 9]))[0].is_err(), "too big: refused whole");
    assert_eq!(size_frame(&[1, 2, 3, 4]), vec![0, 0, 0, 4, 1, 2, 3, 4]);
}

#[test]
fn time_tags() {
    let now = tag_unix(now_tag());
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    assert!((now - unix).abs() < 0.1);
    assert_eq!(tag_unix(NTP_UNIX << 32), 0.0);
    assert_eq!(tag_unix((NTP_UNIX << 32) | 0x8000_0000), 0.5);
}

// ── The tree ────────────────────────────────────────────────────────────────────────────────────────────────────────

static MODULE: Mutex<(f64, bool, String, u32)> = Mutex::new((-10.0, false, String::new(), 0));
/// CONTROL is one for the whole process: the tests that turn it take turns.
static TURNS: Mutex<()> = Mutex::new(());

struct TestModule;

impl Plugin for TestModule {
    fn name(&self) -> &'static str {
        "osctest"
    }
    fn get(&self, path: &str, _q: &str) -> Option<RouteResult> {
        let g = lock(&MODULE);
        (path == "/api/osctest").then(|| Ok(json_reply(&json!({"level": g.0, "on": g.1, "mode": if g.2.is_empty() { "A" } else { &g.2 }, "resets": g.3, "temp": 41.5}))))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        if path != "/api/osctest" {
            return None;
        }
        let v: Value = serde_json::from_str(body).unwrap();
        let mut g = lock(&MODULE);
        if let Some(x) = v["level"].as_f64() {
            g.0 = x;
        }
        if let Some(x) = v["on"].as_bool() {
            g.1 = x;
        }
        if let Some(x) = v["mode"].as_str() {
            g.2 = x.into();
        }
        if v["reset"].as_bool() == Some(true) {
            g.3 += 1;
        }
        Some(Ok(json_reply(&json!({"ok": true}))))
    }
}

fn setup() {
    static S: Once = Once::new();
    S.call_once(|| {
        std::env::set_var("WBS_OSC_FILE", std::env::temp_dir().join(format!("wbs-osc-test-{}.json", std::process::id())));
        // a free port for UDP and TCP both
        let port = (0..50)
            .find_map(|_| {
                let u = UdpSocket::bind("127.0.0.1:0").ok()?;
                let p = u.local_addr().ok()?.port();
                std::net::TcpListener::bind(("127.0.0.1", p)).ok().map(|_| p)
            })
            .expect("a free port");
        std::env::set_var("WBS_OSC_PORT", port.to_string());
        std::env::set_var("WBS_DRY_RUN", "1");
        wbs_plugin::register(&TestModule);
        wbs_plugin::params::declare(vec![
            Param::number("osctest", "osctest/level", "OSCTEST · LEVEL", -60.0, 12.0, "dB", 0.5).read("/api/osctest", "/level").write("/api/osctest", r#"{"level": $v}"#),
            Param::boolean("osctest", "osctest/on", "OSCTEST · ON").read("/api/osctest", "/on").write("/api/osctest", r#"{"on": $v}"#),
            Param::options("osctest", "osctest/mode", "OSCTEST · MODE", &["A", "B", "C"]).read("/api/osctest", "/mode").write("/api/osctest", r#"{"mode": $v}"#),
            Param::action("osctest", "osctest/reset", "OSCTEST · RESET").write("/api/osctest", r#"{"reset": true}"#),
            Param::number("osctest", "osctest/temp", "OSCTEST · TEMP", 0.0, 100.0, "C", 0.1).read("/api/osctest", "/temp"),
        ]);
        wbs_plugin::params::refresh(None);
        start();
    });
}

fn send(addr: &str, args: Vec<Arg>) -> tree::Done {
    tree::dispatch(&Peer::Xtm, &Message::new(addr, args))
}

#[test]
fn a_parameter_is_an_address() {
    setup();
    let d = send("/osctest/temp", vec![]);
    assert_eq!(d.replies, vec![Message::new("/osctest/temp", vec![Arg::Float(41.5)])]);
    let d = send("/osctest/*", vec![]);
    let addrs: Vec<&str> = d.replies.iter().map(|m| m.addr.as_str()).collect();
    assert_eq!(addrs, ["/osctest/level", "/osctest/on", "/osctest/mode", "/osctest/temp"], "the action has no value to read");
    assert_eq!(send("//temp", vec![]).replies.len(), 1);
    assert_eq!(send("/osctest/nope", vec![]).replies[0].addr, "/wbs/error");
}

#[test]
fn sets_only_under_control_and_through_the_module() {
    setup();
    let _t = lock(&TURNS);
    set_control(false);
    let d = send("/osctest/level", vec![Arg::Float(-3.0)]);
    assert_eq!(d.replies[0].addr, "/wbs/error");
    assert!(d.did.contains("CONTROL is off"), "{}", d.did);
    set_control(true);
    assert_eq!(send("/osctest/level", vec![Arg::Float(-3.5)]).replies, vec![Message::new("/osctest/level", vec![Arg::Float(-3.5)])]);
    assert_eq!(lock(&MODULE).0, -3.5);
    // clamped to the range; a whole number as i, a word, a double
    assert_eq!(send("/osctest/level", vec![Arg::Int(99)]).replies[0].args, vec![Arg::Float(12.0)]);
    assert_eq!(send("/osctest/level", vec![Arg::Str("-6".into())]).replies[0].args, vec![Arg::Float(-6.0)]);
    // a bool from T, 1.0, "on"; out as i
    assert_eq!(send("/osctest/on", vec![Arg::True]).replies[0].args, vec![Arg::Int(1)]);
    assert_eq!(send("/osctest/on", vec![Arg::Float(0.0)]).replies[0].args, vec![Arg::Int(0)]);
    assert_eq!(send("/osctest/on", vec![Arg::Str("on".into())]).replies[0].args, vec![Arg::Int(1)]);
    // an option by name or by number
    assert_eq!(send("/osctest/mode", vec![Arg::Str("b".into())]).replies[0].args, vec![Arg::Str("B".into())]);
    assert_eq!(send("/osctest/mode", vec![Arg::Int(2)]).replies[0].args, vec![Arg::Str("C".into())]);
    assert_eq!(send("/osctest/mode", vec![Arg::Int(9)]).replies[0].addr, "/wbs/error");
    // read only
    assert!(send("/osctest/temp", vec![Arg::Int(3)]).did.contains("read only"));
    // an action: fired by nothing or a press, not by a release
    let before = lock(&MODULE).3;
    send("/osctest/reset", vec![]);
    send("/osctest/reset", vec![Arg::Float(1.0)]);
    let release = send("/osctest/reset", vec![Arg::Float(0.0)]);
    assert_eq!(lock(&MODULE).3, before + 2);
    assert!(release.did.contains("let go"), "{}", release.did);
    set_control(false);
}

#[test]
fn the_service_methods() {
    setup();
    assert_eq!(send("/wbs/ping", vec![Arg::Int(7)]).replies, vec![Message::new("/wbs/pong", vec![Arg::Int(7)])]);
    assert_eq!(send("/wbs/version", vec![]).replies[0].args[0], Arg::Str(tree::PROTOCOL.into()));
    assert!(send("/wbs/list", vec![]).replies[0].args.contains(&Arg::Str("osctest".into())));
    let l = send("/wbs/list", vec![Arg::Str("/osctest/*".into())]).replies;
    assert_eq!(l.last().unwrap(), &Message::new("/wbs/list/end", vec![Arg::Int(5)]));
    let i = send("/wbs/info", vec![Arg::Str("/osctest/level".into())]).replies;
    assert_eq!(
        i[0].args,
        vec![
            Arg::Str("/osctest/level".into()),
            Arg::Str("OSCTEST · LEVEL".into()),
            Arg::Str("number".into()),
            Arg::Str("rw".into()),
            Arg::Str("f".into()),
            Arg::Float(-60.0),
            Arg::Float(12.0),
            Arg::Str("dB".into())
        ]
    );
    assert_eq!(send("/wbs/subscribe", vec![]).replies[0].addr, "/wbs/error", "the XTM does not subscribe");
    assert!(send("/wbs/nope", vec![]).replies.is_empty(), "an unknown method is not answered (no error ping-pong)");
}

/// An answer is never answered, and a set that changes nothing is not echoed: two services that answer each other stop
/// at once (user, 2026-12-17: "control protocols only pass on real data not data from others").
#[test]
fn an_answer_is_never_answered() {
    setup();
    for (a, args) in [
        ("/wbs/pong", vec![]),
        ("/wbs/error", vec![Arg::Str("/x".into()), Arg::Str("why".into())]),
        ("/wbs/version", vec![Arg::Str("wbs-osc/1".into()), Arg::Str("1".into())]),
        ("/wbs/control", vec![Arg::True]),
        ("/wbs/list", vec![Arg::Str("coms".into()), Arg::Str("faders".into())]),
        ("/wbs/info", vec![Arg::Str("/osctest/level".into()), Arg::Str("LEVEL".into())]),
        ("/wbs/subscribed", vec![Arg::Str("//*".into()), Arg::Int(60)]),
    ] {
        assert!(send(a, args).replies.is_empty(), "{a} is an answer");
    }
    assert!(!send("/wbs/version", vec![]).replies.is_empty(), "a question is answered");
}

#[test]
fn oscquery_shows_the_tree() {
    setup();
    let (s, v) = tree::oscquery("/osctest", "");
    assert_eq!(s, 200);
    assert_eq!(v["CONTENTS"]["level"]["TYPE"], "f");
    assert_eq!(v["CONTENTS"]["level"]["RANGE"][0]["MAX"], 12.0);
    assert_eq!(v["CONTENTS"]["mode"]["RANGE"][0]["VALS"], json!(["A", "B", "C"]));
    assert_eq!(v["CONTENTS"]["temp"]["ACCESS"], 1);
    assert_eq!(v["CONTENTS"]["reset"]["ACCESS"], 2);
    assert_eq!(tree::oscquery("/osctest/temp", "VALUE"), (200, json!({"VALUE": [41.5]})));
    assert_eq!(tree::oscquery("/nothing", "").0, 404);
    assert_eq!(tree::oscquery("/", "HOST_INFO").1["OSC_TRANSPORT"], "UDP");
}

// ── The sockets ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn client() -> UdpSocket {
    let c = UdpSocket::bind("127.0.0.1:0").unwrap();
    c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    c.connect(("127.0.0.1", port())).unwrap();
    c
}

/// Reads datagrams until one holds a message to `addr` (bundles opened).
fn recv_until(c: &UdpSocket, addr: &str) -> Message {
    let mut buf = [0u8; 65536];
    loop {
        let n = c.recv(&mut buf).expect("an answer in time");
        let mut stack = vec![Packet::decode(&buf[..n]).unwrap()];
        while let Some(p) = stack.pop() {
            match p {
                Packet::Message(m) if m.addr == addr => return m,
                Packet::Bundle(b) => stack.extend(b.content.into_iter().rev()),
                _ => {}
            }
        }
    }
}

#[test]
fn over_udp() {
    setup();
    let c = client();
    c.send(&Message::new("/osctest/temp", vec![]).encode()).unwrap();
    assert_eq!(recv_until(&c, "/osctest/temp").args, vec![Arg::Float(41.5)]);
    c.send(b"garbage!").unwrap();
    assert_eq!(recv_until(&c, "/wbs/error").args.len(), 2);
    // a bundle: its messages in order, the answers in one bundle back
    let b = Packet::Bundle(Bundle { time: IMMEDIATELY, content: vec![Packet::Message(Message::new("/wbs/ping", vec![Arg::Int(1)])), Packet::Message(Message::new("/osctest/temp", vec![]))] });
    c.send(&b.encode()).unwrap();
    assert_eq!(recv_until(&c, "/wbs/pong").args, vec![Arg::Int(1)]);
}

#[test]
fn a_bundle_waits_for_its_time() {
    setup();
    let c = client();
    let at = now_tag() + (1u64 << 32) / 2; // half a second ahead
    let b = Packet::Bundle(Bundle { time: at, content: vec![Packet::Message(Message::new("/wbs/ping", vec![Arg::Str("later".into())]))] });
    let sent = std::time::Instant::now();
    c.send(&b.encode()).unwrap();
    assert_eq!(recv_until(&c, "/wbs/pong").args, vec![Arg::Str("later".into())]);
    let took = sent.elapsed();
    assert!(took >= Duration::from_millis(400) && took < Duration::from_millis(1500), "answered after {took:?}");
}

#[test]
fn a_subscriber_follows_the_changes() {
    setup();
    let _t = lock(&TURNS);
    let c = client();
    c.send(&Message::new("/wbs/subscribe", vec![Arg::Str("/osctest/level".into())]).encode()).unwrap();
    assert_eq!(recv_until(&c, "/wbs/subscribed").args, vec![Arg::Str("/osctest/level".into()), Arg::Int(subs::LEASE as i32)]);
    // the console moves (not over OSC): the subscriber hears it
    lock(&MODULE).0 = -21.0;
    wbs_plugin::params::refresh(None);
    loop {
        let m = recv_until(&c, "/osctest/level");
        if m.args == vec![Arg::Float(-21.0)] {
            break;
        }
    }
    c.send(&Message::new("/wbs/unsubscribe", vec![]).encode()).unwrap();
    recv_until(&c, "/wbs/unsubscribed");
}

fn tcp() -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port())).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s
}

#[test]
fn over_tcp_slip_and_size_framed() {
    setup();
    // OSC 1.1: SLIP
    let mut s = tcp();
    s.write_all(&slip_frame(&Message::new("/wbs/ping", vec![Arg::Int(11)]).encode())).unwrap();
    let mut r = SlipReader::new(65536);
    let mut buf = [0u8; 4096];
    let got = loop {
        let n = s.read(&mut buf).unwrap();
        if let Some(Ok(p)) = r.feed(&buf[..n]).into_iter().next() {
            break p;
        }
    };
    assert_eq!(Packet::decode(&got).unwrap(), Packet::Message(Message::new("/wbs/pong", vec![Arg::Int(11)])));
    // OSC 1.0: a size before each packet
    let mut s = tcp();
    s.write_all(&size_frame(&Message::new("/osctest/temp", vec![]).encode())).unwrap();
    let mut len = [0u8; 4];
    s.read_exact(&mut len).unwrap();
    let mut p = vec![0u8; i32::from_be_bytes(len) as usize];
    s.read_exact(&mut p).unwrap();
    assert_eq!(Packet::decode(&p).unwrap(), Packet::Message(Message::new("/osctest/temp", vec![Arg::Float(41.5)])));
}

#[test]
fn oscquery_over_http_on_the_tcp_port() {
    setup();
    let mut s = tcp();
    write!(s, "GET /osctest/temp?VALUE HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    let mut r = BufReader::new(s);
    let mut status = String::new();
    r.read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    let mut rest = String::new();
    r.read_to_string(&mut rest).unwrap();
    let body = rest.split("\r\n\r\n").nth(1).unwrap();
    assert_eq!(serde_json::from_str::<Value>(body).unwrap(), json!({"VALUE": [41.5]}));
    // a page of another site is refused
    let mut s = tcp();
    write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://example.com\r\n\r\n").unwrap();
    let mut status = String::new();
    BufReader::new(s).read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 403"), "{status}");
}

#[test]
fn the_face_tries_and_sends() {
    setup();
    let r = post(json!({"message": {"address": "/osctest/temp", "args": []}}).as_object().unwrap()).unwrap();
    assert_eq!(r["replies"][0], json!({"address": "/osctest/temp", "args": [41.5], "text": "41.5"}));
    // SEND: to a device (here a socket of the test), from a socket of its own (its answers are shown, never dispatched)
    let dev = UdpSocket::bind("127.0.0.1:0").unwrap();
    dev.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let to = dev.local_addr().unwrap();
    post(json!({"send": {"host": "127.0.0.1", "port": to.port(), "address": "/1/fader1", "args": [0.5, 3, "x", true]}}).as_object().unwrap()).unwrap();
    let mut buf = [0u8; 512];
    let (n, from) = dev.recv_from(&mut buf).unwrap();
    assert_ne!(from.port(), port(), "not from the OSC port: an answer must not come in as a command");
    assert_eq!(Packet::decode(&buf[..n]).unwrap(), Packet::Message(Message::new("/1/fader1", vec![Arg::Float(0.5), Arg::Int(3), Arg::Str("x".into()), Arg::True])));
    let m = monitor("since=0");
    assert!(m["rows"].as_array().unwrap().iter().any(|r| r["addr"] == "/1/fader1" && r["dir"] == "out"));
    assert!(post(json!({"send": {"host": "127.0.0.1", "port": 0, "address": "/x"}}).as_object().unwrap()).is_err());
}

// ── The port (Tap #72, #74, #76) ────────────────────────────────────────────────────────────────────────────────────

/// Sends raw bytes to the OSC port and gives the whole answer (until the server closes).
fn raw(req: &[u8]) -> String {
    let mut s = tcp();
    let _ = s.write_all(req);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// DNS rebinding: a hostile Host gets 403 without an Origin too; the machine's own address still reads (#72).
#[test]
fn a_rebound_host_is_refused() {
    setup();
    let a = raw(b"GET / HTTP/1.1\r\nHost: rebound.example\r\nConnection: close\r\n\r\n");
    assert!(a.starts_with("HTTP/1.1 403"), "{a}");
    let a = raw(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", port()).as_bytes());
    assert!(a.starts_with("HTTP/1.1 200") && a.contains("\"CONTENTS\""), "{a}");
}

/// A split UTF-8 escape is a 404, not a panic; a 1 MiB header line is refused with 431 (#76).
#[test]
fn bad_requests_do_not_hurt() {
    setup();
    let a = raw("GET /%aé HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n".as_bytes());
    assert!(a.starts_with("HTTP/1.1 404"), "{a}");
    let mut big = b"GET / HTTP/1.1\r\nX-Big: ".to_vec();
    big.extend(std::iter::repeat_n(b'a', 1 << 20));
    let a = raw(&big);
    assert!(a.is_empty() || a.starts_with("HTTP/1.1 431"), "{a}");
    // the port still serves
    let a = raw(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    assert!(a.starts_with("HTTP/1.1 200"), "{a}");
}

/// A port taken at the start serves soon after it is freed (#74).
#[test]
fn a_taken_port_serves_when_freed() {
    setup();
    let held = (0..50)
        .find_map(|_| {
            let t = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
            let p = t.local_addr().ok()?.port();
            UdpSocket::bind(("127.0.0.1", p)).ok().map(|_| t)
        })
        .unwrap();
    let p = held.local_addr().unwrap().port();
    let b = listen(p, true, Duration::from_millis(50));
    assert!(!b.serving() && b.port_taken());
    drop(held);
    let t = std::time::Instant::now();
    while !b.serving() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(b.served(), Some((p, true)));
    let mut s = TcpStream::connect(("127.0.0.1", p)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nConnection: close\r\n\r\n").unwrap();
    let mut a = String::new();
    s.read_to_string(&mut a).unwrap();
    assert!(a.starts_with("HTTP/1.1 200"), "{a}");
}

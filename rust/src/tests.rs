// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The wire against the specification's own examples (opensoundcontrol.org, `spec-1_0-examples`), every type tag both
//! ways, the patterns, SLIP; then a test module's parameters read, set and fired as OSC (Open Sound Control) addresses,
//! over UDP (User Datagram Protocol), TCP (Transmission Control Protocol) (SLIP and size-framed) and OSCQuery, a subscriber that follows a change, and a bundle kept for its time.

use super::osc::*;
use super::tree::{self, Peer};
use super::*;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::Once;
use std::time::Duration;
use wbs_plugin::params::Parameter;
use wbs_plugin::{json_reply, Plugin, RouteResult};

// ── The wire ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The specification's two message examples, byte for byte (`spec-1_0-examples.md`, "OSC Message Examples").
fn specification_messages() -> Vec<(Message, Vec<u8>)> {
    vec![
        (
            Message::new("/oscillator/4/frequency", vec![Argument::Float(440.0)]),
            vec![
                0x2f, 0x6f, 0x73, 0x63, 0x69, 0x6c, 0x6c, 0x61, 0x74, 0x6f, 0x72, 0x2f, 0x34, 0x2f, 0x66, 0x72, 0x65, 0x71, 0x75, 0x65, 0x6e, 0x63, 0x79, 0x00, 0x2c, 0x66, 0x00, 0x00,
                0x43, 0xdc, 0x00, 0x00,
            ],
        ),
        (
            Message::new("/foo", vec![Argument::Int(1000), Argument::Int(-1), Argument::String("hello".into()), Argument::Float(1.234), Argument::Float(5.678)]),
            vec![
                0x2f, 0x66, 0x6f, 0x6f, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x69, 0x69, 0x73, 0x66, 0x66, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe8, 0xff, 0xff, 0xff, 0xff, 0x68, 0x65, 0x6c, 0x6c,
                0x6f, 0x00, 0x00, 0x00, 0x3f, 0x9d, 0xf3, 0xb6, 0x40, 0xb5, 0xb2, 0x2d,
            ],
        ),
    ]
}

#[test]
fn the_specification_examples_byte_for_byte() {
    for (message, bytes) in specification_messages() {
        assert_eq!(message.encode(), bytes, "{} encodes as the spec shows", message.address);
        assert_eq!(Packet::decode(&bytes).unwrap(), Packet::Message(message.clone()), "{} decodes", message.address);
    }
    // OSC-strings: "OSC" in four bytes, "data" in eight
    assert_eq!(Message::new("OSC", vec![]).encode()[..4], *b"OSC\0");
    assert_eq!(Message::new("data", vec![]).encode()[..8], *b"data\0\0\0\0");
    // type tag strings
    assert_eq!(Message::new("/x", vec![Argument::Int(1), Argument::Int(2), Argument::String("s".into()), Argument::Float(1.0), Argument::Float(2.0), Argument::Float(3.0)]).tags(), ",iisfff");
    assert_eq!(Message::new("/x", vec![]).tags(), ",");
    assert_eq!(Message::new("/x", vec![Argument::Int(1), Argument::Blob(vec![]), Argument::Blob(vec![1])]).tags(), ",ibb");
}

/// The hexadecimal of each example as printed in the specification repository's own page, when the submodule is there
/// (`spec/OpenSoundControl.org`).
#[test]
fn the_specification_page_itself_when_it_is_checked_out() {
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/SUB MODULE - OpenSoundControl.org/spec-1_0-examples.md");
    let Ok(text) = std::fs::read_to_string(&page) else {
        eprintln!("spec/OpenSoundControl.org is not checked out: the bytes above stand in for it");
        return;
    };
    // the dumps are lines of "2f (/)  6f (o) …": every two-digit hexadecimal before " (" in the "OSC Message Examples"
    // section
    let section = text.split("## []{#argument}").nth(1).and_then(|after| after.split("## ").next()).expect("the message examples");
    let dumps: Vec<Vec<u8>> = section
        .split("\n\n<!-- -->")
        .map(|part| {
            part.lines()
                .filter(|line| line.starts_with("      ") && line.contains(" ("))
                .flat_map(|line| {
                    line.split(')')
                        .filter_map(|cell| cell.split(" (").next().map(str::trim))
                        .filter(|hexadecimal| !hexadecimal.is_empty())
                        .map(|hexadecimal| u8::from_str_radix(hexadecimal, 16).expect("hex"))
                        .collect::<Vec<_>>()
                })
                .collect()
        })
        .filter(|dump: &Vec<u8>| !dump.is_empty())
        .collect();
    let want: Vec<Vec<u8>> = specification_messages().into_iter().map(|(_, bytes)| bytes).collect();
    assert_eq!(dumps, want, "the page's bytes are the bytes this crate makes");
}

#[test]
fn every_type_tag_both_ways() {
    let message = Message::new(
        "/all",
        vec![
            Argument::Int(-7),
            Argument::Float(0.25),
            Argument::String("abc".into()),
            Argument::Blob(vec![1, 2, 3, 4, 5]),
            Argument::Long(-1 << 40),
            Argument::Time(IMMEDIATELY),
            Argument::Double(1e-9),
            Argument::Symbol("sym".into()),
            Argument::Char(b'x'),
            Argument::Rgba(0x11223344),
            Argument::Midi([0, 0x90, 60, 100]),
            Argument::True,
            Argument::False,
            Argument::Nil,
            Argument::Infinitum,
            Argument::Array(vec![Argument::Int(1), Argument::Array(vec![Argument::String("in".into())]), Argument::True]),
        ],
    );
    assert_eq!(message.tags(), ",ifsbhtdScrmTFNI[i[s]T]");
    let bytes = message.encode();
    assert_eq!(bytes.len() % 4, 0);
    assert_eq!(Packet::decode(&bytes).unwrap(), Packet::Message(message));
}

#[test]
fn bundles_nest_and_keep_their_order() {
    let inner = Packet::Bundle(Bundle { time: IMMEDIATELY, content: vec![Packet::Message(Message::new("/b", vec![Argument::Int(2)]))] });
    let outer = Packet::Bundle(Bundle {
        time: now_tag(),
        content: vec![Packet::Message(Message::new("/a", vec![Argument::Int(1)])), inner, Packet::Message(Message::new("/c", vec![]))],
    });
    let bytes = outer.encode();
    assert_eq!(&bytes[..8], b"#bundle\0");
    assert_eq!(Packet::decode(&bytes).unwrap(), outer);
}

#[test]
fn bad_packets_are_refused_not_panicked_on() {
    for bad in [&b""[..], b"/ab", b"/abc", b"/a\0\0,q\0\0", b"/a\0\0,i\0\0\0\0", b"/a\0\0,[i\0\0\0\0\0\0", b"#bundl\0\0", b"#bundle\0\0\0\0\0\0\0\0\x01\0\0\0x", b"x\0\0\0"] {
        assert!(Packet::decode(bad).is_err(), "{bad:?} refused");
    }
    // bundles nested deeper than allowed
    let mut deep = Packet::Message(Message::new("/deep", vec![]));
    for _ in 0..40 {
        deep = Packet::Bundle(Bundle { time: IMMEDIATELY, content: vec![deep] });
    }
    assert!(Packet::decode(&deep.encode()).is_err());
    // no type tag string (old senders): no arguments
    assert_eq!(Packet::decode(b"/old\0\0\0\0").unwrap(), Packet::Message(Message::new("/old", vec![])));
}

#[test]
fn patterns_as_the_specification_says() {
    // the specification's own: the parts of "/?/b/*c", the bundle example's [1-2] and *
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

/// The monitor keeps the start of a long text only.
#[test]
fn a_long_text_is_cut_in_the_monitor() {
    let long = "é".repeat(30_000);
    let peer = crate::tree::Peer::Udp("192.0.2.77:9".parse().unwrap());
    crate::log_in(&peer, &long, &long, "nothing");
    let row = crate::state().rows.iter().rev().find(|row| row["peer"].as_str().is_some_and(|peer| peer.contains("192.0.2.77"))).cloned().unwrap();
    assert!(row.to_string().len() < 3_000, "{} bytes", row.to_string().len());
}

/// A pattern of many stars, or of many empty parts, takes no longer than another one, and a very long one matches
/// nothing.
#[test]
fn a_pattern_of_many_stars_is_quick() {
    let started = std::time::Instant::now();
    let address = format!("/{}", "a".repeat(60));
    assert!(!matches(&format!("/{}b", "*a".repeat(30)), &address));
    assert!(matches(&format!("/{}", "*a".repeat(30)), &address));
    assert!(!matches(&format!("/{}/b", "/a/".repeat(20)), &"/a".repeat(40)));
    assert!(!matches(&format!("/{}", "*".repeat(60_000)), "/a"), "too long");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn slip_frames_across_reads() {
    let packet = vec![b'/', slip::END, slip::ESCAPE, 0, 1, 2, 3, 4];
    let framed = slip_frame(&packet);
    assert_eq!(framed, vec![slip::END, b'/', slip::ESCAPE, slip::ESCAPED_END, slip::ESCAPE, slip::ESCAPED_ESCAPE, 0, 1, 2, 3, 4, slip::END]);
    let mut reader = SlipReader::new(64);
    let mut got = Vec::new();
    for chunk in framed.chunks(3).chain([&framed[..], &[slip::END, slip::END][..]]) {
        got.extend(reader.feed(chunk));
    }
    assert_eq!(got, vec![Ok(packet.clone()), Ok(packet)]);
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
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        let module = lock(&MODULE);
        (path == "/api/osctest").then(|| {
            Ok(json_reply(&json!({"level": module.0, "on": module.1, "mode": if module.2.is_empty() { "A" } else { &module.2 }, "resets": module.3, "temp": 41.5})))
        })
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        if path != "/api/osctest" {
            return None;
        }
        let request: Value = serde_json::from_str(body).unwrap();
        let mut module = lock(&MODULE);
        if let Some(level) = request["level"].as_f64() {
            module.0 = level;
        }
        if let Some(on) = request["on"].as_bool() {
            module.1 = on;
        }
        if let Some(mode) = request["mode"].as_str() {
            module.2 = mode.into();
        }
        if request["reset"].as_bool() == Some(true) {
            module.3 += 1;
        }
        Some(Ok(json_reply(&json!({"ok": true}))))
    }
}

fn setup() {
    static SETUP: Once = Once::new();
    SETUP.call_once(|| {
        std::env::set_var("WBS_OSC_FILE", std::env::temp_dir().join(format!("wbs-osc-test-{}.json", std::process::id())));
        // a free port for UDP and TCP both
        let port = (0..50)
            .find_map(|_| {
                let udp_socket = UdpSocket::bind("127.0.0.1:0").ok()?;
                let free_port = udp_socket.local_addr().ok()?.port();
                std::net::TcpListener::bind(("127.0.0.1", free_port)).ok().map(|_| free_port)
            })
            .expect("a free port");
        std::env::set_var("WBS_OSC_PORT", port.to_string());
        std::env::set_var("WBS_DRY_RUN", "1");
        wbs_plugin::register(&TestModule);
        wbs_plugin::params::declare(vec![
            Parameter::number("osctest", "osctest/level", "OSCTEST · LEVEL", -60.0, 12.0, "dB", 0.5).read("/api/osctest", "/level").write("/api/osctest", r#"{"level": $v}"#),
            Parameter::boolean("osctest", "osctest/on", "OSCTEST · ON").read("/api/osctest", "/on").write("/api/osctest", r#"{"on": $v}"#),
            Parameter::options("osctest", "osctest/mode", "OSCTEST · MODE", &["A", "B", "C"]).read("/api/osctest", "/mode").write("/api/osctest", r#"{"mode": $v}"#),
            Parameter::action("osctest", "osctest/reset", "OSCTEST · RESET").write("/api/osctest", r#"{"reset": true}"#),
            Parameter::number("osctest", "osctest/temp", "OSCTEST · TEMP", 0.0, 100.0, "C", 0.1).read("/api/osctest", "/temp"),
        ]);
        wbs_plugin::params::refresh(None);
        start();
    });
}

fn send(address: &str, arguments: Vec<Argument>) -> tree::Done {
    tree::dispatch(&Peer::Xtm, &Message::new(address, arguments))
}

#[test]
fn a_parameter_is_an_address() {
    setup();
    let done = send("/osctest/temp", vec![]);
    assert_eq!(done.replies, vec![Message::new("/osctest/temp", vec![Argument::Float(41.5)])]);
    let done = send("/osctest/*", vec![]);
    let addresses: Vec<&str> = done.replies.iter().map(|reply| reply.address.as_str()).collect();
    assert_eq!(addresses, ["/osctest/level", "/osctest/on", "/osctest/mode", "/osctest/temp"], "the action has no value to read");
    assert_eq!(send("//temp", vec![]).replies.len(), 1);
    assert_eq!(send("/osctest/nope", vec![]).replies[0].address, "/wbs/error");
}

#[test]
fn sets_only_under_control_and_through_the_module() {
    setup();
    let _turn = lock(&TURNS);
    set_control(false);
    let done = send("/osctest/level", vec![Argument::Float(-3.0)]);
    assert_eq!(done.replies[0].address, "/wbs/error");
    assert!(done.did.contains("CONTROL is off"), "{}", done.did);
    set_control(true);
    assert_eq!(send("/osctest/level", vec![Argument::Float(-3.5)]).replies, vec![Message::new("/osctest/level", vec![Argument::Float(-3.5)])]);
    assert_eq!(lock(&MODULE).0, -3.5);
    // clamped to the range; a whole number as i, a word, a double
    assert_eq!(send("/osctest/level", vec![Argument::Int(99)]).replies[0].arguments, vec![Argument::Float(12.0)]);
    assert_eq!(send("/osctest/level", vec![Argument::String("-6".into())]).replies[0].arguments, vec![Argument::Float(-6.0)]);
    // a boolean from T, 1.0, "on"; out as i
    assert_eq!(send("/osctest/on", vec![Argument::True]).replies[0].arguments, vec![Argument::Int(1)]);
    assert_eq!(send("/osctest/on", vec![Argument::Float(0.0)]).replies[0].arguments, vec![Argument::Int(0)]);
    assert_eq!(send("/osctest/on", vec![Argument::String("on".into())]).replies[0].arguments, vec![Argument::Int(1)]);
    // an option by name or by number
    assert_eq!(send("/osctest/mode", vec![Argument::String("b".into())]).replies[0].arguments, vec![Argument::String("B".into())]);
    assert_eq!(send("/osctest/mode", vec![Argument::Int(2)]).replies[0].arguments, vec![Argument::String("C".into())]);
    assert_eq!(send("/osctest/mode", vec![Argument::Int(9)]).replies[0].address, "/wbs/error");
    // read only
    assert!(send("/osctest/temp", vec![Argument::Int(3)]).did.contains("read only"));
    // an action: fired by nothing or a press, not by a release
    let before = lock(&MODULE).3;
    send("/osctest/reset", vec![]);
    send("/osctest/reset", vec![Argument::Float(1.0)]);
    let release = send("/osctest/reset", vec![Argument::Float(0.0)]);
    assert_eq!(lock(&MODULE).3, before + 2);
    assert!(release.did.contains("let go"), "{}", release.did);
    set_control(false);
}

#[test]
fn the_service_methods() {
    setup();
    assert_eq!(send("/wbs/ping", vec![Argument::Int(7)]).replies, vec![Message::new("/wbs/pong", vec![Argument::Int(7)])]);
    assert_eq!(send("/wbs/version", vec![]).replies[0].arguments[0], Argument::String(tree::PROTOCOL.into()));
    assert!(send("/wbs/list", vec![]).replies[0].arguments.contains(&Argument::String("osctest".into())));
    let listed = send("/wbs/list", vec![Argument::String("/osctest/*".into())]).replies;
    assert_eq!(listed.last().unwrap(), &Message::new("/wbs/list/end", vec![Argument::Int(5)]));
    let information = send("/wbs/info", vec![Argument::String("/osctest/level".into())]).replies;
    assert_eq!(
        information[0].arguments,
        vec![
            Argument::String("/osctest/level".into()),
            Argument::String("OSCTEST · LEVEL".into()),
            Argument::String("number".into()),
            Argument::String("rw".into()),
            Argument::String("f".into()),
            Argument::Float(-60.0),
            Argument::Float(12.0),
            Argument::String("dB".into())
        ]
    );
    assert_eq!(send("/wbs/subscribe", vec![]).replies[0].address, "/wbs/error", "the XTM does not subscribe");
    assert!(send("/wbs/nope", vec![]).replies.is_empty(), "an unknown method is not answered (no error ping-pong)");
}

/// An answer is never answered, and a set that changes nothing is not echoed: two services that answer each other stop
/// at once (user, 2026-12-17: "control protocols only pass on real data not data from others").
#[test]
fn an_answer_is_never_answered() {
    setup();
    for (address, arguments) in [
        ("/wbs/pong", vec![]),
        ("/wbs/error", vec![Argument::String("/x".into()), Argument::String("why".into())]),
        ("/wbs/version", vec![Argument::String("wbs-osc/1".into()), Argument::String("1".into())]),
        ("/wbs/control", vec![Argument::True]),
        ("/wbs/list", vec![Argument::String("coms".into()), Argument::String("faders".into())]),
        ("/wbs/info", vec![Argument::String("/osctest/level".into()), Argument::String("LEVEL".into())]),
        ("/wbs/subscribed", vec![Argument::String("//*".into()), Argument::Int(60)]),
    ] {
        assert!(send(address, arguments).replies.is_empty(), "{address} is an answer");
    }
    assert!(!send("/wbs/version", vec![]).replies.is_empty(), "a question is answered");
}

#[test]
fn oscquery_shows_the_tree() {
    setup();
    let (status, answer) = tree::oscquery("/osctest", "");
    assert_eq!(status, 200);
    assert_eq!(answer["CONTENTS"]["level"]["TYPE"], "f");
    assert_eq!(answer["CONTENTS"]["level"]["RANGE"][0]["MAX"], 12.0);
    assert_eq!(answer["CONTENTS"]["mode"]["RANGE"][0]["VALS"], json!(["A", "B", "C"]));
    assert_eq!(answer["CONTENTS"]["temp"]["ACCESS"], 1);
    assert_eq!(answer["CONTENTS"]["reset"]["ACCESS"], 2);
    assert_eq!(tree::oscquery("/osctest/temp", "VALUE"), (200, json!({"VALUE": [41.5]})));
    assert_eq!(tree::oscquery("/nothing", "").0, 404);
    assert_eq!(tree::oscquery("/", "HOST_INFO").1["OSC_TRANSPORT"], "UDP");
}

// ── The sockets ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn client() -> UdpSocket {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    socket.connect(("127.0.0.1", port())).unwrap();
    socket
}

/// Reads datagrams until one holds a message to `address` (bundles opened).
fn receive_until(socket: &UdpSocket, address: &str) -> Message {
    let mut buffer = [0u8; 65536];
    loop {
        let byte_count = socket.recv(&mut buffer).expect("an answer in time");
        let mut stack = vec![Packet::decode(&buffer[..byte_count]).unwrap()];
        while let Some(packet) = stack.pop() {
            match packet {
                Packet::Message(message) if message.address == address => return message,
                Packet::Bundle(bundle) => stack.extend(bundle.content.into_iter().rev()),
                _ => {}
            }
        }
    }
}

#[test]
fn over_udp() {
    setup();
    let socket = client();
    socket.send(&Message::new("/osctest/temp", vec![]).encode()).unwrap();
    assert_eq!(receive_until(&socket, "/osctest/temp").arguments, vec![Argument::Float(41.5)]);
    socket.send(b"garbage!").unwrap();
    assert_eq!(receive_until(&socket, "/wbs/error").arguments.len(), 2);
    // a bundle: its messages in order, the answers in one bundle back
    let bundle = Packet::Bundle(Bundle {
        time: IMMEDIATELY,
        content: vec![Packet::Message(Message::new("/wbs/ping", vec![Argument::Int(1)])), Packet::Message(Message::new("/osctest/temp", vec![]))],
    });
    socket.send(&bundle.encode()).unwrap();
    assert_eq!(receive_until(&socket, "/wbs/pong").arguments, vec![Argument::Int(1)]);
}

#[test]
fn a_bundle_waits_for_its_time() {
    setup();
    let socket = client();
    let at = now_tag() + (1u64 << 32) / 2; // half a second ahead
    let bundle = Packet::Bundle(Bundle { time: at, content: vec![Packet::Message(Message::new("/wbs/ping", vec![Argument::String("later".into())]))] });
    let sent = std::time::Instant::now();
    socket.send(&bundle.encode()).unwrap();
    assert_eq!(receive_until(&socket, "/wbs/pong").arguments, vec![Argument::String("later".into())]);
    let took = sent.elapsed();
    assert!(took >= Duration::from_millis(400) && took < Duration::from_millis(1500), "answered after {took:?}");
}

#[test]
fn a_subscriber_follows_the_changes() {
    setup();
    let _turn = lock(&TURNS);
    let socket = client();
    socket.send(&Message::new("/wbs/subscribe", vec![Argument::String("/osctest/level".into())]).encode()).unwrap();
    assert_eq!(receive_until(&socket, "/wbs/subscribed").arguments, vec![Argument::String("/osctest/level".into()), Argument::Int(subs::LEASE as i32)]);
    // the console moves (not over OSC): the subscriber hears it
    lock(&MODULE).0 = -21.0;
    wbs_plugin::params::refresh(None);
    loop {
        let change = receive_until(&socket, "/osctest/level");
        if change.arguments == vec![Argument::Float(-21.0)] {
            break;
        }
    }
    socket.send(&Message::new("/wbs/unsubscribe", vec![]).encode()).unwrap();
    receive_until(&socket, "/wbs/unsubscribed");
}

/// Why: every control protocol tells its clients when the tree grows (XTM (Ward-Beck XTM console) issue 260): a
/// subscriber then lists again, and has the same tree as the others.
#[test]
fn a_subscriber_is_told_when_the_tree_grows() {
    setup();
    let _turn = lock(&TURNS);
    let socket = client();
    socket.send(&Message::new("/wbs/subscribe", vec![Argument::String("/osctest/level".into())]).encode()).unwrap();
    receive_until(&socket, "/wbs/subscribed");
    // a module starts later: its parameter joins the registry (another module, so the lists of `osctest` stay)
    wbs_plugin::params::declare(vec![Parameter::boolean("osctestgrown", "osctestgrown/on", "OSCTEST GROWN · ON").read("/api/osctest", "/on")]);
    let grown = receive_until(&socket, "/wbs/list/changed");
    assert_eq!(grown.arguments, vec![Argument::Int(wbs_plugin::params::served().len() as i32)]);
    assert!(tree::is_answer(&grown), "a notice is never answered");
    socket.send(&Message::new("/wbs/unsubscribe", vec![]).encode()).unwrap();
    receive_until(&socket, "/wbs/unsubscribed");
}

fn tcp() -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port())).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    stream
}

#[test]
fn over_tcp_slip_and_size_framed() {
    setup();
    // OSC 1.1: SLIP
    let mut stream = tcp();
    stream.write_all(&slip_frame(&Message::new("/wbs/ping", vec![Argument::Int(11)]).encode())).unwrap();
    let mut reader = SlipReader::new(65536);
    let mut buffer = [0u8; 4096];
    let got = loop {
        let byte_count = stream.read(&mut buffer).unwrap();
        if let Some(Ok(packet)) = reader.feed(&buffer[..byte_count]).into_iter().next() {
            break packet;
        }
    };
    assert_eq!(Packet::decode(&got).unwrap(), Packet::Message(Message::new("/wbs/pong", vec![Argument::Int(11)])));
    // OSC 1.0: a size before each packet
    let mut stream = tcp();
    stream.write_all(&size_frame(&Message::new("/osctest/temp", vec![]).encode())).unwrap();
    let mut size_bytes = [0u8; 4];
    stream.read_exact(&mut size_bytes).unwrap();
    let mut packet = vec![0u8; i32::from_be_bytes(size_bytes) as usize];
    stream.read_exact(&mut packet).unwrap();
    assert_eq!(Packet::decode(&packet).unwrap(), Packet::Message(Message::new("/osctest/temp", vec![Argument::Float(41.5)])));
}

#[test]
fn a_silent_connection_is_closed_and_a_subscriber_is_kept() {
    setup();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || crate::server::serve_tcp_with(listener, Duration::from_millis(200)));
    let connect = || {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream
    };
    // silent before its first byte, and silent after it: closed
    assert!(matches!(connect().read(&mut [0u8; 1]), Ok(0)));
    let mut stream = connect();
    stream.write_all(&[0xC0]).unwrap();
    assert!(matches!(stream.read(&mut [0u8; 1]), Ok(0)));
    // a subscriber that only listens stays, and is served after many idle times
    let mut subscriber = connect();
    subscriber.write_all(&slip_frame(&Message::new("/wbs/subscribe", vec![Argument::String("/osctest/nothing".into())]).encode())).unwrap();
    assert!(subscriber.read(&mut [0u8; 4096]).unwrap() > 0, "no /wbs/subscribed");
    std::thread::sleep(Duration::from_millis(700));
    subscriber.write_all(&slip_frame(&Message::new("/wbs/ping", vec![Argument::Int(7)]).encode())).unwrap();
    assert!(subscriber.read(&mut [0u8; 4096]).unwrap() > 0, "the subscriber was closed");
}

#[test]
fn oscquery_over_http_on_the_tcp_port() {
    setup();
    let mut stream = tcp();
    write!(stream, "GET /osctest/temp?VALUE HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    let mut reader = BufReader::new(stream);
    let mut status = String::new();
    reader.read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    let mut rest = String::new();
    reader.read_to_string(&mut rest).unwrap();
    let body = rest.split("\r\n\r\n").nth(1).unwrap();
    assert_eq!(serde_json::from_str::<Value>(body).unwrap(), json!({"VALUE": [41.5]}));
    // a page of another site is refused
    let mut stream = tcp();
    write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://example.com\r\n\r\n").unwrap();
    let mut status = String::new();
    BufReader::new(stream).read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 403"), "{status}");
}

#[test]
fn the_face_tries_and_sends() {
    setup();
    let answer = post(json!({"message": {"address": "/osctest/temp", "args": []}}).as_object().unwrap()).unwrap();
    assert_eq!(answer["replies"][0], json!({"address": "/osctest/temp", "args": [41.5], "text": "41.5"}));
    // SEND: to a device (here a socket of the test), from a socket of its own (its answers are shown, never dispatched)
    let device = UdpSocket::bind("127.0.0.1:0").unwrap();
    device.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let to = device.local_addr().unwrap();
    post(json!({"send": {"host": "127.0.0.1", "port": to.port(), "address": "/1/fader1", "args": [0.5, 3, "x", true]}}).as_object().unwrap()).unwrap();
    let mut buffer = [0u8; 512];
    let (byte_count, from) = device.recv_from(&mut buffer).unwrap();
    assert_ne!(from.port(), port(), "not from the OSC port: an answer must not come in as a command");
    assert_eq!(Packet::decode(&buffer[..byte_count]).unwrap(), Packet::Message(Message::new("/1/fader1", vec![Argument::Float(0.5), Argument::Int(3), Argument::String("x".into()), Argument::True])));
    let rows = monitor("since=0");
    assert!(rows["rows"].as_array().unwrap().iter().any(|row| row["addr"] == "/1/fader1" && row["dir"] == "out"));
    assert!(post(json!({"send": {"host": "127.0.0.1", "port": 0, "address": "/x"}}).as_object().unwrap()).is_err());
}

// ── The port (Tap #72, #74, #76) ────────────────────────────────────────────────────────────────────────────────────

/// Sends raw bytes to the OSC port and gives the whole answer (until the server closes).
fn raw(request: &[u8]) -> String {
    let mut stream = tcp();
    let _ = stream.write_all(request);
    let mut out = Vec::new();
    let _ = stream.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// DNS (Domain Name System) rebinding: a hostile Host gets 403 without an Origin too; the machine's own address still reads (#72).
#[test]
fn a_rebound_host_is_refused() {
    setup();
    let answer = raw(b"GET / HTTP/1.1\r\nHost: rebound.example\r\nConnection: close\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    let answer = raw(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", port()).as_bytes());
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("\"CONTENTS\""), "{answer}");
}

/// A split UTF-8 (Unicode Transformation Format, 8 bits) escape is a 404, not a panic; a 1 mebibyte header line is
/// refused with 431 (#76).
#[test]
fn bad_requests_do_not_hurt() {
    setup();
    let answer = raw("GET /%aé HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n".as_bytes());
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    let mut big = b"GET / HTTP/1.1\r\nX-Big: ".to_vec();
    big.extend(std::iter::repeat_n(b'a', 1 << 20));
    let answer = raw(&big);
    assert!(answer.is_empty() || answer.starts_with("HTTP/1.1 431"), "{answer}");
    // the port still serves
    let answer = raw(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

/// A port taken at the start serves soon after it is freed (#74).
#[test]
fn a_taken_port_serves_when_freed() {
    setup();
    let held = (0..50)
        .find_map(|_| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
            let free_port = listener.local_addr().ok()?.port();
            UdpSocket::bind(("127.0.0.1", free_port)).ok().map(|_| listener)
        })
        .unwrap();
    let held_port = held.local_addr().unwrap().port();
    let binding = listen(held_port, true, Duration::from_millis(50));
    assert!(!binding.serving() && binding.port_taken());
    drop(held);
    let started = std::time::Instant::now();
    while !binding.serving() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(binding.served(), Some((held_port, true)));
    let mut stream = TcpStream::connect(("127.0.0.1", held_port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(stream, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{held_port}\r\nConnection: close\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

/// With WBS_CONTROL_PEERS set, a set or a fire from an address that is not listed is refused, over UDP (User Datagram
/// Protocol) and TCP (Transmission Control Protocol) alike; a read still answers.
#[test]
fn an_unlisted_address_reads_and_does_not_write() {
    setup();
    wbs_common::guard::set_control_peers(Some("192.0.2.10"));
    let unlisted: std::net::SocketAddr = "192.0.2.99:8000".parse().unwrap();
    let before = lock(&MODULE).3;
    for peer in [Peer::Udp(unlisted), Peer::Tcp(u64::MAX, unlisted)] {
        for (address, arguments) in [("/osctest/level", vec![Argument::Float(-7.0)]), ("/osctest/reset", vec![])] {
            let done = tree::dispatch(&peer, &Message::new(address, arguments));
            assert!(done.did.contains("WBS_CONTROL_PEERS"), "{address}: {}", done.did);
        }
        let read = tree::dispatch(&peer, &Message::new("/osctest/temp", vec![]));
        assert_eq!(read.replies, vec![Message::new("/osctest/temp", vec![Argument::Float(41.5)])]);
    }
    assert_eq!(lock(&MODULE).3, before, "nothing was fired");
    for peer in [Peer::Udp("192.0.2.10:8000".parse().unwrap()), Peer::Udp("127.0.0.1:8000".parse().unwrap()), Peer::Xtm] {
        let done = tree::dispatch(&peer, &Message::new("/osctest/reset", vec![]));
        assert!(!done.did.contains("WBS_CONTROL_PEERS"), "{}: {}", peer.text(), done.did);
    }
    wbs_common::guard::set_control_peers(None);
}

#[test]
fn a_flood_of_connections_gets_no_more_than_the_maximum() {
    setup();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || crate::server::serve_tcp(listener));
    let held: Vec<TcpStream> = (0..wbs_common::limit::MAXIMUM_CONNECTIONS).map(|_| TcpStream::connect(address).unwrap()).collect();
    let mut over = TcpStream::connect(address).unwrap();
    over.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert!(matches!(over.read(&mut [0u8; 1]), Ok(0)), "the connection over the maximum stayed open");
    let mut first = &held[0];
    first.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    assert!(first.read(&mut [0u8; 1]).is_err(), "a connection within the maximum was closed");
}

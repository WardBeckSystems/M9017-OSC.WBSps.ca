# M9017 OSC

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M9017 OSC Server** | EVERY PARAMETER AN OSC ADDRESS | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
| **M9017 OSC Try and Send** | ONE MESSAGE, TO THE TREE OR A DEVICE | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
| **M9017 OSC Monitor** | EVERY OSC MESSAGE, IN AND OUT | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

Open Sound Control as one more protocol of the Ward-Beck Audio Tap's tree. The tree is the one that NMOS IS-12, Ember+,
SMPTE ST 2138, SNMP and RPC serve: every control of every module (the Tap's parameter registry). Here each one is an
OSC address. In the XTM: CONTROL → OSC. The number is the port that the server listens on.

The wire follows the specification at [opensoundcontrol.stanford.edu](https://opensoundcontrol.stanford.edu/) (its source,
[CNMAT/OpenSoundControl.org](https://github.com/CNMAT/OpenSoundControl.org), is kept here unchanged as the submodule
`spec/OpenSoundControl.org`): OSC 1.0 (Matt Wright, 2002) and the 1.1 additions (Freed and Schmeder, NIME 2009). The
tests check the bytes against the examples printed in that spec. No code of another OSC library is used.

## How to use

<!-- made:use -->
Open the XTM at [#discovery](https://xtm.wbsps.ca/#discovery). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

**M9017 OSC Server**

1. WATCH PORT. Clients send to this port.
2. PUSH CONTROL to let clients set values.
3. WATCH IN count up when a client sends.

**M9017 OSC Try and Send**

1. PUSH CONTROL on the OSC SERVER.
2. TYPE an address, such as /faders/1/level.
3. TYPE a VALUE.
4. PUSH TRY to set it.
5. TYPE HOST and PORT of a device.
6. PUSH SEND.
7. WATCH OUT count up.

**M9017 OSC Monitor**

1. SET your client to the OSC SERVER PORT.
2. WATCH a new IN line.
3. WATCH the OUT line with the answer.
4. PUSH PAUSE to hold the lines.
5. WATCH the lines stop.
<!-- /made:use -->

## Controls

Three modules make the bucket (web/, CONTROL → OSC). Each one shows M9017; the name at its foot tells them apart.

| Module | What |
|---|---|
| OSC SERVER | CONTROL (lit: clients may set and fire); the port and where it is served; the counts (addresses, in, out, bad, TCP connections, bundles waiting for their time); the subscribers (× drops one); the last events |
| TRY · SEND | ADDRESS and VALUE. TRY runs the message on this console's tree, as a client would, and shows the answers; LIST shows every address that ADDRESS matches. SEND sends it from the Tap's OSC port to a device at HOST : PORT |
| MONITOR | every message in and out, decoded, with what it did (five minutes at most); PAUSE, CLEAR |

## Ins and outs

<!-- made:io -->
M9017: in: data only, no audio; out: data only, no audio.

M9017: in: data only, no audio; out: nothing.
<!-- /made:io -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-osc`](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src)

<details>
<summary>84 public items</summary>

| Public item | What it does |
|---|---|
| `const IMMEDIATELY: u64 = 1` (`osc`) | The time tag that means "at once" (63 zero bits, then a one). |
| `const NTP_UNIX: u64 = 2_208_988_800` (`osc`) | Seconds from 1900-01-01 (NTP, the time tag's epoch) to 1970-01-01 (Unix). |
| `enum Arg` (`osc`) | One argument of a message. |
| `struct Message` (`osc`) | A message: an address (pattern) and its arguments. |
| `struct Bundle` (`osc`) | A bundle: a time tag and its elements, in order. |
| `enum Packet` (`osc`) | What one datagram (or one framed piece of a stream) holds. |
| `fn new(addr: impl Into<String>, args: Vec<Arg>) -> Message` (`osc`, `Message`) | A message to `addr` with `args`. |
| `fn encode(&self) -> Vec<u8>` (`osc`, `Message`) | The message's bytes. |
| `fn tags(&self) -> String` (`osc`, `Message`) | The type tag string (",fi"). |
| `fn encode(&self) -> Vec<u8>` (`osc`, `Packet`) | The packet's bytes. |
| `fn decode(b: &[u8]) -> Result<Packet, String>` (`osc`, `Packet`) | Reads one packet: the whole of `b` (a datagram, or one packet cut from a stream). |
| `fn now_tag() -> u64` (`osc`) | Now as a time tag (seconds since 1900 . fraction). |
| `fn tag_unix(t: u64) -> f64` (`osc`) | A time tag as seconds since 1970 (Unix), fraction kept. |
| `fn slip_frame(p: &[u8]) -> Vec<u8>` (`osc`) | One packet framed with SLIP, as OSC 1.1 sends it on a stream: END, the escaped bytes, END. |
| `fn size_frame(p: &[u8]) -> Vec<u8>` (`osc`) | One packet framed as OSC 1.0 sends it on a stream: its size (int32), then the packet. |
| `struct SlipReader` (`osc`) | Cuts SLIP-framed packets from a stream, bytes as they come. |
| `fn new(max: usize) -> SlipReader` (`osc`, `SlipReader`) | A reader that keeps packets up to `max` bytes. |
| `fn feed(&mut self, bytes: &[u8]) -> Vec<Result<Vec<u8>, String>>` (`osc`, `SlipReader`) | Feeds bytes; gives each packet that they end (an empty frame, END END, is no packet). |
| `fn is_literal(pattern: &str) -> bool` (`osc`) | True when `pattern` has none of the pattern characters (? * [ ] { }) and no `//`: it names one address. |
| `fn matches(pattern: &str, addr: &str) -> bool` (`osc`) | Tells if the address pattern `pattern` matches the address `addr` (both start with '/'). |
| `fn part(p: &[u8], s: &[u8]) -> bool` (`osc`) | One part of a pattern against one part of an address. |
| `fn valid_name(n: &str) -> bool` (`osc`) | A name that a container or method may have: printable ASCII but none of ' ' # * , / ? [ ] { } (OSC 1.0). |
| `fn arg_text(a: &Arg) -> String` (`osc`) | An argument as short text for the monitor ("440", "\"hello\"", "T", "blob 12 bytes"). |
| `fn args_text(args: &[Arg]) -> String` (`osc`) | The arguments as one line of text. |
| `fn arg_json(a: &Arg) -> serde_json::Value` (`osc`) | An argument as JSON (numbers as numbers, T/F as booleans, N as null, strings as text, the rest as text). |
| `fn json_arg(v: &serde_json::Value) -> Arg` (`osc`) | JSON as an argument: a whole number → i (h when it does not fit), any other number → f, true/false → T/F, null → N, text → s, an array → [ ]. |
| `fn plug()` | Plug OSC into the host. |
| `const MAX_PACKET: usize = 65_507` (`server`) | The biggest packet taken (bytes). |
| `const SCHEDULE_MAX: usize = 256` (`server`) | Most bundles waiting for their time. |
| `enum Framing` (`server`) | How a TCP connection frames its packets. |
| `static PACKETS: AtomicU64 = AtomicU64::new(0)` (`server`) | Packets in, bad packets, answers dropped by the rate limit. |
| `static BAD: AtomicU64 = AtomicU64::new(0)` (`server`) | – |
| `static LIMITED: AtomicU64 = AtomicU64::new(0)` (`server`) | – |
| `fn tcp_count() -> usize` (`server`) | How many TCP connections are open. |
| `fn send(peer: &Peer, to: Option<SocketAddr>, bytes: &[u8])` (`server`) | Sends one packet's bytes to `peer` (UDP: at `to`, else at its own address; TCP: on its connection, framed). |
| `fn send_to(to: SocketAddr, m: &Message) -> Result<usize, String>` (`server`) | Sends a message from the Tap's OSC port to any OSC device (the face's SEND): (bytes sent). |
| `fn send_alone(to: SocketAddr, m: &Message) -> Result<(usize, Vec<Message>), String>` (`server`) | Sends `m` to `to` from a socket of its own (not the OSC port), and gives what comes back within 300 ms. |
| `fn packet(peer: &Peer, bytes: &[u8])` (`server`) | One packet taken in: decoded, dispatched now or kept for its time, its answers sent back. |
| `fn run(peer: &Peer, p: Packet, depth: usize)` (`server`) | Runs a packet: a message at once, a bundle now or at its time (`depth`: inside how many bundles). |
| `fn waiting() -> usize` (`server`) | How many bundles wait for their time. |
| `fn serve_udp(s: UdpSocket)` (`server`) | Serves UDP on `s` forever. |
| `fn serve_tcp(l: TcpListener)` (`server`) | Serves TCP on `l` forever: a thread a connection. |
| `const LEASE: u64 = 60` (`subs`) | How long a UDP subscription lasts without a renewal (s). |
| `const MAX: usize = 16` (`subs`) | Most subscribers. |
| `struct Sub` (`subs`) | One subscriber. |
| `fn add(peer: &Peer, pattern: &str, port: Option<u16>) -> Result<u64, String>` (`subs`) | Adds (or renews) the subscription of `peer`: its lease in seconds (0: while connected). |
| `fn remove(peer: &Peer) -> bool` (`subs`) | Ends the subscription of `peer` (a UDP one: also by its address). |
| `fn drop_at(i: usize) -> Option<String>` (`subs`) | Drops subscriber number `i` (the face's DROP). |
| `fn closed(id: u64)` (`subs`) | Ends every subscription of TCP connection `id` (it closed). |
| `fn count() -> usize` (`subs`) | How many are subscribed. |
| `fn json() -> serde_json::Value` (`subs`) | The subscribers for GET /api/osc. |
| `fn bundles(msgs: Vec<Message>) -> Vec<Vec<u8>>` (`subs`) | Packs messages into bundles of at most BUNDLE bytes each (a message bigger than that goes alone). |
| `const PROTOCOL: &str = "WBS OSC 1.0"` (`tree`) | This protocol's name and version (/wbs/version). |
| `const MATCH_MAX: usize = 512` (`tree`) | Most parameters one message may set or read. |
| `const SERVICE: &str = "/wbs/"` (`tree`) | The service's container. |
| `enum Peer` (`tree`) | Who sent a message, for the subscriptions and the log. |
| `fn text(&self) -> String` (`tree`, `Peer`) | The address as text ("10.0.0.5:8000", "XTM"). |
| `fn address(p: &Param) -> String` (`tree`) | A parameter's OSC address. |
| `fn matching(pattern: &str) -> Vec<Entry>` (`tree`) | Each parameter that `pattern` matches (a literal address: that one alone, quickly). |
| `fn modules() -> Vec<String>` (`tree`) | The modules: the first part of every path, in the registry's order. |
| `fn tag(p: &Param) -> char` (`tree`) | The OSC type tag a parameter's value travels as. |
| `fn value_arg(p: &Param, v: &Value) -> Arg` (`tree`) | A value as an argument, by its parameter's kind. |
| `fn truthy(a: &Arg) -> bool` (`tree`) | Is an argument "pressed": 1, 1.0, T, I, a non-empty word that is not off/false/0. |
| `fn arg_value(p: &Param, a: &Arg) -> Result<Value, String>` (`tree`) | An argument as the value of a parameter (its kind's JSON), or why it cannot be. |
| `struct Done` (`tree`) | What one message did, for the monitor: the answers to send back, and a word of what happened. |
| `fn dispatch(peer: &Peer, m: &Message) -> Done` (`tree`) | One message, dispatched: the parameters it reads, sets or fires, or a service method. |
| `fn is_answer(m: &Message) -> bool` (`tree`) | Tells if `m` is an answer of another OSC service (its pong, error, version, list or info reply), not a question. |
| `fn oscquery(path: &str, attr: &str) -> (u16, Value)` (`tree`) | The OSCQuery answer for `path` (and an attribute query, "VALUE", "RANGE" …): (status, JSON). |
| `fn host_info() -> Value` (`tree`) | OSCQuery's HOST_INFO: the name, the OSC port and transports, the attributes this server gives. |
| `const SERVICE_UDP: &str = "_osc._udp.local."` | The Bonjour services. |
| `const SERVICE_JSON: &str = "_oscjson._tcp.local."` | – |
| `fn port() -> u16` | The port number (UDP and TCP): WBS_OSC_PORT, else 9017. |
| `fn quiet() -> bool` | Serve this machine only: the install profile announces nothing, or a dry run (WBS_OSC_LIVE=1: every interface). |
| `fn host_name() -> String` | This machine's name, for OSCQuery and Bonjour. |
| `fn control() -> bool` | CONTROL: sets and fires work only while it is on. |
| `fn set_control(on: bool)` | Turns CONTROL on or off, and keeps it in osc.json. |
| `fn serving() -> Option<(u16, bool)>` | (port, this machine only) while served. |
| `fn port_taken() -> bool` | True while the port is taken by another program (the face says PORT TAKEN). |
| `fn start()` | Binds UDP and TCP on the port and serves each on a thread. |
| `fn devices() -> Vec<wbs_plugin::Device>` | Its device for GET /api/plugins: the server. |
| `fn status() -> Value` | GET /api/osc |
| `fn monitor(query: &str) -> Value` | GET /api/osc/monitor?since=n |
| `fn post_monitor(d: &Map<String, Value>) -> Result<Value, String>` | POST /api/osc/monitor |
| `fn post(d: &Map<String, Value>) -> Result<Value, String>` | POST /api/osc |

</details>

### Face

| Export | File | What it is |
|---|---|---|
| `class OscView` | [web/index.ts](web/index.ts) | The OSC SERVER, TRY · SEND and MONITOR modules. |

`data-*` handles (the code looks for them): `data-osc`, `data-osc-answer`, `data-osc-counts`, `data-osc-drop`, `data-osc-log`, `data-osc-port`, `data-osc-sent`, `data-osc-strip`, `data-osc-subs`, `data-osc-where`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-rack-break`, `data-rack-group`, `data-rack-units`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-osc` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/OSC.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-osc = { path = "../../OSC.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
//! One OSC message made, framed for a stream and read back, with no Tap and no socket; then the address patterns.

use wbs_osc::osc::{self, Arg, Message, Packet, SlipReader};

fn main() {
    // A fader level as a control surface sends it: the address of the parameter, the value as a float32.
    let m = Message::new("/faders/3/level", vec![Arg::Float(-6.5)]);
    let bytes = m.encode();
    assert_eq!(bytes.len(), 24); // "/faders/3/level\0" (16) ",f\0\0" (4) and the float (4)

    // On TCP, OSC 1.1 frames it with SLIP; the reader cuts it out of the stream again.
    let framed = osc::slip_frame(&bytes);
    let back = SlipReader::new(65_536).feed(&framed).remove(0).unwrap();
    assert_eq!(Packet::decode(&back).unwrap(), Packet::Message(m));

    // One pattern, many parameters: the Tap answers each that it matches.
    assert!(osc::matches("/faders/[1-4]/level", "/faders/3/level"));
    assert!(osc::matches("//level", "/faders/3/level")); // OSC 1.1: any number of containers
    println!("{} bytes, framed {}", bytes.len(), framed.len());
}
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-osc
cargo run -p wbs-osc --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-osc` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `OSC.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder. The XTM uses it so (`src/views/discovery-view.ts`):

  ```ts
  import { OscView } from '../../OSC.WBSps.ca/web';
  ```
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs OSC.WBSps.ca
```
<!-- /made:test -->

## The protocol

UDP and TCP on port **9017** (`WBS_OSC_PORT`). On TCP the first byte says the framing: `0xC0` is OSC 1.1 (SLIP),
`GET` is [OSCQuery](https://github.com/Vidvox/OSCQueryProposal) (the tree as JSON), anything else is OSC 1.0 (an int32
size before each packet). The answers go back to the sender, framed as it sent.

Served on every interface, and announced on Bonjour as `_osc._udp` and `_oscjson._tcp`, while the install profile
announces; otherwise on this computer only (127.0.0.1). `WBS_OSC_LIVE=1` serves every interface anyway.

### The tree

Each parameter is a method at `/` + its path (`GET /api/params` lists them all):

| Send | The Tap |
|---|---|
| `/faders/3/level` | answers `/faders/3/level -6.5`: the value |
| `/faders/3/level -12.0` | sets it (CONTROL on) and answers the new value, clamped to its range |
| `/coms/talkback/all/off` | fires the action (CONTROL on): no argument, or a true one (`1`, `1.0`, `T`, `I`). A false one (`0`, `0.0`, `F`, a button let go) does nothing |
| `/faders/[1-8]/on 1` | a pattern: every parameter that it matches (at most 512 set at once); a pattern never fires an action |
| `//level` | OSC 1.1: any number of containers, so every level |

A value goes out as: a bool as `i` 0 or 1, a whole-step number as `i`, any other number as `f`, an option or text as
`s`, no value yet as `N`. A value comes in as any of `i f h d T F s` (an option by its name, or its number from 0).
What goes wrong answers `/wbs/error <address> <why>`.

### The service, under `/wbs`

| Send | Answer |
|---|---|
| `/wbs/ping [any]` | `/wbs/pong [the same]` |
| `/wbs/version` | `/wbs/version "WBS OSC 1.0" "<Tap version>"` |
| `/wbs/control` | `/wbs/control T` or `F` (it is set at the XTM only) |
| `/wbs/list` | `/wbs/list "faders" "coms" …`: the modules |
| `/wbs/list <pattern>` | `/wbs/list <address> …` (32 a message), then `/wbs/list/end <count>` |
| `/wbs/info <address>` | `/wbs/info <address> <label> <kind> <r\|w\|rw\|fire> <tag> [min max unit \| options…]` |
| `/wbs/subscribe [pattern] [port]` | `/wbs/subscribed <pattern> <seconds>`. Every change that the pattern matches (default `//*`) is sent to you. UDP: to your address (or `port` of it) for 60 s, so send it again to keep it. TCP: while connected. At most 16 |
| `/wbs/unsubscribe` | `/wbs/unsubscribed` |

### Bundles and time tags

A bundle's messages run in their order. A bundle whose time tag is later than now waits until then (at most 256 wait,
at most an hour ahead), as OSC 1.0 says. Changes to a subscriber go out in bundles of at most 1200 bytes, at once.

### Try it

```sh
# python-osc: read a fader
python3 -c 'from pythonosc.udp_client import SimpleUDPClient as C; C("127.0.0.1", 9017).send_message("/faders/1/level", [])'
# liblo's tools
oscsend localhost 9017 /wbs/list s "/faders/1/*"
# OSCQuery
curl -s localhost:9017/faders/1/level
curl -s 'localhost:9017/?HOST_INFO'
```

## The server (rust/, crate `wbs-osc`)

| File | What |
|---|---|
| `osc.rs` | the wire: every type tag of the spec (`i f s b h t d S c r m T F N I [ ]`), bundles, time tags, SLIP and size framing, address patterns (`? * [] [!] {}` and `//`) |
| `tree.rs` | the address space: the parameter registry as OSC methods, the `/wbs` service, OSCQuery's JSON |
| `server.rs` | UDP and TCP on one port, the framing, OSCQuery on HTTP (only Ward-Beck pages and pages of this computer may read it from a browser), bundles kept for their time, at most 256 kB a second of answers to one address |
| `subs.rs` | the subscribers and the thread that sends them the changes |
| `lib.rs` | CONTROL (kept in `osc.json` beside the log), the monitor, `/api/osc` |

## Licence

Apache 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). The OSC specification and its examples are © the
contributors to opensoundcontrol.org, CC BY 4.0.

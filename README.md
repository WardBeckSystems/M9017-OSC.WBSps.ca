# M9017 OSC

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### M9017 OSC Server, Try and Send, Monitor

```mermaid
flowchart LR
    M9017__udp(["UDP 9017"])
    M9017__tcp(["TCP 9017"])
    M9017__decode["OSC DECODE"]
    M9017__later["BUNDLE SCHEDULE"]
    M9017__try(["TRY"])
    M9017__dispatch["ADDRESS DISPATCH"]
    M9017__access{{"CONTROL ACCESS"}}
    M9017__registry[("PARAMETER REGISTRY")]
    M9017__subscribers>"SUBSCRIBERS"]
    M9017__oscquery["OSCQUERY JSON"]
    M9017__reply(["REPLIES AND EVENTS"])
    M9017__send(["SEND TO A DEVICE"])
    M9017__monitor>"MONITOR ROWS"]
    M9017__announce(["BONJOUR"])
    M9017__udp --> M9017__decode
    M9017__tcp --> M9017__decode
    M9017__decode --> M9017__later
    M9017__later --> M9017__dispatch
    M9017__decode --> M9017__dispatch
    M9017__try --> M9017__dispatch
    M9017__dispatch --> M9017__access
    M9017__access --> M9017__registry
    M9017__registry --> M9017__dispatch
    M9017__dispatch --> M9017__reply
    M9017__tcp --> M9017__oscquery
    M9017__registry --> M9017__oscquery
    M9017__registry --> M9017__subscribers
    M9017__subscribers --> M9017__reply
    M9017__dispatch --> M9017__monitor
    M9017__reply --> M9017__monitor
    M9017__send --> M9017__monitor
    M9017__dispatch -.-> M9017__subscribers
    M9017__udp -.-> M9017__announce
```

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M9017 OSC Server** | EVERY PARAMETER AN OSC ADDRESS | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
| **M9017 OSC Try and Send** | ONE MESSAGE, TO THE TREE OR A DEVICE | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
| **M9017 OSC Monitor** | EVERY OSC MESSAGE, IN AND OUT | [#discovery](https://xtm.wbsps.ca/#discovery) | new module | [wbs-osc](https://github.com/WardBeckSystems/M9017-OSC.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

Open Sound Control as one more protocol of the Ward-Beck Audio Tap's tree. The tree is the one that NMOS IS-12, Ember+,
SMPTE ST 2138, SNMP and RPC serve: every control of every module (the Tap's parameter registry). Here each one is an
OSC address. In the XTM: NMOS → OSC. The number is the port that the server listens on.

The wire follows the specification at [opensoundcontrol.stanford.edu](https://opensoundcontrol.stanford.edu/) (its source,
[CNMAT/OpenSoundControl.org](https://github.com/CNMAT/OpenSoundControl.org), is kept here unchanged as the submodule
`spec/OpenSoundControl.org`): OSC 1.0 (Matt Wright, 2002) and the 1.1 additions (Freed and Schmeder, NIME 2009). The
tests check the bytes against the examples printed in that spec. No code of another OSC library is used.

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

- M9017 OSC Server
- M9017 OSC Try and Send
- M9017 OSC Monitor

### M9017 OSC Server

#### What it is for

This module lets OSC controllers work the console. OSC (Open Sound Control) is a simple protocol that many tablets, lighting desks and show programs use. Each parameter of the Audio Tap has an OSC address, such as /faders/1/level.

#### How it works

The Audio Tap listens on port 9017, on UDP (User Datagram Protocol) and TCP (Transmission Control Protocol). An address without a value reads the parameter. An address with a value sets it, and the Tap answers the new value. A client that sends /wbs/subscribe gets each change. A read address also works in a web browser, at http://\<computer>:9017.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **CONTROL** | Permits clients to set values and fire actions. When it is off, they can only read. It starts on. |
| 2 | **PORT** | Shows the port that clients send to: 9017. SHUT means that the port is not open. |
| 3 | **Network line** | Shows the protocols, and THE NETWORK or THIS COMPUTER ONLY. BONJOUR means that the server announces itself. |
| 4 | **Counts** | ADDRESSES is the number of parameters. IN and OUT count the messages. BAD counts the messages with errors. TCP counts the connections. LATER counts the bundles that wait for their time. |
| 5 | **SUBSCRIBERS** | Lists each client that gets changes: its address, its pattern, the number sent and the seconds left. |
| 6 | **×** | On each subscriber. Stops the changes to that client. |
| 7 | **Event lines** | Show the last six events of the server. |

#### How to connect an OSC controller

1. Read PORT.
2. Set the address of this computer and that port in the controller.
3. Push CONTROL until it lights.
4. Send /faders/1/level with a value in dB from the controller.
5. Look at IN and OUT.

**Result:** IN and OUT count up, and fader 1 moves.

#### How to send each change back to a controller

1. Send /wbs/subscribe from the controller, with a pattern such as /faders/\*/level.
2. Look for its line in SUBSCRIBERS.
3. Move a fader on the console.
4. Send /wbs/subscribe again before 60 s are over.

**Result:** The controller follows the console. On TCP it stays subscribed while it is connected.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The PORT line shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap on this computer. If you do not have it, push the NO TAP screen to download it. |
| The module shows NOT SERVED: THE PORT IS TAKEN. | Another program on this computer uses port 9017. | Stop that program, or start the Tap with another port in WBS\_OSC\_PORT. |
| IN counts up, but the console does not move. | CONTROL is off, or the address is wrong. | Push CONTROL until it lights. Then read the reason in MONITOR. |
| IN does not count up. | The messages do not reach this computer. | Test the address in the controller. If the line shows THIS COMPUTER ONLY, install the Tap with a profile that announces. |

#### Good to know

- There is room for 16 subscribers and 32 TCP connections.

### M9017 OSC Try and Send

#### What it is for

This module sends one OSC message by hand. Use it to find the correct address before you program a controller, or to test another OSC device.

#### How it works

TRY gives the message to this console, exactly as if a client had sent it, and shows the answer. SEND gives the same message to another device on the network. LIST shows which addresses exist.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **ADDRESS** | The OSC address. It starts at /faders/1/level. A pattern can stand for many addresses: \* is any text, and \[1-4\] is one of four characters. |
| 2 | **VALUE** | The value or values, with a space between them. Leave it empty to read. Use true, false, a number or text. |
| 3 | **TRY** | Runs the message on this console. Enter in ADDRESS or VALUE does the same. |
| 4 | **LIST** | Shows each address that ADDRESS matches, 300 lines at most, and their number. |
| 5 | **Answer screen** | Shows the answers, and then what the message did. An error is marked. |
| 6 | **HOST** | The address of the other device. |
| 7 | **PORT** | The OSC port of the other device, 1 to 65535. |
| 8 | **SEND** | Sends ADDRESS and VALUE to that device. |
| 9 | **Result line** | Shows how many bytes went to which device, or the error. |

#### How to find the address of a control

1. Type a pattern in ADDRESS, such as /faders/1/\*.
2. Push LIST.
3. Read the addresses on the answer screen.
4. Type one of them in ADDRESS and leave VALUE empty.
5. Push TRY.

**Result:** The answer screen shows the address and its value now.

#### How to set a value by hand

1. Make sure that CONTROL is lit in OSC SERVER.
2. Type the address in ADDRESS.
3. Type the value in VALUE.
4. Push TRY.

**Result:** The answer shows the new value, and the console moves.

#### How to test another OSC device

1. Type the address that the device knows in ADDRESS.
2. Type its value in VALUE.
3. Type HOST and PORT of the device.
4. Push SEND.

**Result:** The result line shows SENT, and the device acts.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| The answer is “no such address”. | The address has an error, or that module is not in this Tap. | Push LIST with a shorter address, such as /faders/\*. |
| The answer says that CONTROL is off. | OSC is read only. | Push CONTROL in OSC SERVER until it lights. |
| The result line shows HOST AND PORT FIRST. | HOST is empty, or PORT is not a correct number. | Type both, and push SEND again. |
| SENT shows, but the device does nothing. | UDP gives no receipt. The port or address is wrong for that device. | Read the OSC port and the addresses in the manual of the device. |

### M9017 OSC Monitor

#### What it is for

This module shows each OSC message that comes in and goes out. Use it to see what a controller really sends, and why a message has no effect.

#### How it works

The Audio Tap writes down each message with its time, its address, its values and what it did. It keeps 5 min at most. The newest line is at the bottom, and the list follows it while you are at the end.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **PAUSE** | Stops the list, so that you can read it. The key lights. Push it again to continue. |
| 2 | **CLEAR** | Empties the list. |
| 3 | **Message list** | Shows the time, IN or OUT, the address, the values and the effect of each message. An error is marked. Hold the pointer on a line to read who sent it. |

#### How to find out why a controller does not work

1. Push CLEAR.
2. Move one control on the controller.
3. Look for a new IN line.
4. Read the effect at the end of the line.
5. Correct the address or the value in the controller.

**Result:** The line shows set 1, and an OUT line shows the new value.

#### How to copy an address from a controller

1. Move the control on the controller.
2. Push PAUSE.
3. Read the address on the IN line.
4. Push PAUSE again.

**Result:** You know the exact address and value that the controller sends.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| No IN line comes. | The controller sends to a different address or port. | Set the address of this computer and the port of OSC SERVER in the controller. |
| The list does not move. | PAUSE is lit. | Push PAUSE. |
| A line says “no such address”. | The controller uses the addresses of another product. | Find the correct address with LIST in TRY · SEND, and type it in the controller. |
<!-- /made:manual -->

## How to use

<!-- made:use -->
Open the XTM at [#discovery](https://xtm.wbsps.ca/#discovery). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

**M9017 OSC Server**

1. WATCH PORT. Clients send to this port.
2. WATCH CONTROL: lit lets clients set.
3. WATCH IN count up when a client sends.

**M9017 OSC Try and Send**

1. WATCH CONTROL lit on OSC SERVER.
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

Three modules make the bucket (web/, NMOS → OSC). Each one shows M9017; the name at its foot tells them apart.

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
| `const NTP_UNIX: u64 = 2_208_988_800` (`osc`) | Seconds from 1900-01-01 (NTP (Network Time Protocol), the time tag's epoch) to 1970-01-01 (Unix). |
| `enum Argument` (`osc`) | One argument of a message. |
| `struct Message` (`osc`) | A message: an address (pattern) and its arguments. |
| `struct Bundle` (`osc`) | A bundle: a time tag and its elements, in order. |
| `enum Packet` (`osc`) | What one datagram (or one framed piece of a stream) holds. |
| `fn new(address: impl Into<String>, arguments: Vec<Argument>) -> Message` (`osc`, `Message`) | A message to `address` with `arguments`. |
| `fn encode(&self) -> Vec<u8>` (`osc`, `Message`) | The message's bytes. |
| `fn tags(&self) -> String` (`osc`, `Message`) | The type tag string (",fi"). |
| `fn encode(&self) -> Vec<u8>` (`osc`, `Packet`) | The packet's bytes. |
| `fn decode(bytes: &[u8]) -> Result<Packet, String>` (`osc`, `Packet`) | Reads one packet: the whole of `bytes` (a datagram, or one packet cut from a stream). |
| `fn now_tag() -> u64` (`osc`) | Now as a time tag (seconds since 1900 . fraction). |
| `fn tag_unix(time_tag: u64) -> f64` (`osc`) | A time tag as seconds since 1970 (Unix), fraction kept. |
| `fn slip_frame(packet: &[u8]) -> Vec<u8>` (`osc`) | One packet framed with SLIP, as OSC 1.1 sends it on a stream: END, the escaped bytes, END. |
| `fn size_frame(packet: &[u8]) -> Vec<u8>` (`osc`) | One packet framed as OSC 1.0 sends it on a stream: its size (int32), then the packet. |
| `struct SlipReader` (`osc`) | Cuts SLIP-framed packets from a stream, bytes as they come. |
| `fn new(maximum: usize) -> SlipReader` (`osc`, `SlipReader`) | A reader that keeps packets up to `maximum` bytes. |
| `fn feed(&mut self, bytes: &[u8]) -> Vec<Result<Vec<u8>, String>>` (`osc`, `SlipReader`) | Feeds bytes; gives each packet that they end (an empty frame, END END, is no packet). |
| `fn is_literal(pattern: &str) -> bool` (`osc`) | True when `pattern` has none of the pattern characters (? * [ ] { }) and no `//`: it names one address. |
| `fn matches(pattern: &str, address: &str) -> bool` (`osc`) | Tells if the address pattern `pattern` matches the address `address` (both start with '/'). |
| `fn part(pattern: &[u8], text: &[u8]) -> bool` (`osc`) | One part of a pattern against one part of an address. |
| `fn valid_name(name: &str) -> bool` (`osc`) | A name that a container or method may have: printable ASCII but none of ' ' # * , / ? [ ] { } (OSC 1.0). |
| `fn argument_text(argument: &Argument) -> String` (`osc`) | An argument as short text for the monitor ("440", "\"hello\"", "T", "blob 12 bytes"). |
| `fn arguments_text(arguments: &[Argument]) -> String` (`osc`) | The arguments as one line of text. |
| `fn argument_json(argument: &Argument) -> serde_json::Value` (`osc`) | An argument as JSON (JavaScript Object Notation): numbers as numbers, T/F as booleans, N as null, strings as text, the rest as text. |
| `fn json_argument(value: &serde_json::Value) -> Argument` (`osc`) | JSON as an argument: a whole number → i (h when it does not fit), any other number → f, true/false → T/F, null → N, text → s, an array → [ ]. |
| `fn plug()` | Plug OSC into the host. |
| `const MAXIMUM_PACKET: usize = 65_507` (`server`) | The biggest packet taken (bytes). |
| `const SCHEDULE_MAXIMUM: usize = 256` (`server`) | Most bundles waiting for their time. |
| `enum Framing` (`server`) | How a TCP connection frames its packets. |
| `static PACKETS: AtomicU64 = AtomicU64::new(0)` (`server`) | Packets in, bad packets, answers dropped by the rate limit. |
| `static BAD: AtomicU64 = AtomicU64::new(0)` (`server`) | – |
| `static LIMITED: AtomicU64 = AtomicU64::new(0)` (`server`) | – |
| `fn tcp_count() -> usize` (`server`) | How many TCP connections are open. |
| `fn send(peer: &Peer, to: Option<SocketAddr>, bytes: &[u8])` (`server`) | Sends one packet's bytes to `peer` (UDP: at `to`, else at its own address; TCP: on its connection, framed). |
| `fn send_to(to: SocketAddr, message: &Message) -> Result<usize, String>` (`server`) | Sends a message from the Tap's OSC port to any OSC device (the face's SEND): (bytes sent). |
| `fn send_alone(to: SocketAddr, message: &Message) -> Result<(usize, Vec<Message>), String>` (`server`) | Sends `message` to `to` from a socket of its own (not the OSC port), and gives what comes back within 300 milliseconds. |
| `fn packet(peer: &Peer, bytes: &[u8])` (`server`) | One packet taken in: decoded, dispatched now or kept for its time, its answers sent back. |
| `fn run(peer: &Peer, packet: Packet, depth: usize)` (`server`) | Runs a packet: a message at once, a bundle now or at its time (`depth`: inside how many bundles). |
| `fn waiting() -> usize` (`server`) | How many bundles wait for their time. |
| `fn serve_udp(socket: UdpSocket)` (`server`) | Serves UDP on `socket` forever. |
| `fn serve_tcp(listener: TcpListener)` (`server`) | Serves TCP on `listener` forever: a thread a connection. |
| `const LEASE: u64 = 60` (`subs`) | How long a UDP subscription lasts without a renewal (seconds). |
| `const MAXIMUM: usize = 16` (`subs`) | Most subscribers. |
| `struct Subscriber` (`subs`) | One subscriber. |
| `fn add(peer: &Peer, pattern: &str, port: Option<u16>) -> Result<u64, String>` (`subs`) | Adds (or renews) the subscription of `peer`: its lease in seconds (0: while connected). |
| `fn remove(peer: &Peer) -> bool` (`subs`) | Ends the subscription of `peer` (a UDP one: also by its address). |
| `fn drop_at(subscriber_index: usize) -> Option<String>` (`subs`) | Drops subscriber number `subscriber_index` (the face's DROP). |
| `fn closed(identifier: u64)` (`subs`) | Ends every subscription of TCP connection `identifier` (it closed). |
| `fn count() -> usize` (`subs`) | How many are subscribed. |
| `fn json() -> serde_json::Value` (`subs`) | The subscribers for GET /api/osc. |
| `fn bundles(messages: Vec<Message>) -> Vec<Vec<u8>>` (`subs`) | Packs messages into bundles of at most BUNDLE bytes each (a message bigger than that goes alone). |
| `const PROTOCOL: &str = "WBS OSC 1.0"` (`tree`) | This protocol's name and version (/wbs/version). |
| `const MATCH_MAXIMUM: usize = 512` (`tree`) | Most parameters one message may set or read. |
| `const SERVICE: &str = "/wbs/"` (`tree`) | The service's container. |
| `enum Peer` (`tree`) | Who sent a message, for the subscriptions and the log. |
| `fn text(&self) -> String` (`tree`, `Peer`) | The address as text ("10.0.0.5:8000", "XTM"). |
| `fn address(parameter: &Param) -> String` (`tree`) | A parameter's OSC address. |
| `fn matching(pattern: &str) -> Vec<Entry>` (`tree`) | Each parameter that `pattern` matches (a literal address: that one alone, quickly). |
| `fn modules() -> Vec<String>` (`tree`) | The modules: the first part of every path, in the registry's order. |
| `fn tag(parameter: &Param) -> char` (`tree`) | The OSC type tag a parameter's value travels as. |
| `fn value_argument(parameter: &Param, value: &Value) -> Argument` (`tree`) | A value as an argument, by its parameter's kind. |
| `fn truthy(argument: &Argument) -> bool` (`tree`) | Is an argument "pressed": 1, 1.0, T, I, a non-empty word that is not off/false/0. |
| `fn argument_value(parameter: &Param, argument: &Argument) -> Result<Value, String>` (`tree`) | An argument as the value of a parameter (its kind's JSON (JavaScript Object Notation)), or why it cannot be. |
| `struct Done` (`tree`) | What one message did, for the monitor: the answers to send back, and a word of what happened. |
| `fn dispatch(peer: &Peer, message: &Message) -> Done` (`tree`) | One message, dispatched: the parameters it reads, sets or fires, or a service method. |
| `fn is_answer(message: &Message) -> bool` (`tree`) | Tells if `message` is an answer of another OSC service (its pong, error, version, list or information reply), not a question. |
| `fn oscquery(path: &str, attribute: &str) -> (u16, Value)` (`tree`) | The OSCQuery answer for `path` (and an attribute query, "VALUE", "RANGE" …): (status, JSON). |
| `fn host_information() -> Value` (`tree`) | OSCQuery's HOST_INFO: the name, the OSC port and transports, the attributes this server gives. |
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
| `fn post_monitor(request: &Map<String, Value>) -> Result<Value, String>` | POST /api/osc/monitor |
| `fn post(request: &Map<String, Value>) -> Result<Value, String>` | POST /api/osc |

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
//! One OSC (Open Sound Control) message made, framed for a stream and read back, with no Tap and no socket; then the address patterns.

use wbs_osc::osc::{self, Argument, Message, Packet, SlipReader};

fn main() {
    // A fader level as a control surface sends it: the address of the parameter, the value as a float32.
    let message = Message::new("/faders/3/level", vec![Argument::Float(-6.5)]);
    let bytes = message.encode();
    assert_eq!(bytes.len(), 24); // "/faders/3/level\0" (16) ",f\0\0" (4) and the float (4)

    // On TCP (Transmission Control Protocol), OSC 1.1 frames it with SLIP; the reader cuts it out of the stream again.
    let framed = osc::slip_frame(&bytes);
    let back = SlipReader::new(65_536).feed(&framed).remove(0).unwrap();
    assert_eq!(Packet::decode(&back).unwrap(), Packet::Message(message));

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

At most 32 TCP connections at a time; the next is closed. A connection that sends nothing for 10 minutes is closed,
unless it is subscribed. A connection that takes no bytes for 2 s is closed.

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

## HTTP API (application programming interface)

The Tap answers on `http://localhost:8467`. The face uses these routes. A POST body is JSON (JavaScript Object
Notation).

| Route | What it does |
|---|---|
| `GET /api/osc` | Gives the server's state |
| `GET /api/osc/monitor?since=<n>` | Gives the monitor rows after row `n` |
| `POST /api/osc` | Sets CONTROL, drops a subscriber, runs a message or sends a message |
| `POST /api/osc/monitor` | Pauses or clears the monitor |

`GET /api/osc` gives:

```
{port, serving, port_taken, local_only, control, protocol, addresses, packets, bad, limited, in, out, waiting, tcp,
 subscribers, announced: [<name>], events: [{t, msg}]}
```

`GET /api/osc/monitor` gives `{rows: [{n, t, dir, peer, addr, args, did}], next, paused, now}`. `dir` is `in` or `out`.
Without `since`, the answer has the last 200 rows.

`POST /api/osc` takes one of these bodies:

| Body | What the Tap does | Answer |
|---|---|---|
| `{"control": true}` | Sets CONTROL and keeps it in `osc.json`. CONTROL is on by default | The state |
| `{"drop": 0}` | Drops the subscriber with this index | The state |
| `{"message": {"address": "/faders/1/level", "args": [-10]}}` | Runs the message on this Tap, as a client does (TRY) | `{did, replies}` |
| `{"send": {"host": "192.0.2.10", "port": 9000, "address": "/ping", "args": []}}` | Sends the message to a device (SEND) | `{sent, to, replies}` |

One reply is `{address, args, text}`. SEND waits 300 ms for replies.

`POST /api/osc/monitor` takes `{"pause": true}` or `{"clear": true}`. It answers `{next, paused, rows: []}`.

```sh
curl -s localhost:8467/api/osc -d '{"message":{"address":"/wbs/ping","args":[1]}}'
```

## MIDI 2.0

The profile is a draft: [midi/README.md](midi/README.md) and [midi/profile.json](midi/profile.json). It has one
parameter, `osc/control`. MIDI means Musical Instrument Digital Interface.

## Install

This module is part of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap). You do not
install it alone.

1. Install the Tap. On Linux:

   ```sh
   curl -LO https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap/releases/latest/download/ward-beck-audio-tap-linux.tar.gz
   tar xzf ward-beck-audio-tap-linux.tar.gz
   cd ward-beck-audio-tap-linux
   bash install.sh
   ```

2. Or build the Tap from source:

   ```sh
   git clone --recursive https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
   linux/run.sh       # build and run
   linux/install.sh   # install your build as a user service
   ```

3. Make sure that the Tap answers: `curl -s localhost:8467/api/osc`.
4. Open <https://xtm.wbsps.ca>. The face is part of the XTM.

The Linux build is the proven build. The Windows and macOS builds are developer previews. The Full node install profile opens UDP
(User Datagram Protocol) and TCP (Transmission Control Protocol) port 9017 in the firewall.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Apache 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). The OSC specification and its examples are © the
contributors to opensoundcontrol.org, CC BY 4.0.

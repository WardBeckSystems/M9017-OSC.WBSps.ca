# M9017 OSC

<!-- made:top -->
<!-- /made:top -->

Open Sound Control as one more protocol of the Ward-Beck Audio Tap's tree. The tree is the one that NMOS IS-12, Ember+,
SMPTE ST 2138, SNMP and RPC serve: every control of every module (the Tap's parameter registry). Here each one is an
OSC address. In the XTM: CONTROL → OSC. The number is the port that the server listens on.

The wire follows the specification at [opensoundcontrol.org](https://opensoundcontrol.org) (its source,
[CNMAT/OpenSoundControl.org](https://github.com/CNMAT/OpenSoundControl.org), is kept here unchanged as the submodule
`spec/OpenSoundControl.org`): OSC 1.0 (Matt Wright, 2002) and the 1.1 additions (Freed and Schmeder, NIME 2009). The
tests check the bytes against the examples printed in that spec. No code of another OSC library is used.

## Front

<!-- made:front -->
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<!-- /made:bucket -->

## Its board

<!-- made:board -->
<!-- /made:board -->

## How to use

<!-- made:use -->
<!-- /made:use -->

## Controls

Three modules make the bucket (web/, CONTROL → OSC). Each one shows M9017; the name at its foot tells them apart.

| Module | What |
|---|---|
| OSC SERVER | CONTROL (lit: clients may set and fire); the port and where it is served; the counts (addresses, in, out, bad, TCP connections, bundles waiting for their time); the subscribers (× drops one); the last events |
| TRY · SEND | ADDRESS and VALUE. TRY runs the message on this console's tree, as a client would, and shows the answers; LIST shows every address that ADDRESS matches. SEND sends it from the Tap's OSC port to a device at HOST : PORT |
| MONITOR | every message in and out, decoded, with what it did (five minutes at most); PAUSE, CLEAR |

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

## Ins and outs

<!-- made:io -->
<!-- /made:io -->

## API

<!-- made:api -->
<!-- /made:api -->

## Parameters

<!-- made:params -->
<!-- /made:params -->

## Hooks and handles

<!-- made:hooks -->
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
<!-- /made:build -->

## Reuse it

<!-- made:reuse -->
<!-- /made:reuse -->

## Test

<!-- made:test -->
<!-- /made:test -->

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

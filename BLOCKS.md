# Block diagrams: OSC.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## M9017 OSC Server, Try and Send, Monitor

Read from: [rust/src/lib.rs](rust/src/lib.rs), [rust/src/plugin.rs](rust/src/plugin.rs), [rust/src/server.rs](rust/src/server.rs), [rust/src/osc.rs](rust/src/osc.rs), [rust/src/tree.rs](rust/src/tree.rs), [rust/src/subs.rs](rust/src/subs.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| UDP 9017 | input | One packet a datagram up to 65507 bytes; loopback only unless the profile opens the network | – |
| TCP 9017 | input | First byte picks OSC 1.1 SLIP, OSC 1.0 size frames or HTTP; limited connections, idle ones closed unless subscribed | – |
| OSC DECODE | processor | Messages and bundles; a refused packet answers /wbs/error | – |
| BUNDLE SCHEDULE | delay | A future time tag waits: at most 256 bundles, at most 1 hour ahead | – |
| TRY | input | POST /api/osc message: dispatched as if a client sent it | – |
| ADDRESS DISPATCH | processor | '/' plus the parameter path, patterns with //; at most 512 parameters set or read; /wbs service methods | – |
| CONTROL ACCESS | switch | Sets and fires need CONTROL on and a sender WBS_CONTROL_PEERS allows; no token | `osc/control` |
| PARAMETER REGISTRY | store | The Tap's parameters: read, set, fired | – |
| SUBSCRIBERS | detector | Changes read every 50 ms for at most 16 patterns; a UDP lease lasts 60 s | – |
| OSCQUERY JSON | processor | GET of the tree and HOST_INFO over HTTP, Tap web-origin guard | – |
| REPLIES AND EVENTS | output | Bundles of at most 1200 bytes; UDP held to 256 KiB a second per non-loopback address | – |
| SEND TO A DEVICE | output | POST send: own socket, answers within 300 ms shown, never dispatched | – |
| MONITOR ROWS | meter | At most 2000 rows and 5 minutes; first look gets 200 | – |
| BONJOUR | output | _osc._udp and _oscjson._tcp when served on the network | – |

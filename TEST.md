# Test: OSC

## Automated

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

From the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs OSC.WBSps.ca
```

It runs [test/module-test.json](test/module-test.json): links, `cargo test -p wbs-osc`, the XTM headless (the OSC
SERVER, TRY · SEND and MONITOR modules in NMOS → OSC), and `GET /api/osc` and `GET /api/osc/monitor` when the Tap
answers.

`cargo test -p wbs-osc` covers:

- The spec's examples byte for byte (`/oscillator/4/frequency 440.0`, `/foo 1000 -1 "hello" 1.234 5.678`, OSC-strings,
  type tag strings); with `spec/OpenSoundControl.org` checked out (`git submodule update --init`), the hex dumps are
  read from the spec page itself.
- Every type tag both ways, nested arrays and bundles; bad packets refused (never a panic), bundles nested too deep.
- Address patterns as the spec says (`?`, `*`, `[1-2]`, `[!0-4]`, `{a,b}`) and OSC 1.1's `//`; SLIP across reads and
  its escapes; time tags.
- A test module's parameters as addresses: read, set (only with CONTROL; clamped; bool, number, option by name or
  number), fire (a press, not a release), patterns, read only; the `/wbs` service; OSCQuery's tree.
- The sockets: UDP (an answer, an error, a bundle), a bundle that waits half a second for its time, a subscriber that
  hears a change, TCP with SLIP and size-framed, OSCQuery on HTTP (and a page of another site refused), the face's TRY
  and SEND.

## By hand

1. NMOS → OSC. The three modules show M9017 at the top right. OSC SERVER reads `PORT 9017` and
   `UDP · TCP SLIP · OSCQUERY · …`.
2. TRY · SEND: ADDRESS `/faders/1/level`, VALUE empty, TRY: the level shows. MONITOR: an IN row (`read 1`) and an OUT
   row.
3. CONTROL lit, VALUE `-10`, TRY: FADERS CH 1 moves to −10 dB. CONTROL off, again: `CONTROL is off: OSC is read only`.
4. From another computer's OSC app (TouchOSC, Open Stage Control, QLab, a DAW), with the Tap's profile announcing:
   send `/wbs/subscribe /faders/*/level`, then move a fader in the XTM: the app's fader follows. OSC SERVER lists the
   subscriber; × drops it.
5. `curl -s localhost:9017/?HOST_INFO`: the server's name and `"OSC_PORT": 9017`.
6. An OSCQuery browser (or `dns-sd -B _oscjson._tcp`) finds `WBS OSC <host>` while the profile announces.

Last test by hand: not recorded.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

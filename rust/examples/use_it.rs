// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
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

// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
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

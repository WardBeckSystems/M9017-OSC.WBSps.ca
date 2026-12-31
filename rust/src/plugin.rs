// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! OSC (Open Sound Control) plugs in /api/osc (the face's) and /api/osc/monitor (every message in and out), and starts its server on :9017.

use wbs_plugin::reply::loads_object;
use wbs_plugin::{json_reply, Plugin, RouteResult};

struct Osc;

impl Plugin for Osc {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "osc"
    }
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    fn start(&self) {
        crate::start();
    }
    fn get(&self, path: &str, query: &str) -> Option<RouteResult> {
        match path {
            "/api/osc" => Some(Ok(json_reply(&crate::status()))),
            "/api/osc/monitor" => Some(Ok(json_reply(&crate::monitor(query)))),
            _ => None,
        }
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/osc" => Some(loads_object(body).and_then(|request| crate::post(&request)).map(|answer| json_reply(&answer))),
            "/api/osc/monitor" => Some(loads_object(body).and_then(|request| crate::post_monitor(&request)).map(|answer| json_reply(&answer))),
            _ => None,
        }
    }
}

/// Plug OSC into the host.
pub fn plug() {
    wbs_plugin::register(&Osc);
    wbs_plugin::params::declare(params());
}

/// Its own parameter: CONTROL (read here; set only from the face or /api/osc, never over OSC itself).
pub fn params() -> Vec<wbs_plugin::params::Parameter> {
    use wbs_plugin::params::Parameter;
    vec![Parameter::boolean("osc", "osc/control", "OSC · CONTROL").read("/api/osc", "/control")]
}

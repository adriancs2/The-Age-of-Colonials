//! Wasm stand-in for `api.rs` (the native control API).
//!
//! The real `api.rs` spawns an OS thread and binds a `TcpListener` so an external tool (the MCP
//! bridge, automated tests) can drive the battle over HTTP. Neither threads nor raw TCP sockets
//! exist on `wasm32-unknown-unknown`, so this module keeps the same public shape (`Request`,
//! `start`) but never spawns anything and never produces a request: the browser build simply runs
//! with no remote control, exactly as if no client had ever connected.
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

pub struct Request {
    pub path: String,
    pub params: HashMap<String, String>,
    pub reply: Sender<String>,
}

impl Request {
    pub fn f(&self, k: &str) -> Option<f32> {
        self.params.get(k).and_then(|v| v.parse().ok())
    }
    pub fn s(&self, k: &str) -> Option<&str> {
        self.params.get(k).map(|s| s.as_str())
    }
}

/// No-op on wasm: returns a receiver that never yields (the sender is dropped immediately).
pub fn start(_port: u16) -> Receiver<Request> {
    let (_tx, rx) = channel::<Request>();
    rx
}

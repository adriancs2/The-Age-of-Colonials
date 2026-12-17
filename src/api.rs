//! Tiny local HTTP control API for automated testing (no dependencies).
//! Listens on 127.0.0.1:7878. All endpoints are GET with query params; responses are JSON.
//!
//!   /state                         -> general position, tile, selected, moving, path, camera
//!   /click?x=&y=&button=left|right -> simulated mouse click at screen px
//!   /select?on=1|0                 -> set selection directly
//!   /move?gx=&gy=                  -> order the General to grid tile (gx, gy)
//!   /camera?x=&y=&zoom=            -> centre camera on grid point, optional zoom
//!   /tile?gx=&gy=                  -> terrain at tile
//!   /grid_to_screen?gx=&gy=        -> screen px of a grid point
//!   /screenshot?path=shot.png      -> save the next frame as PNG
//!   /wait?frames=N                 -> reply after N frames have been rendered
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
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

pub fn start(port: u16) -> Receiver<Request> {
    let (tx, rx) = channel::<Request>();
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("control API disabled: {e}");
                return;
            }
        };
        println!("control API on http://127.0.0.1:{port}");
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    return;
                }
                // drain headers
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).map(|n| n == 0).unwrap_or(true) || h == "\r\n" {
                        break;
                    }
                }
                let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (path, query) = target.split_once('?').unwrap_or((&target, ""));
                let params = query
                    .split('&')
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| (k.to_string(), v.replace("%2F", "/").replace("%5C", "\\").replace("%3A", ":")))
                    .collect();
                let (rtx, rrx) = channel();
                let body = if tx.send(Request { path: path.to_string(), params, reply: rtx }).is_ok() {
                    rrx.recv_timeout(std::time::Duration::from_secs(30))
                        .unwrap_or_else(|_| "{\"error\":\"timeout\"}".into())
                } else {
                    "{\"error\":\"game closed\"}".into()
                };
                let mut s = &stream;
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            });
        }
    });
    rx
}

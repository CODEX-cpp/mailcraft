// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Loopback clients without the key cannot occupy an unbounded number of workers, nor keep the
//! owner's own connections out: the real control port and the real hand-over.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::control_server::serve_on;
use crate::single_instance::{Guard, Start, start, start_within};

/// More idle connections than a listener has places.
const IDLE: usize = 40;
const KEY: &str = "synthetic-key";

fn connect(port: u16) -> TcpStream {
    let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    client
}

fn closed_by_server(client: &mut TcpStream) -> bool {
    match client.read(&mut [0; 64]) {
        Ok(0) => true,
        Err(error) => matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted),
        // (A refusal, and then the end.)
        Ok(_) => closed_by_server(client),
    }
}

fn control() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = serve_on(listener, egui::Context::default(), KEY.into(), Duration::from_secs(30), false);
    std::thread::spawn(move || {
        for request in requests {
            let _ = request.reply.send(json!({"ok": true, "result": {}}));
        }
    });
    port
}

fn ask(client: &mut TcpStream) -> Value {
    writeln!(client, "{}", json!({"id": 1, "key": KEY, "method": "mailbox.inspect"})).unwrap();
    let mut answer = String::new();
    let _ = BufReader::new(client).read_line(&mut answer);
    serde_json::from_str(&answer).unwrap_or_default()
}

/// A window on a mailbox of its own, and the port it listens on.
fn window(name: &str) -> (PathBuf, Guard, u16) {
    let folder = std::env::temp_dir().join(format!("mailcraft-loopback-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mailbox = folder.join("synthetic.mailcraft");
    let Start::First(guard, _) = start(&mailbox, &[]) else { panic!("could not start the synthetic mailbox instance") };
    let port = told_port(&mailbox);
    (mailbox, guard, port)
}

fn told_port(mailbox: &Path) -> u16 {
    let info: Value = serde_json::from_slice(&std::fs::read(mailbox.with_file_name("synthetic.mailcraft.instance")).unwrap()).unwrap();
    u16::try_from(info["port"].as_u64().unwrap()).unwrap()
}

#[test]
fn the_control_port_sends_the_longest_idle_away_and_serves_the_owner() {
    let port = control();
    // The owner's own, which has shown the key: it keeps its place whatever comes after it.
    let mut owner = connect(port);
    assert_eq!(ask(&mut owner)["ok"], true);
    let mut idle: Vec<_> = (0..IDLE).map(|_| connect(port)).collect();
    assert!(closed_by_server(&mut idle[0]), "the longest idle one stayed");
    assert_eq!(ask(&mut connect(port))["ok"], true, "a new connection with the key is served");
    assert_eq!(ask(&mut owner)["ok"], true, "the owner's first connection is still there");
}

#[test]
fn a_later_start_gets_through_idle_connections_that_keep_coming_back() {
    let (mailbox, guard, port) = window("idle");
    let stop = Arc::new(AtomicBool::new(false));
    // Somebody without the key who holds more connections than there are places, and opens one again
    // whenever one is closed.
    let crowd = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut idle: Vec<TcpStream> = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                idle.retain(|c| {
                    let _ = c.set_nonblocking(true);
                    let mut c = c;
                    matches!(c.read(&mut [0; 64]), Err(e) if e.kind() == ErrorKind::WouldBlock)
                });
                while idle.len() < IDLE {
                    idle.push(TcpStream::connect(("127.0.0.1", port)).unwrap());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    std::thread::sleep(Duration::from_millis(300));
    let link = "mailto:maya@lumen.example";
    let started = start_within(&mailbox, &[link.into()], Duration::from_secs(4));
    stop.store(true, Ordering::Relaxed);
    crowd.join().unwrap();
    assert!(matches!(started, Start::Handed), "the later start did not get through");
    assert_eq!(guard.handed_over().map(|h| h.open), Some(vec![link.to_string()]));
    guard.close();
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}

/// The time for a later start's line is for all of it, not for each byte.
#[test]
fn a_line_that_comes_byte_by_byte_does_not_keep_its_place() {
    let (mailbox, guard, port) = window("drip");
    let mut slow = connect(port);
    let began = Instant::now();
    while slow.write_all(b" ").is_ok() && began.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(began.elapsed() < Duration::from_secs(8), "still open after {:?}", began.elapsed());
    guard.close();
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Unauthenticated loopback clients cannot occupy an unbounded number of workers.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const PENDING_LIMIT: usize = 32;

fn idle_clients(port: u16) -> Vec<TcpStream> {
    let clients: Vec<_> = (0..PENDING_LIMIT).map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(500));
    clients
}

fn closed_by_server(mut client: TcpStream) -> bool {
    client.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    match client.read(&mut [0]) {
        Ok(0) => true,
        Err(error) if error.kind() == ErrorKind::ConnectionReset => true,
        _ => false,
    }
}

fn answered_after_a_slot_frees(port: u16) -> bool {
    for _ in 0..20 {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        if client.write_all(b"{}\n").is_ok() && matches!(client.read(&mut [0; 1]), Ok(1)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn control_server_rejects_clients_beyond_its_pending_limit() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let _requests = crate::control_server::serve_on(listener, egui::Context::default(), "synthetic-key".into(), Duration::from_secs(30), false);
    let mut idle = idle_clients(port);
    let extra = TcpStream::connect(("127.0.0.1", port)).unwrap();
    assert!(closed_by_server(extra), "excess control client stayed connected");
    drop(idle.pop());
    assert!(answered_after_a_slot_frees(port), "control listener did not reuse a freed slot");
}

#[test]
fn single_instance_rejects_clients_beyond_its_pending_limit() {
    let folder = std::env::temp_dir().join(format!("mailcraft-pending-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mailbox = folder.join("synthetic.mailcraft");
    let crate::single_instance::Start::First(guard, _) = crate::single_instance::start(&mailbox, &[]) else {
        panic!("could not start the synthetic mailbox instance");
    };
    let info: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join("synthetic.mailcraft.instance")).unwrap()).unwrap();
    let port = u16::try_from(info["port"].as_u64().unwrap()).unwrap();
    let mut idle = idle_clients(port);
    let extra = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let closed = closed_by_server(extra);
    drop(idle.pop());
    let answered = answered_after_a_slot_frees(port);
    guard.close();
    drop(guard);
    std::fs::remove_dir_all(folder).unwrap();
    assert!(closed, "excess instance client stayed connected");
    assert!(answered, "instance listener did not reuse a freed slot");
}

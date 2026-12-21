// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// A lock file of this test's own, so that a real run of the tests on this machine is not waited on.
fn lock_named(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("mailcraft-xtask-alone-{}-{name}.lock", std::process::id()))
}

#[test]
fn nobody_else_holding_it_is_no_wait() {
    let path = lock_named("free");
    let held = hold(&path, || panic!("waited for nobody")).unwrap();
    drop(held);
    // Let go of, it is had again at once.
    hold(&path, || panic!("waited for a lock let go of")).unwrap();
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_second_holder_waits_for_the_first_to_let_go() {
    let path = lock_named("taken");
    let first = hold(&path, || panic!("waited for nobody")).unwrap();
    let (said, heard) = mpsc::channel();
    let second = {
        let path = path.clone();
        std::thread::spawn(move || {
            let waiting = said.clone();
            let held = hold(&path, move || waiting.send("waiting").unwrap()).unwrap();
            said.send("holding").unwrap();
            drop(held);
        })
    };
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)), Ok("waiting"));
    // Not while the first holds it.
    assert!(heard.recv_timeout(Duration::from_millis(300)).is_err());
    drop(first);
    assert_eq!(heard.recv_timeout(Duration::from_secs(30)), Ok("holding"));
    second.join().unwrap();
    let _ = std::fs::remove_file(&path);
}

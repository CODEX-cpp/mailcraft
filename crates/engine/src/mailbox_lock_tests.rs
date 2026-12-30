// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::mailbox_lock::{Taken, beside, lock, lock_path, share};

#[test]
fn a_held_mailbox_is_taken_until_the_lock_is_dropped() {
    let dir = std::env::temp_dir().join(format!("mailcraft-lock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mailbox = dir.join("m.mailcraft");
    let held = lock(&mailbox).unwrap();
    assert!(held.is_some());
    assert_eq!(lock(&mailbox).unwrap_err(), Taken);
    drop(held);
    assert!(lock(&mailbox).unwrap().is_some(), "let go of with the file");
    assert_eq!(beside(&mailbox, "lock"), dir.join("m.mailcraft.lock"));
    #[cfg(unix)]
    {
        // Two names of one mailbox share one lock.
        let alias = dir.join("alias.mailcraft");
        std::fs::write(&mailbox, b"").unwrap();
        std::os::unix::fs::symlink(&mailbox, &alias).unwrap();
        let held = lock(&mailbox).unwrap();
        assert_eq!(lock(&alias).unwrap_err(), Taken);
        drop(held);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn work_beside_a_mailbox_shares_the_lock_this_program_has_and_no_others() {
    let dir = std::env::temp_dir().join(format!("mailcraft-lock-share-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mailbox = dir.join("m.mailcraft");
    // Held here: shared, and held for as long as either is.
    let held = lock(&mailbox).unwrap();
    let shared = share(&mailbox).unwrap();
    assert!(shared.is_some());
    drop(held);
    assert_eq!(lock(&mailbox).unwrap_err(), Taken);
    drop(shared);
    // Taken for that work alone: who opens the mailbox meanwhile gets it, once.
    let lent = share(&mailbox).unwrap();
    let held = lock(&mailbox).unwrap();
    assert!(held.is_some());
    assert_eq!(lock(&mailbox).unwrap_err(), Taken);
    drop((lent, held));
    // Another program's.
    let other = std::fs::OpenOptions::new().write(true).open(lock_path(&mailbox)).unwrap();
    other.try_lock().unwrap();
    assert_eq!(share(&mailbox).unwrap_err(), Taken);
    drop(other);
    assert!(share(&mailbox).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a folder somebody else can write, a link left at the lock's name (GHSA-44wv-w45c-prf4): no
/// file is made where it leads, and none there is locked. The link goes, and a lock file of its own takes
/// its place, so that the mailbox is guarded.
#[cfg(unix)]
#[test]
fn a_link_at_the_locks_name_is_not_followed() {
    let dir = std::env::temp_dir().join(format!("mailcraft-lock-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mailbox = dir.join("m.mailcraft");
    let (missing, theirs) = (dir.join("not-there"), dir.join("notes.txt"));
    std::fs::write(&theirs, b"the owner's own notes").unwrap();
    for target in [&missing, &theirs] {
        std::os::unix::fs::symlink(target, lock_path(&mailbox)).unwrap();
        let held = lock(&mailbox).unwrap();
        assert!(held.is_some() && share(&mailbox).unwrap().is_some());
        assert!(std::fs::symlink_metadata(lock_path(&mailbox)).unwrap().is_file());
        assert!(!missing.exists(), "nothing is made where the link leads");
        assert!(std::fs::File::open(&theirs).unwrap().try_lock().is_ok(), "nor locked");
        assert_eq!(std::fs::read(&theirs).unwrap(), b"the owner's own notes");
        drop(held);
        std::fs::remove_file(lock_path(&mailbox)).unwrap();
    }
    assert!(lock(&mailbox).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

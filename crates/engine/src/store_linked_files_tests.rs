// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Only a plain file of a mailbox's own is opened beside it: with a link in the place of any of them, what
//! it leads to stays as it is, nothing is made where it leads nowhere, and the mailbox opens and saves.

use super::*;

const THEIRS: &str = "Host somewhere\n  User ada\n";

/// A link at `at` to a file of somebody else's, or (`there` false) to nothing. `None` where this user
/// may make none.
fn linked(t: &Temp, at: &Path, there: bool) -> Option<PathBuf> {
    let theirs = t.0.join("theirs.txt");
    let _ = fs::remove_file(&theirs);
    if there {
        fs::write(&theirs, THEIRS).unwrap();
    }
    let _ = fs::remove_file(at);
    link(&theirs, at).then_some(theirs)
}

#[track_caller]
fn untouched(theirs: &Path, there: bool, why: &str) {
    assert_eq!(fs::read_to_string(theirs).ok().as_deref(), there.then_some(THEIRS), "{why}");
}

/// The one way a file beside a mailbox is opened.
#[test]
fn a_file_is_opened_when_it_is_a_plain_one() {
    let t = Temp::new("own-file");
    let at = t.0.join("own");
    assert_eq!(open_own(&at, |o| o.write(true)).unwrap_err().kind(), std::io::ErrorKind::NotFound);
    open_own(&at, |o| o.append(true).create(true)).unwrap().write_all(b"one").unwrap();
    open_own(&at, |o| o.append(true)).unwrap().write_all(b" two").unwrap();
    assert_eq!(std::io::read_to_string(open_own(&at, |o| o.read(true)).unwrap()).unwrap(), "one two");
    let dir = t.0.join("folder");
    fs::create_dir(&dir).unwrap();
    assert!(open_own(&dir, |o| o.read(true)).is_err());
    for there in [true, false] {
        let Some(theirs) = linked(&t, &at, there) else { return };
        assert!(open_own(&at, |o| o.read(true)).is_err());
        assert!(open_own(&at, |o| o.write(true)).is_err());
        assert!(open_own(&at, |o| o.write(true).create(true).truncate(true)).is_err());
        assert!(open_own(&at, |o| o.append(true).create(true)).is_err());
        untouched(&theirs, there, "opened");
    }
}

/// With a link where a change of encryption is noted, the mailbox opens and saves, and the change counts
/// as one that can't be told.
#[test]
fn a_change_of_encryption_is_noted_in_a_file_of_its_own() {
    for (sealed, there) in [(false, true), (false, false), (true, true), (true, false)] {
        let why = format!("sealed: {sealed}, there: {there}");
        let t = Temp::new(&format!("own-marker-{sealed}-{there}"));
        let path = t.file();
        let mut mb = secret_mailbox(3);
        save(&path, &mb).unwrap();
        let key = Sealed::new();
        if sealed {
            key.encrypt(&path);
        }
        let _ = fs::create_dir(beside(&path, if sealed { PLAIN } else { seal::FOLDER }));
        let marker = beside(&path, convert::CONVERTING);
        let Some(theirs) = linked(&t, &marker, there) else { return };
        convert::look_beside(&path);
        untouched(&theirs, there, &why);
        assert!(convert::is_marker_broken(&path) && convert::left_alone(&path), "{why}");
        assert_eq!(open(&path).unwrap().mailbox.messages.len(), mb.messages.len(), "{why}");
        let id = *mb.messages.keys().next().unwrap();
        mb.messages.remove(&id);
        save(&path, &mb).unwrap();
        assert_eq!(open(&path).unwrap().mailbox.messages.len(), mb.messages.len(), "{why}");
        convert::look_beside(&path);
        untouched(&theirs, there, &why);
        // Its owner is rid of it by what the window offers.
        convert::set_aside(&path).unwrap();
        assert!(!convert::unfinished(&path), "{why}");
        untouched(&theirs, there, &why);
    }
}

/// The copy kept before the format changes, where a file can't have two names.
#[test]
fn the_copy_before_a_new_format_is_a_file_of_its_own() {
    for there in [true, false] {
        let t = Temp::new(&format!("own-before-{there}"));
        let path = t.file();
        fs::write(&path, "a mailbox").unwrap();
        let (part, kept) = (t.0.join("part"), t.0.join("kept"));
        let Some(theirs) = linked(&t, &part, there) else { return };
        crate::store_before::copy(&path, &part, &kept).unwrap();
        untouched(&theirs, there, "copied");
        assert_eq!(fs::read_to_string(&kept).unwrap(), "a mailbox");
        assert!(fs::symlink_metadata(&kept).unwrap().is_file() && fs::symlink_metadata(&part).is_err());
    }
}

/// A mailbox with a link in its lock's place opens without a lock, as where there are none.
#[test]
fn the_lock_is_a_file_of_its_own() {
    for there in [true, false] {
        let t = Temp::new(&format!("own-lock-{there}"));
        let at = crate::mailbox_lock::lock_path(&t.file());
        let Some(theirs) = linked(&t, &at, there) else { return };
        assert!(matches!(crate::mailbox_lock::lock(&t.file()), Ok(None)));
        untouched(&theirs, there, "locked");
    }
}

/// The mailbox file is added to when it is still a file, not a link put there since it was looked at.
#[test]
fn a_save_adds_to_the_mailbox_file_itself() {
    let t = Temp::new("own-mailbox");
    let Some(theirs) = linked(&t, &t.file(), true) else { return };
    assert!(append(&t.file(), THEIRS.len() as u64, b"more").is_err());
    untouched(&theirs, true, "added to");
}

/// What a run that stopped half way left of the documents goes the next time, however the mailbox is opened.
#[test]
fn what_was_brought_half_way_goes_when_the_mailbox_is_opened() {
    for sealed in [false, true] {
        let t = Temp::new(&format!("own-bringing-{sealed}"));
        let path = t.file();
        save(&path, &secret_mailbox(2)).unwrap();
        let key = Sealed::new();
        if sealed {
            key.encrypt(&path);
        }
        for end in [PLAIN_DAV, SEALED_DAV] {
            let left = beside(&beside(&path, end), ".bringing").join("5");
            fs::create_dir_all(&left).unwrap();
            fs::write(left.join("a".repeat(64)), "half").unwrap();
        }
        crate::dav_raw::bring(&path, &path, vault_of(&path).unwrap().as_deref());
        for end in [PLAIN_DAV, SEALED_DAV] {
            assert!(!beside(&beside(&path, end), ".bringing").exists(), "sealed: {sealed}, {end}");
        }
    }
}

/// A save that fails for a folder of content that is elsewhere says which folder, not which content.
#[test]
fn a_save_names_the_folder_of_content_in_the_way() {
    let t = Temp::new("own-named");
    let path = t.file();
    let elsewhere = t.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    for n in 0..=255u8 {
        fs::write(elsewhere.join(format!("{n:02x}")), "theirs").unwrap();
    }
    if !link(&elsewhere, &blob_dir(&path)) {
        return;
    }
    let said = save(&path, &secret_mailbox(3)).unwrap_err();
    assert!(said.contains(&format!("{}: ", blob_dir(&path).display())) && !said.contains("content file"), "{said}");
}

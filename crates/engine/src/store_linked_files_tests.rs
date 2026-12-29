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
    can_link(&theirs, at).then_some(theirs)
}

/// [`link`]; where this user may make none, that is said, past what the test runner keeps to itself: the
/// test then shows nothing.
fn can_link(target: &Path, at: &Path) -> bool {
    let made = link(target, at);
    if !made {
        let _ = writeln!(std::io::stderr(), "NOT TESTED: {} (this user can't make a link to a file)", std::thread::current().name().unwrap_or("?"));
    }
    made
}

/// Another name for the file `target` (a hard link).
fn named_too(target: &Path, at: &Path) {
    let _ = fs::remove_file(at);
    fs::hard_link(target, at).unwrap();
}

/// Everything under `dir`, but for the mailbox's own files (`mailbox.mailcraft…`).
fn around(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let ours = dir.join("mailbox.mailcraft").to_string_lossy().into_owned();
    // (A link that leads nowhere has no bytes to read, and is one of those left out.)
    let others = files(dir).into_iter().map(|(f, _)| f).filter(|f| !f.to_string_lossy().starts_with(&ours));
    others.filter(|f| f.extension().is_none_or(|x| x != "lock")).map(|f| (f.clone(), fs::read(&f).unwrap())).collect()
}

/// Change something in `mb` that a save adds to the file.
fn touch(mb: &mut Mailbox) {
    let id = *mb.messages.keys().next().unwrap();
    let m = std::sync::Arc::make_mut(mb.messages.get_mut(&id).unwrap());
    m.read = !m.read;
}

const ELSEWHERE: &str = "now leads to another place, so nothing was written there";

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
        let old = [crate::io::INDEX_MAGIC.as_slice(), &3u32.to_le_bytes(), &[0; 4]].concat();
        fs::write(&path, &old).unwrap();
        let Some(theirs) = linked(&t, &beside(&path, ".before-0.21.0.part"), there) else { return };
        crate::store_before::ONE_NAME.set(true);
        let kept = crate::store_before::keep_before_newer_format(&path, 4, "0.21.0").unwrap().unwrap();
        crate::store_before::ONE_NAME.set(false);
        untouched(&theirs, there, "copied");
        assert!(fs::read(&kept).unwrap() == old && fs::symlink_metadata(&kept).unwrap().is_file());
        assert!(fs::symlink_metadata(beside(&path, ".before-0.21.0.part")).is_err());
    }
}

/// A link in the lock's place goes itself, and the lock is a new file: what it led to stays, and is asked
/// first, for a MailCraft before this one locks it.
#[test]
fn the_lock_is_a_file_of_its_own() {
    use crate::mailbox_lock::{Taken, lock, lock_path};
    for there in [true, false] {
        let t = Temp::new(&format!("own-lock-{there}"));
        let at = lock_path(&t.file());
        let Some(theirs) = linked(&t, &at, there) else { return };
        if there {
            let other = fs::File::open(&theirs).unwrap();
            other.lock().unwrap();
            assert_eq!(lock(&t.file()).unwrap_err(), Taken);
            assert!(fs::symlink_metadata(&at).unwrap().file_type().is_symlink());
        }
        let held = lock(&t.file()).unwrap();
        assert!(held.is_some() && fs::symlink_metadata(&at).unwrap().is_file());
        assert_eq!(lock(&t.file()).unwrap_err(), Taken);
        untouched(&theirs, there, "locked");
    }
}

/// With a link put in the place of the open mailbox's file, nothing is written where it leads, however often
/// it is saved; the mailbox can be kept elsewhere, whole; and it is saved again once its file is back.
#[test]
fn an_open_mailbox_is_never_written_where_its_name_leads_by_then() {
    for (first, to) in [(false, "a file"), (false, "a mailbox"), (false, "nothing"), (true, "a file"), (true, "a mailbox")] {
        let why = format!("saved first: {first}, to {to}");
        let t = Temp::new(&format!("own-swap-{first}-{}", to.len()));
        let path = t.file();
        let mut mb = secret_mailbox(6);
        save(&path, &mb).unwrap();
        if !first {
            end_session_for_test(&path);
            mb = open(&path).unwrap().mailbox;
        }
        let theirs = t.0.join("theirs.mailcraft");
        match to {
            "a file" => fs::write(&theirs, THEIRS).unwrap(),
            "a mailbox" => drop(save(&theirs, &secret_mailbox(3)).unwrap()),
            _ => {}
        }
        let away = t.0.join("mailbox.mailcraft.away");
        fs::rename(&path, &away).unwrap();
        if !can_link(&theirs, &path) {
            return;
        }
        let before = around(&t.0);
        for _ in 0..3 {
            touch(&mut mb);
            let said = save(&path, &mb).unwrap_err();
            assert!(said.contains(ELSEWHERE), "{why}: {said}");
            assert!(sweep(&path, Duration::ZERO).is_err(), "{why}: what its file names can't be told");
        }
        assert!(around(&t.0) == before, "{why}");
        // Kept elsewhere, it is whole.
        let new = t.0.join("new.mailcraft");
        copy_content(&path, &new, &mb).unwrap();
        save(&new, &mb).unwrap();
        let mut whole = open(&new).unwrap();
        load_all(&new, &mut whole.mailbox).unwrap();
        assert!(whole.unavailable == 0 && whole.mailbox.messages.len() == mb.messages.len(), "{why}");
        // Its file is back: saved there again.
        fs::remove_file(&path).unwrap();
        fs::rename(&away, &path).unwrap();
        save(&path, &mb).unwrap();
        assert_eq!(open(&path).unwrap().mailbox.messages.len(), mb.messages.len(), "{why}");
        assert!(around(&t.0).iter().filter(|(f, _)| f.starts_with(&theirs)).eq(before.iter().filter(|(f, _)| f.starts_with(&theirs))), "{why}");
    }
}

/// An encrypted mailbox stays known as one, with its own key, whatever its name leads to by then: kept elsewhere
/// it is encrypted as it was, and whole.
#[test]
fn an_encrypted_mailbox_whose_name_leads_elsewhere_stays_encrypted() {
    for (through, to) in [(false, "a file"), (false, "another encrypted"), (false, "nothing"), (true, "a file"), (true, "another encrypted")] {
        let why = format!("through a link: {through}, to {to}");
        let t = Temp::new(&format!("own-sealed-{through}-{}", to.len()));
        let (real, by) = (t.0.join("disk").join("real.mailcraft"), t.file());
        fs::create_dir(t.0.join("disk")).unwrap();
        let path = if through { by.clone() } else { real.clone() };
        save(&real, &secret_mailbox(5)).unwrap();
        let (key, other) = (Sealed::new(), Sealed::new());
        key.encrypt(&real);
        if through && !can_link(&real, &by) {
            return;
        }
        let mut mb = open(&path).unwrap().mailbox;
        let theirs = t.0.join("theirs.mailcraft");
        match to {
            "a file" => fs::write(&theirs, THEIRS).unwrap(),
            "another encrypted" => {
                save(&theirs, &secret_mailbox(2)).unwrap();
                other.encrypt(&theirs);
            }
            _ => {}
        }
        // (Its content is beside the file, not beside the link.)
        fs::rename(&path, t.0.join("away")).unwrap();
        if !can_link(&theirs, &path) {
            return;
        }
        touch(&mut mb);
        assert!(save(&path, &mb).unwrap_err().contains(ELSEWHERE), "{why}");
        let dir = t.0.join("kept");
        fs::create_dir(&dir).unwrap();
        let new = dir.join("new.mailcraft");
        keep_sealed(&path, &new).unwrap();
        copy_content(&path, &new, &mb).unwrap();
        chosen_anew(&new);
        save(&new, &mb).unwrap();
        assert_eq!(sealed_id(&new).unwrap(), Some(key.id), "{why}");
        clear_cache();
        let mut whole = open(&new).unwrap();
        load_all(&new, &mut whole.mailbox).unwrap();
        assert!(whole.unavailable == 0 && whole.mailbox.messages.len() == mb.messages.len(), "{why}");
        assert_nothing_in_the_clear(&dir, &whole.mailbox);
    }
}

/// A mailbox opened through a link is saved where that led, also when another program or a save of ours put a
/// new file there, or it is gone for a moment; not where the link leads later, nor in the link's own place.
#[test]
fn a_mailbox_opened_through_a_link_stays_where_the_link_led() {
    let t = Temp::new("own-through");
    let (by, dir) = (t.0.join("by.mailcraft"), t.0.join("disk"));
    fs::create_dir(&dir).unwrap();
    let real = dir.join("real.mailcraft");
    save(&real, &secret_mailbox(4)).unwrap();
    if !can_link(&real, &by) {
        return;
    }
    let mut mb = open(&by).unwrap().mailbox;
    let is_link = || fs::symlink_metadata(&by).unwrap().file_type().is_symlink();
    let mut saved = |why: &str| {
        touch(&mut mb);
        save(&by, &mb).unwrap();
        assert!(is_link() && fs::symlink_metadata(&real).unwrap().is_file(), "{why}");
        assert!(open(&real).unwrap().mailbox.messages.values().next().unwrap().read == mb.messages.values().next().unwrap().read, "{why}");
        mb.clone()
    };
    saved("as it is");
    let copy = dir.join("copy");
    fs::copy(&real, &copy).unwrap();
    fs::rename(&copy, &real).unwrap();
    saved("a new file, the same bytes");
    fs::remove_file(&real).unwrap();
    let mut mb = saved("gone for a moment");
    // The link leads elsewhere, or a file is in its place.
    let theirs = t.0.join("theirs.txt");
    fs::write(&theirs, THEIRS).unwrap();
    fs::remove_file(&by).unwrap();
    assert!(can_link(&theirs, &by));
    touch(&mut mb);
    assert!(save(&by, &mb).unwrap_err().contains(ELSEWHERE));
    untouched(&theirs, true, "another link");
    fs::remove_file(&by).unwrap();
    fs::write(&by, THEIRS).unwrap();
    assert!(save(&by, &mb).unwrap_err().contains(ELSEWHERE));
    untouched(&by, true, "a file in the link's place");
    // Opened again on purpose, it is where the link leads now.
    let other = dir.join("other.mailcraft");
    save(&other, &secret_mailbox(2)).unwrap();
    fs::remove_file(&by).unwrap();
    assert!(can_link(&other, &by));
    let mut mb = open(&by).unwrap().mailbox;
    touch(&mut mb);
    save(&by, &mb).unwrap();
    assert_eq!(open(&other).unwrap().mailbox.messages.len(), mb.messages.len());
}

/// A look into what is at its path by then, to say what opening it would do, doesn't move the open mailbox there.
#[test]
fn a_look_into_a_file_moves_no_open_mailbox() {
    let t = Temp::new("own-look");
    let path = t.file();
    save(&path, &secret_mailbox(4)).unwrap();
    let mut mb = open(&path).unwrap().mailbox;
    let theirs = t.0.join("theirs.mailcraft");
    save(&theirs, &secret_mailbox(2)).unwrap();
    fs::rename(&path, t.0.join("mailbox.mailcraft.away")).unwrap();
    if !can_link(&theirs, &path) {
        return;
    }
    let before = around(&t.0);
    crate::cmd::file::servers_in(&serde_json::json!({"path": path.to_string_lossy()}));
    let _ = crate::io::open_path(&path);
    touch(&mut mb);
    assert!(save(&path, &mb).unwrap_err().contains(ELSEWHERE));
    assert!(around(&t.0) == before);
}

/// The folder the mailbox is in, exchanged for a link to another that has a mailbox of that name.
#[test]
fn a_mailbox_isn_t_written_into_another_folder_that_took_its_own_s_place() {
    let t = Temp::new("own-parent");
    let (dir, theirs) = (t.0.join("mail"), t.0.join("theirs"));
    for (dir, count) in [(&dir, 4), (&theirs, 2)] {
        fs::create_dir(dir).unwrap();
        save(&dir.join("m.mailcraft"), &secret_mailbox(count)).unwrap();
    }
    let path = dir.join("m.mailcraft");
    let mut mb = open(&path).unwrap().mailbox;
    let before = snapshot(&theirs);
    fs::rename(&dir, t.0.join("away")).unwrap();
    if !can_link(&theirs, &dir) {
        return;
    }
    touch(&mut mb);
    assert!(save(&path, &mb).unwrap_err().contains(ELSEWHERE));
    assert!(snapshot(&theirs) == before);
}

/// A link put there while a save is under way: neither that save nor the next writes where it leads.
#[test]
fn a_save_adds_to_the_mailbox_file_itself() {
    let t = Temp::new("own-append");
    let path = t.file();
    let mut mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let theirs = t.0.join("theirs.mailcraft");
    save(&theirs, &secret_mailbox(2)).unwrap();
    let before = around(&t.0);
    if !can_link(&theirs, &t.0.join("probe")) {
        return;
    }
    fs::remove_file(t.0.join("probe")).unwrap();
    let (at, to) = (path.clone(), theirs.clone());
    BEFORE_APPEND.set(Some(Box::new(move || {
        fs::remove_file(&at).unwrap();
        assert!(link(&to, &at));
    })));
    touch(&mut mb);
    assert!(save(&path, &mb).is_err());
    assert!(BEFORE_APPEND.take().is_none(), "it was added to");
    assert!(save(&path, &mb).unwrap_err().contains(ELSEWHERE));
    assert!(around(&t.0) == before);
}

/// What another program wrote into the mailbox file is kept beside it before it is written over, also when
/// that is only found as the save writes, and when the save that found it fails.
#[test]
fn what_another_program_wrote_is_kept_whenever_it_is_found() {
    let kept = |path: &Path| -> Vec<PathBuf> { kept_aside(path, &[CHANGED]) };
    let meanwhile = |path: &Path| fs::OpenOptions::new().append(true).open(path).unwrap().write_all(b"written meanwhile").unwrap();
    // Found as it is added to.
    let t = Temp::new("own-meanwhile");
    let path = t.file();
    let mut mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let at = path.clone();
    BEFORE_APPEND.set(Some(Box::new(move || meanwhile(&at))));
    touch(&mut mb);
    assert!(save(&path, &mb).unwrap_err().contains("changed while it was being saved"));
    assert!(kept(&path).is_empty());
    save(&path, &mb).unwrap();
    let copies = kept(&path);
    assert!(copies.len() == 1 && fs::read(&copies[0]).unwrap().ends_with(b"written meanwhile"), "{copies:?}");
    touch(&mut mb);
    save(&path, &mb).unwrap();
    assert_eq!(kept(&path).len(), 1, "once");
    assert_eq!(open(&path).unwrap().mailbox.messages.len(), mb.messages.len());
    // Found by a save that then fails.
    let t = Temp::new("own-meanwhile-fails");
    let path = t.file();
    save(&path, &mb).unwrap();
    meanwhile(&path);
    let (dir, away) = (blob_dir(&path), t.0.join("away"));
    fs::rename(&dir, &away).unwrap();
    fs::write(&dir, "in the way").unwrap();
    mb.messages.values_mut().for_each(|m| std::sync::Arc::make_mut(m).body.text = "new words ".repeat(2_000));
    assert!(save(&path, &mb).is_err());
    fs::remove_file(&dir).unwrap();
    fs::rename(&away, &dir).unwrap();
    save(&path, &mb).unwrap();
    let copies = kept(&path);
    assert!(copies.len() == 1 && fs::read(&copies[0]).unwrap().ends_with(b"written meanwhile"), "{copies:?}");
}

/// A file that has another name as well is somebody else's too: the note of a change of encryption is read and
/// written in none, and header lines go into a new pack.
#[cfg(unix)]
#[test]
fn a_file_with_another_name_is_not_written_into() {
    let t = Temp::new("own-names");
    let path = t.file();
    let mut mb = with_exchange_headers(4);
    save(&path, &mb).unwrap();
    let theirs = t.0.join("theirs.txt");
    fs::write(&theirs, THEIRS).unwrap();
    fs::create_dir(beside(&path, seal::FOLDER)).unwrap();
    named_too(&theirs, &beside(&path, convert::CONVERTING));
    convert::look_beside(&path);
    untouched(&theirs, true, "noted");
    assert!(convert::is_marker_broken(&path) && convert::left_alone(&path));
    // A pack.
    let dir = blob_dir(&path);
    let n = pack::current(&dir).unwrap();
    let pack = pack::on_disk(&dir).into_iter().find(|(m, _)| *m == n).unwrap().1;
    let theirs = t.0.join("theirs.pack");
    named_too(&pack, &theirs);
    let before = fs::read(&theirs).unwrap();
    let more = with_exchange_headers(9);
    for (id, m) in &more.messages {
        if !mb.messages.contains_key(id) {
            let mut m = Message::clone(m);
            m.header_block.data = format!("X-New: {id} {}\r\n", "new ".repeat(900)).into_bytes().into();
            mb.messages.insert(*id, std::sync::Arc::new(m));
        }
    }
    save(&path, &mb).unwrap();
    assert!(fs::read(&theirs).unwrap() == before);
    assert!(pack::current(&dir).unwrap() != n);
    clear_cache();
    let opened = open(&path).unwrap();
    assert_eq!((opened.unavailable, opened.mailbox.messages.len()), (0, mb.messages.len()));
}

/// Its owner is told that nothing is removed from a content folder that is a link.
#[test]
fn a_content_folder_that_is_a_link_is_told() {
    let t = Temp::new("own-content");
    let path = t.file();
    save(&path, &secret_mailbox(3)).unwrap();
    let mut s = crate::Session::empty();
    s.path = Some(path.clone());
    sweep(&path, Duration::ZERO).unwrap();
    assert!(s.take_refused_documents().named.is_empty());
    let away = t.0.join("away");
    fs::rename(blob_dir(&path), &away).unwrap();
    assert!(link(&away, &blob_dir(&path)));
    sweep(&path, Duration::ZERO).unwrap();
    let said = s.take_refused_documents().named;
    assert!(said.len() == 1 && said[0].said.contains("removes nothing from it"), "{said:?}");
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
    assert!(link(&elsewhere, &blob_dir(&path)));
    let said = save(&path, &secret_mailbox(3)).unwrap_err();
    assert!(said.contains(&format!("{}: ", blob_dir(&path).display())) && !said.contains("content file"), "{said}");
}

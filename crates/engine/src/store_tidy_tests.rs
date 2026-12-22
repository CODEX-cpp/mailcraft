// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Beside a mailbox whose encryption changed: nothing that may be the only copy of any mail is
//! removed, whatever file is put in the mailbox's place and whichever computer looks; and nothing
//! that stays in the clear goes unsaid.

use super::*;

fn stopped_at(step: u32, run: impl FnOnce() -> Result<convert::Converted, Refused>) {
    STOP_AT.set(step);
    let done = run();
    STOP_AT.set(0);
    assert_eq!(done.unwrap_err().to_string(), STOPPED);
}

fn turn_on(sealed: &Sealed, path: &Path) -> Result<convert::Converted, Refused> {
    convert::encrypt(path, sealed.id, &sealed.key, &shown(path), &ConvertProgress::default())
}

fn turn_off(path: &Path) -> Result<convert::Converted, Refused> {
    convert::decrypt(path, &Lost::default(), &ConvertProgress::default())
}

fn marker(path: &Path) -> PathBuf {
    beside(path, convert::CONVERTING)
}

/// After the switch, with something of the old form that couldn't be removed: another file put in the
/// mailbox's place, or a new mailbox begun there, must not make the encrypted content the one to go.
#[test]
fn a_file_put_in_an_encrypted_mailboxs_place_costs_it_nothing() {
    for (step, newer) in [(7, false), (7, true), (8, false), (10, false)] {
        let t = Temp::new(&format!("tidy-replaced-{step}-{newer}"));
        let path = t.file();
        let mb = secret_mailbox(6);
        save(&path, &mb).unwrap();
        let old = fs::read(&path).unwrap();
        let sealed = Sealed::new();
        stopped_at(step, || turn_on(&sealed, &path));
        sealed.restart(&path);
        let encrypted = fs::read(&path).unwrap();
        if newer {
            let elsewhere = Temp::new("tidy-replaced-new");
            save(&elsewhere.file(), &Mailbox::with_local_account("Nobody", "nobody@example.org")).unwrap();
            fs::copy(elsewhere.file(), &path).unwrap();
        } else {
            fs::write(&path, &old).unwrap();
        }
        let content = snapshot(&beside(&path, seal::FOLDER));
        assert!(!content.is_empty());
        for _ in 0..2 {
            // (Before the switch was noted, this computer can't tell the old file put back from one
            // that was never switched, and all that it names is still here: it may open.)
            let opened = open_for_window(&path, &OpenProgress::default());
            if step != 10 || newer {
                assert_eq!(opened.err().as_deref(), Some(convert::PLAIN_HERE), "{step} {newer}");
                assert_eq!(snapshot(&beside(&path, seal::FOLDER)), content, "{step} {newer}");
            }
        }
        if step == 10 {
            continue;
        }
        assert!(convert::unfinished(&path) && convert::in_sealed_place(&path), "{step} {newer}");
        // Used all the same, once its owner says so: the encrypted content still stays.
        convert::accept_plain(&path).unwrap();
        assert!(open_for_window(&path, &OpenProgress::default()).is_ok() && convert::left_alone(&path));
        assert_eq!(snapshot(&beside(&path, seal::FOLDER)), content, "{step} {newer}");
        assert_eq!(turn_on(&Sealed::new(), &path).unwrap_err().to_string(), convert::LEFT_ALONE);
        // And with its own file back, the encrypted mailbox is whole.
        fs::write(&path, &encrypted).unwrap();
        sealed.restart(&path);
        unlock_with(&path, &sealed).unwrap();
        open_for_window(&path, &OpenProgress::default()).unwrap();
        assert_is(&path, &mb);
        assert!(!convert::unfinished(&path));
    }
}

/// A folder kept in step between two computers: the second has what the first is still writing, and
/// the old file. Nothing it does may take the new content away from the first.
#[test]
fn another_computer_leaves_a_conversion_under_way_alone() {
    for on in [true, false] {
        for step in 1..=10 {
            let t = Temp::new(&format!("tidy-synced-{on}-{step}"));
            let path = t.file();
            let mb = secret_mailbox(6);
            save(&path, &mb).unwrap();
            let sealed = Sealed::new();
            if !on {
                sealed.encrypt(&path);
            }
            let old = fs::read(&path).unwrap();
            stopped_at(step, || if on { turn_on(&sealed, &path) } else { turn_off(&path) });
            // What the drive brings to the other: copies of all of it; the mailbox file comes last.
            let there = Temp::new(&format!("tidy-synced-to-{on}-{step}"));
            for (file, bytes) in snapshot(&t.0) {
                let to = there.0.join(file.strip_prefix(&t.0).unwrap());
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::write(to, bytes).unwrap();
            }
            let other = there.file();
            fs::write(&other, &old).unwrap();
            let new_form = if on { seal::FOLDER } else { PLAIN };
            let content = snapshot(&beside(&other, new_form));
            if !on {
                unlock_with(&other, &sealed).unwrap();
            }
            let _ = open_for_window(&other, &OpenProgress::default());
            let _ = if on { turn_on(&Sealed::new(), &other) } else { turn_off(&other) };
            assert_eq!(snapshot(&beside(&other, new_form)), content, "{on} {step}");
            assert!(marker(&other).exists(), "{on} {step}");
        }
    }
}

/// The marker and the file agree, but content of the mailbox isn't in its own folder: the other form's
/// may be the only one there is.
#[test]
fn the_old_form_stays_while_the_new_one_is_not_whole() {
    for on in [true, false] {
        let t = Temp::new(&format!("tidy-incomplete-{on}"));
        let path = t.file();
        let mb = secret_mailbox(6);
        save(&path, &mb).unwrap();
        let sealed = Sealed::new();
        if !on {
            sealed.encrypt(&path);
        }
        stopped_at(7, || if on { turn_on(&sealed, &path) } else { turn_off(&path) });
        sealed.restart(&path);
        if on {
            unlock_with(&path, &sealed).unwrap();
        }
        let html = Ref::of(mb.messages.values().next().unwrap().body.html.as_ref().unwrap().as_bytes());
        let piece = blob_path(&blob_dir(&path), &html.hash).unwrap().1;
        let bytes = fs::read(&piece).unwrap();
        fs::remove_file(&piece).unwrap();
        clear_cache();
        let old_form = beside(&path, if on { PLAIN } else { seal::FOLDER });
        let content = snapshot(&old_form);
        open_for_window(&path, &OpenProgress::default()).unwrap();
        assert_eq!(snapshot(&old_form), content, "{on}");
        assert!(convert::left_alone(&path), "{on}");
        fs::write(&piece, bytes).unwrap();
        clear_cache();
        open_for_window(&path, &OpenProgress::default()).unwrap();
        assert!(!old_form.exists() && !convert::unfinished(&path), "{on}");
        assert_is(&path, &mb);
    }
}

/// Anything may be in the marker of a folder that came from elsewhere.
#[test]
fn a_marker_made_up_by_somebody_removes_nothing() {
    let t = Temp::new("tidy-hostile");
    let path = t.file();
    save(&path, &secret_mailbox(4)).unwrap();
    let sealed = Sealed::new();
    sealed.encrypt(&path);
    let mine = t.0.join("mine.txt");
    fs::write(&mine, "mine").unwrap();
    for text in [
        "sealed\n",
        "plain\nswitched\nundone\n",
        "sealed\nswitched\nrun 00\n",
        "plain\nfrom sealed 00\nto plain 0 zz\nhere x\nrun 1\n",
        "from \nto \nrun \n\u{fffd}copy \n",
    ] {
        for form in [PLAIN, "none"] {
            fs::create_dir_all(beside(&path, form)).unwrap();
            fs::write(beside(&path, form).join("kept"), "kept").unwrap();
        }
        fs::write(marker(&path), format!("{text}copy {}\ncopy ../mine.txt\ncopy mine.txt\n", mine.display())).unwrap();
        let before: Vec<_> = snapshot(&t.0).into_iter().filter(|(f, _)| *f != marker(&path)).collect();
        open_for_window(&path, &OpenProgress::default()).unwrap();
        let after = snapshot(&t.0);
        assert!(before.iter().all(|(f, bytes)| after.get(f) == Some(bytes)), "{text}");
    }
}

/// A file in the clear where an encrypted mailbox was is a question for its owner, and so is no file.
#[test]
fn a_file_in_the_clear_is_not_opened_in_an_encrypted_mailboxs_place() {
    let t = Temp::new("tidy-plain-here");
    let path = t.file();
    let mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let old = fs::read(&path).unwrap();
    assert!(!convert::in_sealed_place(&path));
    let sealed = Sealed::new();
    sealed.encrypt(&path);
    assert!(!convert::in_sealed_place(&path));
    fs::remove_file(&path).unwrap();
    assert!(convert::in_sealed_place(&path), "no first start either");
    fs::write(&path, &old).unwrap();
    sealed.restart(&path);
    let before = snapshot(&t.0);
    assert_eq!(open(&path).unwrap_err(), convert::PLAIN_HERE);
    let mut s = Session::new(Mailbox::with_local_account("Nobody", "nobody@example.org"));
    let why = s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap_err().to_string();
    assert!(why.contains(convert::PLAIN_HERE), "{why}");
    assert_eq!(snapshot(&t.0), before);
    convert::accept_plain(&path).unwrap();
    assert!(open(&path).is_ok() && !convert::in_sealed_place(&path));
}

/// Turned off by its owner, it opens, whatever encrypted copies are kept beside it; and the id its key
/// is kept under is remembered.
#[test]
fn a_mailbox_whose_encryption_was_turned_off_opens_without_a_question() {
    for step in [0, 7, 8, 9, 10] {
        let t = Temp::new(&format!("tidy-off-{step}"));
        let path = t.file();
        let mb = secret_mailbox(4);
        save(&path, &mb).unwrap();
        let sealed = Sealed::new();
        sealed.encrypt(&path);
        fs::copy(&path, t.0.join("mailbox.mailcraft.damaged-17")).unwrap();
        if step == 0 {
            turn_off(&path).unwrap();
        } else {
            stopped_at(step, || turn_off(&path));
        }
        sealed.restart(&path);
        open_for_window(&path, &OpenProgress::default()).unwrap();
        assert!(!convert::unfinished(&path) && convert::has_sealed_content(&path), "{step}: the copy's content stays");
        assert_is(&path, &mb);
        assert_eq!(convert::earlier_ids(&path), [sealed.id], "{step}");
    }
}

/// What couldn't be removed when it was turned off goes later, though the file was written whole since.
#[test]
fn what_stayed_after_turning_it_off_goes_after_more_saves() {
    let t = Temp::new("tidy-off-later");
    let path = t.file();
    let mut mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let sealed = Sealed::new();
    sealed.encrypt(&path);
    UNREMOVABLE.set(true);
    let done = turn_off(&path).unwrap();
    assert!(!done.left.is_empty() && convert::unfinished(&path));
    UNREMOVABLE.set(false);
    read_one(&mut mb, 0);
    assert!(save(&path, &mb).unwrap().compacted);
    sealed.restart(&path);
    open_for_window(&path, &OpenProgress::default()).unwrap();
    assert!(!convert::unfinished(&path) && !convert::has_sealed_content(&path));
    assert_is(&path, &mb);
}

/// A copy that turns up while the mailbox is being converted is as one that was there before.
#[test]
fn a_copy_that_turns_up_during_a_conversion_stops_it() {
    let t = Temp::new("tidy-late-copy");
    let path = t.file();
    let mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let late = t.0.join("mailbox.mailcraft.damaged-18");
    let (from, to) = (path.clone(), late.clone());
    convert::BEFORE_SWITCH.set(Some(Box::new(move || assert!(fs::copy(from, to).is_ok()))));
    assert_eq!(turn_on(&Sealed::new(), &path).unwrap_err().to_string(), convert::UNSHOWN);
    assert!(late.exists() && !convert::unfinished(&path) && !beside(&path, seal::FOLDER).exists());
    assert_is(&path, &mb);
}

#[test]
fn which_copies_lean_on_the_mailboxs_folder_is_known() {
    let t = Temp::new("tidy-leaning");
    let path = t.file();
    save(&path, &secret_mailbox(2)).unwrap();
    for (name, leans) in [
        ("mailbox.mailcraft.format1", false),
        ("mailbox (backup 2026-10-16).mailcraft", false),
        ("mailbox.mailcraft.before-0.9.0", true),
        ("mailbox.mailcraft.damaged-17", true),
        ("mailbox.mailcraft.changed-17", true),
    ] {
        assert_eq!(convert::leans_on_folder(&path, &t.0.join(name)), leans, "{name}");
    }
}

/// A copy that begins as an encrypted one does isn't told as being in the clear, damaged or not.
#[test]
fn a_damaged_encrypted_copy_is_not_said_to_be_in_the_clear() {
    let t = Temp::new("tidy-damaged-copy");
    let path = t.file();
    save(&path, &secret_mailbox(2)).unwrap();
    let mut bytes = seal::MAGIC.to_vec();
    bytes.extend([0xff; 40]);
    fs::write(t.0.join("mailbox.mailcraft.damaged-17"), bytes).unwrap();
    assert!(convert::plain_copies(&path).is_empty());
}

/// Every file MailCraft writes beside a mailbox, by the path it is opened by or by a link to it: once
/// it is encrypted, each is gone, encrypted, or told.
#[test]
fn whatever_is_written_beside_a_mailbox_is_encrypted_removed_or_told() {
    for linked in [false, true] {
        for step in [0, 7] {
            let t = Temp::new(&format!("tidy-everything-{linked}-{step}"));
            let real = t.file();
            let mb = secret_mailbox(6);
            save(&real, &mb).unwrap();
            let path = if linked {
                fs::create_dir_all(t.0.join("links")).unwrap();
                let link = t.0.join("links/post.mailcraft");
                if !super::super::link(&real, &link) {
                    continue;
                }
                link
            } else {
                real.clone()
            };
            // As an earlier version left it: documents, a backup and a report beside the link.
            let old_docs = path.with_file_name(format!("{}.dav", path.file_name().unwrap().to_string_lossy()));
            fs::create_dir_all(old_docs.join("7")).unwrap();
            fs::write(old_docs.join("7/old"), SECRETS[6]).unwrap();
            open_for_window(&path, &OpenProgress::default()).unwrap();
            assert_eq!(old_docs.exists(), !linked, "brought beside the file");
            let mut docs = crate::dav_raw::Store::open(&path, 7);
            assert!(docs.keep("/cal/one.ics", "\"1\"", SECRETS[6], 0, &HashMap::new));
            drop(docs);
            crate::dav_raw::settle();
            let (dir, stem) = (path.parent().unwrap(), path.file_stem().unwrap().to_string_lossy().into_owned());
            save_single(&dir.join(format!("{stem} (backup 2026-10-16).mailcraft")), &mb).unwrap();
            let report = dir.join("a import report 2026-10-16T09-00-00Z.txt");
            fs::write(&report, format!("MailCraft: import of the .pst file a.pst \n{}\n", SECRETS[0])).unwrap();
            for aside in ["format1", "damaged-17", "changed-17", "before-0.9.0"] {
                fs::copy(&real, t.0.join(format!("mailbox.mailcraft.{aside}"))).unwrap();
            }
            fs::write(t.0.join("mailbox.mailcraft.1-ab-2.tmp"), SECRETS[2]).unwrap();
            let sealed = Sealed::new();
            assert_eq!(convert::plain_copies(&path).len(), 6, "{linked}");
            if step == 0 {
                assert_eq!(turn_on(&sealed, &path).unwrap().left, Vec::<PathBuf>::new());
            } else {
                stopped_at(step, || turn_on(&sealed, &path));
                open_for_window(&path, &OpenProgress::default()).unwrap();
            }
            assert_nothing_in_the_clear(&t.0, &mb);
            assert_eq!(convert::in_the_clear(&path), Vec::<PathBuf>::new());
            // What is there all the same is told, each time it is looked for.
            fs::write(&report, format!("MailCraft: import of the .pst file a.pst \n{}\n", SECRETS[0])).unwrap();
            save(&dir.join("other.mailcraft"), &Mailbox::with_local_account("Nobody", "nobody@example.org")).unwrap();
            assert_eq!(convert::in_the_clear(&path), [report], "{linked} {step}");
        }
    }
}

/// What couldn't be removed is told after a crash as it is after a conversion that ended.
#[test]
fn what_a_tidying_after_a_crash_could_not_remove_is_told() {
    let t = Temp::new("tidy-told");
    let path = t.file();
    save(&path, &secret_mailbox(4)).unwrap();
    let copy = t.0.join("mailbox.mailcraft.format1");
    fs::copy(&path, &copy).unwrap();
    let sealed = Sealed::new();
    stopped_at(7, || turn_on(&sealed, &path));
    UNREMOVABLE.set(true);
    open_for_window(&path, &OpenProgress::default()).unwrap();
    UNREMOVABLE.set(false);
    let told = convert::in_the_clear(&path);
    assert!(told.contains(&copy) && told.contains(&beside(&path, PLAIN)), "{told:?}");
    let mut s = Session::new(open(&path).unwrap().mailbox);
    s.path = Some(path.clone());
    let said = s.run("file.encryption", &json!({})).unwrap();
    assert_eq!(said["inTheClear"].as_array().map(Vec::len), Some(told.len()), "{said}");
    open_for_window(&path, &OpenProgress::default()).unwrap();
    assert!(convert::in_the_clear(&path).is_empty() && !convert::unfinished(&path));
}

/// An encrypted mailbox with a body gone still gets the copy made before a switch to Graph.
#[test]
fn a_missing_body_is_no_reason_to_have_no_copy() {
    let t = Temp::new("tidy-backup");
    let path = t.file();
    let mb = secret_mailbox(4);
    save(&path, &mb).unwrap();
    let sealed = Sealed::new();
    sealed.encrypt(&path);
    let html = Ref::of(mb.messages.values().next().unwrap().body.html.as_ref().unwrap().as_bytes());
    fs::remove_file(blob_path(&blob_dir(&path), &html.hash).unwrap().1).unwrap();
    clear_cache();
    let opened = open_for_window(&path, &OpenProgress::default()).unwrap();
    let copy = t.0.join("mailbox (backup 2026-10-16).mailcraft");
    save_copy(&path, &copy, &opened.mailbox).unwrap();
    assert!(sealed_id(&copy).unwrap().is_some());
    clear_cache();
    let copied = open(&copy).unwrap();
    assert_eq!((copied.unavailable, copied.mailbox.messages.len()), (1, 4));
}

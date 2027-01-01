// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Whose word a mailbox file is when it is opened: this installation's when it wrote the file last,
//! wherever it lies and however it is opened; somebody else's in every other case, and then what
//! waits in it is held. Synthetic mail only.

use std::fs;

use mailcraft_model::{AccountKind, FolderKind, Message};
use serde_json::json;

use super::*;
use crate::Session;
use crate::cmd::from_file::{CAME_WITH_FILE, held_mail};

/// A computer: its settings folder, where this thread's saves are noted until another takes over.
struct Computer(PathBuf);

impl Computer {
    fn new(tmp: &Temp, name: &str) -> Computer {
        let dir = tmp.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        Computer(dir)
    }

    fn here(&self) {
        own::TEST_SETTINGS.set(Some(self.0.clone()));
    }
}

/// A mailbox with a message in the Outbox, a deletion for its server and a Blocked Sender.
fn waiting() -> Mailbox {
    let mut s = Session::empty();
    let account = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(s.mailbox.account(account).unwrap().kind, AccountKind::Microsoft);
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
    s.mailbox.add_message(Message { folder, account, subject: "Mine".into(), ..Default::default() }).unwrap();
    s.mailbox.queued.push(mailcraft_model::Queued::DeleteMessage { account, id: "m-1".into(), kept: None });
    block(&mut s.mailbox, "bo@example.org");
    s.mailbox
}

fn block(mb: &mut Mailbox, who: &str) {
    let account = mb.accounts.iter().find(|a| a.email == "ada@example.org").unwrap().id;
    mb.junk_lists_mut(account).blocked.push(who.into());
}

/// Opened as the window's File > Open does.
fn opened(path: &Path) -> Mailbox {
    clear_cache();
    let mut s = Session::empty();
    s.run("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
    s.mailbox
}

/// Opened as the window does at its start.
fn started(path: &Path) -> Mailbox {
    clear_cache();
    open_first(path, &OpenProgress::default(), false).unwrap().mailbox
}

/// What is held of it: messages, changes, and whether what sorts mail is off.
fn held(mb: &Mailbox) -> (usize, usize, bool) {
    (held_mail(mb).len(), mb.held_from_file().len(), mb.from_file.rules_off)
}

const NOTHING: (usize, usize, bool) = (0, 0, false);
const ALL: (usize, usize, bool) = (1, 1, true);

#[test]
fn a_file_written_here_last_is_never_held_however_it_is_opened() {
    let tmp = Temp::new("own-word");
    let (path, computer) = (tmp.file(), Computer::new(&tmp, "here"));
    computer.here();
    let mut mb = waiting();
    save(&path, &mb).unwrap();
    for _ in 0..3 {
        assert_eq!((held(&opened(&path)), held(&started(&path))), (NOTHING, NOTHING));
        // Saved again, a change at a time (the command line, the window: one installation).
        block(&mut mb, "more@example.org");
        save(&path, &mb).unwrap();
    }
    assert!(opened(&path).from_file.is_empty());
    // Moved or copied, and so a backup of a while ago.
    let backup = tmp.0.join("backup.mailcraft");
    fs::copy(&path, &backup).unwrap();
    block(&mut mb, "again@example.org");
    save(&path, &mb).unwrap();
    assert_eq!((held(&opened(&backup)), held(&opened(&path))), (NOTHING, NOTHING));
}

#[test]
fn a_file_anything_else_wrote_is_held_also_in_the_own_mailboxs_place() {
    let tmp = Temp::new("others-word");
    let path = tmp.file();
    let (here, there) = (Computer::new(&tmp, "here"), Computer::new(&tmp, "there"));
    here.here();
    save(&path, &Mailbox::with_local_account("", "")).unwrap();
    // Another computer writes it: a change to what was saved here, and the whole of another.
    there.here();
    save(&path, &waiting()).unwrap();
    here.here();
    assert_eq!(held(&opened(&path)), ALL);
    let mut mb = started(&path);
    assert_eq!((held(&mb), mb.messages.values().next().unwrap().held.as_str()), (ALL, CAME_WITH_FILE));
    // Started with, it is this installation's from there on, and what is held stays so until the
    // owner says: nothing more is held, and nothing let go.
    assert_eq!((held(&started(&path)), held(&opened(&path))), (ALL, ALL));
    let mut s = Session::new(mb.clone());
    s.run("sync.sendHeldChanges", &json!({"all": true})).unwrap();
    mb = s.mailbox;
    assert_eq!((held(&mb), mb.queued.len(), mb.from_file.is_empty()), (NOTHING, 1, true));
    save(&path, &mb).unwrap();
    assert_eq!(held(&started(&path)), NOTHING, "asked once");
    // With nothing noted at all (a first start with a mailbox from another computer), and in the
    // form made to be carried.
    Computer::new(&tmp, "new").here();
    assert_eq!(held(&opened(&path)), ALL);
    here.here();
    let single = tmp.0.join("single.mailcraft");
    save_single(&single, &mb).unwrap();
    assert_eq!(held(&opened(&single)), ALL);
}

/// The one the owner said is theirs (a mailbox from before there were notes) is theirs from then on.
#[test]
fn the_mailbox_of_a_version_before_is_trusted_once_and_known_after() {
    let tmp = Temp::new("before-notes");
    let path = tmp.file();
    save(&path, &waiting()).unwrap();
    Computer::new(&tmp, "here").here();
    assert!(own::first_start() && !own::first_start(), "said once");
    clear_cache();
    let mb = open_first(&path, &OpenProgress::default(), true).unwrap().mailbox;
    assert_eq!(held(&mb), NOTHING);
    assert_eq!((held(&started(&path)), held(&opened(&path))), (NOTHING, NOTHING), "nobody changed it");
}

/// What sorts mail stays on when it is as it was last saved here, though another computer wrote the
/// file since; what is new in it is held.
#[test]
fn rules_known_here_stay_on_in_a_mailbox_used_on_two_computers() {
    let tmp = Temp::new("two-computers");
    let path = tmp.file();
    let (here, there) = (Computer::new(&tmp, "here"), Computer::new(&tmp, "there"));
    here.here();
    let mut mb = waiting();
    save(&path, &mb).unwrap();
    there.here();
    mb.queued.push(mailcraft_model::Queued::DeleteMessage { account: mb.accounts[0].id, id: "m-2".into(), kept: None });
    save(&path, &mb).unwrap();
    here.here();
    assert!(!held(&opened(&path)).2);
    there.here();
    block(&mut mb, "new@example.org");
    save(&path, &mb).unwrap();
    here.here();
    assert!(held(&opened(&path)).2);
}

/// So do the owner's answers about an account's servers: asked about here once, not at each turn of
/// the other computer; and asked again when the file brings others, or the same for another server.
#[test]
fn answers_known_here_stay_in_a_mailbox_used_on_two_computers() {
    let tmp = Temp::new("two-computers-answers");
    let path = tmp.file();
    let (here, there) = (Computer::new(&tmp, "here"), Computer::new(&tmp, "there"));
    let answer = |mb: &Mailbox| mb.accounts.iter().find_map(|a| a.dav.as_ref()).unwrap().send_calendars;
    let written_there = |mb: &Mailbox| {
        there.here();
        save(&path, mb).unwrap();
        here.here();
        answer(&opened(&path))
    };
    let mut s = Session::empty();
    let servers = json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}, "outgoing": {"host": "smtp.example.org"}});
    let id = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let mut mb = s.mailbox;
    let account = mb.account_mut(id).unwrap();
    let homes = vec!["https://dav.example.org/cal/ada/".to_string()];
    account.dav = Some(mailcraft_model::DavServer { send_calendars: Some(true), calendar_homes: homes, ..Default::default() });
    here.here();
    save(&path, &mb).unwrap();
    block(&mut mb, "more@example.org");
    assert_eq!(written_there(&mb), Some(true));
    Computer::new(&tmp, "new").here();
    assert_eq!(answer(&opened(&path)), None, "never answered there");
    for dav in mb.accounts.iter_mut().filter_map(|a| a.dav.as_mut()) {
        dav.calendar_homes = vec!["https://dav.mallory.example/cal/ada/".into()];
    }
    assert_eq!(written_there(&mb), None);
}

/// A save over another file, whatever it is opened as, holds on: what came with it was held as it
/// was read.
#[test]
fn a_files_hold_goes_with_it_into_the_own_mailboxs_place() {
    let tmp = Temp::new("saved-over");
    let (theirs, own_place) = (tmp.0.join("theirs.mailcraft"), tmp.file());
    save(&theirs, &waiting()).unwrap();
    Computer::new(&tmp, "here").here();
    save(&own_place, &Mailbox::with_local_account("", "")).unwrap();
    let mut s = Session::empty();
    s.run("file.open", &json!({"path": theirs.to_string_lossy()})).unwrap();
    s.run("file.saveAs", &json!({"path": own_place.to_string_lossy()})).unwrap();
    assert_eq!(held(&started(&own_place)), ALL);
}

/// A crash leaves the save before or the one after: both are known. A byte changed by somebody else
/// is not this installation's word.
#[test]
fn a_save_cut_short_leaves_a_file_known_here() {
    let tmp = Temp::new("cut-short");
    let path = tmp.file();
    Computer::new(&tmp, "here").here();
    let mut mb = waiting();
    save(&path, &mb).unwrap();
    let before = fs::read(&path).unwrap();
    block(&mut mb, "more@example.org");
    save(&path, &mb).unwrap();
    let after = fs::read(&path).unwrap();
    assert!(after.len() > before.len() && after.starts_with(&before), "appended");
    for cut in [before.len(), before.len() + 7, after.len() - 1, after.len()] {
        fs::write(&path, &after[..cut]).unwrap();
        assert_eq!(held(&opened(&path)), NOTHING, "cut at {cut}");
    }
}

/// Encrypted, or kept in the clear again, a mailbox is as much this installation's as before, and
/// somebody else's as little.
#[test]
fn a_mailbox_encrypted_or_decrypted_is_whose_it_was() {
    for ours in [true, false] {
        let tmp = Temp::new(if ours { "form-ours" } else { "form-theirs" });
        let path = tmp.file();
        let (here, there) = (Computer::new(&tmp, "here"), Computer::new(&tmp, "there"));
        if ours { &here } else { &there }.here();
        // (Of two saves, which the other form has as one.)
        let mut mb = waiting();
        save(&path, &mb).unwrap();
        block(&mut mb, "more@example.org");
        save(&path, &mb).unwrap();
        here.here();
        let is = if ours { NOTHING } else { ALL };
        let (id, key) = (seal::MailboxId::random().unwrap(), seal::MailboxKey::random().unwrap());
        let agreed = convert::Agreed { copies: convert::plain_copies(&path), ..Default::default() };
        convert::encrypt(&path, id, &key, &agreed, &Default::default()).unwrap();
        assert_eq!(held(&opened(&path)), is, "encrypted");
        convert::decrypt(&path, &Default::default(), &Default::default()).unwrap();
        assert_eq!(held(&opened(&path)), is, "in the clear again");
    }
}

/// The one-time trust is never given again, however many mailboxes are saved, and the notes don't
/// pile up; a mailbox's name is the same before its file is there.
#[test]
fn notes_are_bounded_and_the_first_start_is_once() {
    let tmp = Temp::new("bounded");
    Computer::new(&tmp, "here").here();
    assert!(own::first_start());
    for n in 0..210 {
        own::note(&tmp.0.join(format!("{n}.mailcraft")), &index::Trail::new(), None);
    }
    let notes = fs::read_dir(tmp.0.join("here").join("saved-mailboxes")).unwrap().count();
    assert!(!own::first_start() && (200..=202).contains(&notes), "{notes}");
    let path = tmp.0.join("here").join("..").join("new.mailcraft");
    let before = own::real_name(&path);
    fs::write(&path, "x").unwrap();
    assert_eq!(own::real_name(&path), before);
}

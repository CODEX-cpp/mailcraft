// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail that is gone for good, or that went with its account, is in the mailbox file no more once
//! that is saved; anything else is still added to the file.

use mailcraft_model::{Account, AccountKind};
use serde_json::json;

use super::*;

/// Two accounts: one message on this computer, and one of the account `lou@leaving.example`, whose
/// short text is kept in the mailbox file itself.
fn two_accounts(path: &Path) -> (Session, Id, Id, Id) {
    let mut mb = mailbox(3);
    let leaving =
        mb.add_account(Account { kind: AccountKind::Imap, name: "Leaving".into(), email: "lou@leaving.example".into(), ..Default::default() });
    let inbox = mb.folder_of_kind(leaving, mailcraft_model::FolderKind::Inbox).unwrap();
    let mut m =
        Message { folder: inbox, subject: "Gone subject".into(), from: Address::new("Gone Sender", "gone@sender.example"), ..Default::default() };
    m.body.text = "A gone text.".into();
    let theirs = mb.add_message(m).unwrap();
    let stays = first_with(&mb, |m| m.id != theirs);
    save(path, &mb).unwrap();
    let mut s = Session::new(open(path).unwrap().mailbox);
    s.path = Some(path.to_path_buf());
    (s, leaving, theirs, stays)
}

/// What the file says of `what`, in its bytes.
fn holds(path: &Path, what: &str) -> bool {
    fs::read(path).unwrap().windows(what.len()).any(|w| w == what.as_bytes())
}

const GONE: [&str; 3] = ["Gone subject", "gone@sender.example", "A gone text."];

fn flip(s: &mut Session, id: Id) {
    s.mailbox.message_mut(id).unwrap().read ^= true;
}

#[test]
fn a_removed_accounts_mail_is_in_the_file_no_more_after_one_save() {
    let tmp = Temp::new("removed-account");
    let path = tmp.file();
    let (mut s, leaving, _, stays) = two_accounts(&path);
    flip(&mut s, stays);
    assert!(!save(&path, &s.mailbox).unwrap().compacted);
    assert!(GONE.iter().all(|what| holds(&path, what)) && holds(&path, "lou@leaving.example"));
    s.run("account.remove", &json!({"id": leaving})).unwrap();
    assert!(save(&path, &s.mailbox).unwrap().compacted);
    for what in GONE.iter().chain(&["lou@leaving.example"]) {
        assert!(!holds(&path, what), "{what}");
    }
    assert!(whole(&path) == loaded(&path, &s.mailbox));
    // What is only changed is added, as ever.
    flip(&mut s, stays);
    assert!(!save(&path, &s.mailbox).unwrap().compacted);
}

#[test]
fn an_account_without_mail_leaves_nothing_of_it_either() {
    let tmp = Temp::new("removed-empty-account");
    let path = tmp.file();
    let (mut s, leaving, theirs, _) = two_accounts(&path);
    s.mailbox.remove_messages(&[theirs]).unwrap();
    save(&path, &s.mailbox).unwrap();
    s.run("account.remove", &json!({"id": leaving})).unwrap();
    save(&path, &s.mailbox).unwrap();
    assert!(!holds(&path, "lou@leaving.example"));
}

#[test]
fn each_message_deleted_for_good_is_gone_at_the_next_save_and_undo_brings_it_back() {
    let tmp = Temp::new("removed-for-good");
    let path = tmp.file();
    let (mut s, _, theirs, stays) = two_accounts(&path);
    // A delete into Deleted Items takes nothing away, and is added.
    s.run("mail.delete", &json!({"ids": [stays]})).unwrap();
    assert!(!save(&path, &s.mailbox).unwrap().compacted);
    let before = loaded(&path, &s.mailbox);
    s.run("mail.deletePermanently", &json!({"ids": [theirs]})).unwrap();
    assert!(save(&path, &s.mailbox).unwrap().compacted);
    assert!(GONE.iter().all(|what| !holds(&path, what)));
    s.run("edit.undo", &json!({})).unwrap();
    save(&path, &s.mailbox).unwrap();
    assert!(whole(&path).messages.get(&theirs) == before.messages.get(&theirs));
    // Straight after the file was written whole, and deleted again from Deleted Items.
    for _ in 0..2 {
        s.run("mail.delete", &json!({"ids": [theirs]})).unwrap();
        save(&path, &s.mailbox).unwrap();
    }
    assert!(s.mailbox.message(theirs).is_none());
    assert!(GONE.iter().all(|what| !holds(&path, what)));
}

#[test]
fn a_state_from_before_the_removal_does_not_stand_for_it() {
    let tmp = Temp::new("removed-in-flight");
    let path = tmp.file();
    let (mut s, _, theirs, stays) = two_accounts(&path);
    flip(&mut s, stays);
    let (earlier, seq) = (s.mailbox.clone(), next_seq());
    s.run("mail.deletePermanently", &json!({"ids": [theirs]})).unwrap();
    save_as_of(&path, &earlier, seq).unwrap();
    assert!(holds(&path, GONE[0]));
    assert!(save(&path, &s.mailbox).unwrap().compacted);
    assert!(!holds(&path, GONE[0]));
}

/// Mail a server took out: a large file waits a while before it is written whole again, and a new
/// run knows that there is some in it.
#[test]
fn mail_a_server_removed_goes_with_the_first_save_after_a_while_and_in_a_new_run() {
    let tmp = Temp::new("removed-by-server");
    let path = tmp.file();
    let mut mb = mailbox(3);
    let inbox = mb.inbox().unwrap();
    let ids: Vec<Id> = (0..900)
        .map(|i| {
            let mut m = Message { folder: inbox, subject: format!("Bulk {i}."), ..Default::default() };
            m.body.text = "x".repeat(INLINE_MAX - 24);
            mb.add_message(m).unwrap()
        })
        .collect();
    save(&path, &mb).unwrap();
    assert!(!whole_again_after(fs::metadata(&path).unwrap().len()).is_zero());
    let later = || lock(&shared(&path).state).whole_at = None;
    mb.remove_messages(&ids[..1]).unwrap();
    assert!(!save(&path, &mb).unwrap().compacted, "just written whole");
    assert!(holds(&path, "Bulk 0."));
    later();
    mb.message_mut(ids[5]).unwrap().read ^= true;
    assert!(save(&path, &mb).unwrap().compacted);
    assert!(!holds(&path, "Bulk 0."));
    // Left in the file when the program ends: the next run's first save takes it out.
    mb.remove_messages(&ids[1..2]).unwrap();
    assert!(!save(&path, &mb).unwrap().compacted);
    later();
    let mut mb = open(&path).unwrap().mailbox;
    assert!(holds(&path, "Bulk 1."));
    mb.message_mut(ids[5]).unwrap().read ^= true;
    assert!(save(&path, &mb).unwrap().compacted);
    assert!(!holds(&path, "Bulk 1."));
}

#[test]
fn a_large_mailbox_waits_longer_than_a_small_one_and_an_hour_at_most() {
    assert_eq!(whole_again_after(200 << 10), Duration::ZERO);
    assert_eq!(whole_again_after(64 << 20), Duration::from_secs(256));
    assert_eq!(whole_again_after(u64::MAX), Duration::from_secs(3600));
}

/// No room, or no right, to write the file again: the removal itself is saved all the same.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_written_whole_still_says_that_the_mail_went() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = Temp::new("removed-no-room");
    let path = tmp.file();
    let (mut s, _, theirs, stays) = two_accounts(&path);
    flip(&mut s, stays);
    save(&path, &s.mailbox).unwrap();
    s.run("mail.deletePermanently", &json!({"ids": [theirs]})).unwrap();
    let allow = |mode| fs::set_permissions(&tmp.0, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    if fs::write(tmp.0.join("probe"), b"").is_ok() {
        allow(0o700);
        eprintln!("this user writes anywhere: not tested");
        return;
    }
    let saved = save(&path, &s.mailbox);
    allow(0o700);
    assert!(!saved.unwrap().compacted);
    assert!(open(&path).unwrap().mailbox.message(theirs).is_none());
    flip(&mut s, stays);
    assert!(save(&path, &s.mailbox).unwrap().compacted);
    assert!(!holds(&path, GONE[0]));
}

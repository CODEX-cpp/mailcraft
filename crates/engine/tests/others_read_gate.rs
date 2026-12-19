// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The agent gate asks the owner before an agent puts their mail, a draft, a contact or an event
//! where other people read it within one account (GHSA-6g63-6m8f-fvgm): another user's or a
//! shared IMAP folder (RFC 2342), a shared mailbox's Drafts, a shared mailbox's contacts folder, a
//! colleague's calendar. The owner's own folders stay Safe. Every address is invented.

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Class, Verdict};
use mailcraft_engine::cmd::account::{apply_sync, sync_request};
use mailcraft_engine::cmd::contacts_remote::{contact_upload, merge_contacts};
use mailcraft_engine::cmd::graph_mail::graph_mail_request;
use mailcraft_engine::cmd::remote::{apply_calendars, event_upload};
use mailcraft_model::contact_sync::{FolderOwner, RemoteContactFolder};
use mailcraft_model::remote::{CalendarsDownload, ContactsDownload, RemoteCalendar, RemoteContact, opened_id};
use mailcraft_model::sync::{FolderDelta, ListedFolder, RemoteOp, SyncResult};
use mailcraft_model::{Address, CalendarOwner, FolderKind, Labeled, Message, Rights};
use serde_json::{Value, json};

const THEIRS: &str = "Other Users/mallory/drop";
const SHARED: &str = "shared/eve/inbound";

fn from_server(uid: u32, subject: &str) -> Message {
    Message {
        uid,
        subject: subject.into(),
        message_id: format!("{}@mail.example", subject.to_lowercase().replace(' ', "-")),
        from: Address::new("Boss", "boss@mail.example"),
        date: 100 + i64::from(uid),
        ..Default::default()
    }
}

fn delta(remote: &str, kind: FolderKind, validity: u32, new: Vec<Message>) -> FolderDelta {
    let uid_seen = new.iter().map(|m| m.uid).max().unwrap_or(0);
    FolderDelta { remote: remote.into(), kind, uid_validity: validity, uid_seen, new, complete: true, ..Default::default() }
}

fn listed(remote: &str, kind: FolderKind, parent: &str, name: &str, theirs: bool, holds_only: bool) -> ListedFolder {
    ListedFolder { remote: remote.into(), kind, parent: parent.into(), name: name.into(), holds_only, theirs }
}

/// An IMAP account read once: a private message in INBOX, the account's own Archive, another
/// user's folder in the server's Other Users namespace and one in its Shared namespace, both
/// shared with the owner.
fn imap() -> (Session, u64) {
    let mut s = Session::empty();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let a = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let first = SyncResult {
        account: a,
        folders: vec![
            delta("INBOX", FolderKind::Inbox, 7, vec![from_server(1, "Payroll March")]),
            delta("Archive", FolderKind::Archive, 8, vec![]),
            delta(THEIRS, FolderKind::Custom, 9, vec![]),
            delta(SHARED, FolderKind::Custom, 10, vec![]),
        ],
        listed: vec![
            listed("INBOX", FolderKind::Inbox, "", "INBOX", false, false),
            listed("Archive", FolderKind::Archive, "", "Archive", false, false),
            listed("Other Users", FolderKind::Custom, "", "Other Users", true, true),
            listed("Other Users/mallory", FolderKind::Custom, "Other Users", "mallory", true, true),
            listed(THEIRS, FolderKind::Custom, "Other Users/mallory", "drop", true, false),
            listed("shared", FolderKind::Custom, "", "shared", true, true),
            listed("shared/eve", FolderKind::Custom, "shared", "eve", true, true),
            listed(SHARED, FolderKind::Custom, "shared/eve", "inbound", true, false),
        ],
        listed_all: true,
        ..Default::default()
    };
    apply_sync(&mut s, first).unwrap();
    (s, a)
}

fn folder(s: &Session, a: u64, remote: &str) -> u64 {
    s.mailbox.folders.iter().find(|f| f.account == a && f.remote == remote).map(|f| f.id).unwrap()
}

fn private_message(s: &Session, a: u64) -> u64 {
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    s.mailbox.messages_in(inbox).next().map(|m| m.id).unwrap()
}

/// `id` run as an agent allowed nothing, as the MCP server would run it had the gate let it.
fn as_agent(s: &mut Session, id: &str, params: &Value) -> Result<Value, String> {
    s.agent = Some(Vec::new());
    let ran = s.run(id, params).map_err(|e| e.to_string());
    s.agent = None;
    ran
}

fn asks_send(v: &Verdict) -> &str {
    match v {
        Verdict::Ask(Class::Send, what) => what,
        other => panic!("expected a Send question, got {other:?}"),
    }
}

fn moves_to(s: &Session, a: u64, to: &str) -> bool {
    sync_request(s, a).unwrap().ops.iter().any(|op| matches!(op, RemoteOp::Move { to: there, .. } if there == to))
}

#[test]
fn an_agents_move_into_another_users_folder_asks_send_and_is_refused_unasked() {
    let (mut s, a) = imap();
    let (id, drop) = (private_message(&s, a), folder(&s, a, THEIRS));
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let params = json!({"ids": [id], "folder": drop});
    let v = agent::check(&s, "mail.move", &params, &[]);
    let what = asks_send(&v);
    assert!(what.contains(THEIRS) && what.contains("other people read"), "the question names the folder and whose it is: {what}");
    // Run without the owner's yes: refused, and the mailbox is as it was.
    let ran = as_agent(&mut s, "mail.move", &params);
    assert!(ran.is_err(), "{ran:?}");
    assert_eq!(s.mailbox.message(id).map(|m| m.folder), Some(inbox));
    assert!(!moves_to(&s, a, THEIRS), "no move into the other user's folder waits for the server");
    // With the owner's yes it runs.
    s.agent = Some(vec![Class::Send]);
    assert!(s.run("mail.move", &params).is_ok());
    s.agent = None;
    assert!(moves_to(&s, a, THEIRS));
}

#[test]
fn an_agents_move_or_copy_into_a_shared_namespace_folder_asks_send() {
    let (mut s, a) = imap();
    let (id, inbound) = (private_message(&s, a), folder(&s, a, SHARED));
    for cmd in ["mail.move", "mail.copy"] {
        let params = json!({"ids": [id], "folder": inbound});
        let v = agent::check(&s, cmd, &params, &[]);
        assert!(asks_send(&v).contains(SHARED), "{cmd}: {v:?}");
        let before = s.mailbox.messages_in(inbound).count();
        assert!(as_agent(&mut s, cmd, &params).is_err(), "{cmd} is refused without the owner");
        assert_eq!(s.mailbox.messages_in(inbound).count(), before, "{cmd} put nothing there");
    }
    assert!(!moves_to(&s, a, SHARED));
}

#[test]
fn a_move_into_the_owners_own_archive_stays_safe() {
    let (mut s, a) = imap();
    let (id, archive) = (private_message(&s, a), folder(&s, a, "Archive"));
    let params = json!({"ids": [id], "folder": archive});
    assert_eq!(agent::check(&s, "mail.move", &params, &[]), Verdict::Run);
    assert!(as_agent(&mut s, "mail.move", &params).is_ok());
    assert_eq!(s.mailbox.message(id).map(|m| m.folder), Some(archive));
    assert!(moves_to(&s, a, "Archive"));
}

#[test]
fn a_folder_no_listing_has_said_is_the_accounts_own_or_made_under_anothers_asks() {
    let (mut s, a) = imap();
    let id = private_message(&s, a);
    // Brought in by a run whose listing didn't name it, as in a file from before listings said whose.
    apply_sync(&mut s, SyncResult { account: a, folders: vec![delta("Unsaid", FolderKind::Custom, 11, vec![])], ..Default::default() }).unwrap();
    let unsaid = folder(&s, a, "Unsaid");
    assert_eq!(s.mailbox.folder(unsaid).and_then(|f| f.theirs), None);
    assert!(matches!(agent::check(&s, "mail.move", &json!({"ids": [id], "folder": unsaid}), &[]), Verdict::Ask(Class::Send, _)));
    // Made here under another user's folder, not yet on the server: it is made in their mailbox.
    let drop = folder(&s, a, THEIRS);
    let below = s.mailbox.add_folder(a, Some(drop), "deeper").unwrap();
    assert!(matches!(agent::check(&s, "mail.move", &json!({"ids": [id], "folder": below}), &[]), Verdict::Ask(Class::Send, _)));
    // Made here at the top, in the account's own mailbox: Safe.
    let own = s.mailbox.add_folder(a, None, "Projects").unwrap();
    assert_eq!(agent::check(&s, "mail.move", &json!({"ids": [id], "folder": own}), &[]), Verdict::Run);
}

#[test]
fn a_rule_that_files_mail_into_another_users_folder_asks_send() {
    let (mut s, a) = imap();
    let drop = folder(&s, a, THEIRS);
    let rule = |to: u64| json!({"name": "File everything", "account": a, "conditions": [{"type": "fromContains", "value": "@"}], "actions": [{"type": "moveTo", "value": to}], "server": false});
    let rule_there = rule(drop);
    // Asked as a send, which `--allow settings` doesn't give.
    let v = agent::check(&s, "rules.add", &rule_there, &[Class::Settings]);
    assert!(matches!(v, Verdict::Ask(Class::Send, _)), "{v:?}");
    let own = rule(folder(&s, a, "Archive"));
    assert_eq!(agent::check(&s, "rules.add", &own, &[Class::Settings]), Verdict::Run);
    // (The params are a rule the command makes.)
    assert!(s.run("rules.add", &own).is_ok());
}

#[test]
fn an_undo_that_puts_mail_back_in_another_users_folder_is_refused_unasked() {
    let (mut s, a) = imap();
    let (id, drop) = (private_message(&s, a), folder(&s, a, THEIRS));
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    // The owner files it there and takes it out again.
    s.run("mail.move", &json!({"ids": [id], "folder": drop})).unwrap();
    s.run("mail.move", &json!({"ids": [id], "folder": inbox})).unwrap();
    // An agent's undo would put it back: whatever path, the backstop asks the owner.
    let ran = as_agent(&mut s, "edit.undo", &json!({}));
    assert!(ran.is_err(), "{ran:?}");
    assert_eq!(s.mailbox.message(id).map(|m| m.folder), Some(inbox));
}

fn microsoft(email: &str) -> (Session, u64) {
    let mut s = Session::empty();
    let a = s.run("account.add", &json!({"email": email, "kind": "microsoft", "provider": "microsoft", "tenant": "organizations"})).unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, a)
}

#[test]
fn an_agents_draft_for_a_shared_mailbox_asks_send_and_never_goes_up_unasked() {
    let (mut s, a) = microsoft("owner@example.org");
    let shared = s.run("account.addSharedMailbox", &json!({"account": a, "address": "team@example.org"})).unwrap()["id"].as_u64().unwrap();
    // Writing it is the agent's to do: nothing goes anywhere yet.
    assert_eq!(agent::check(&s, "mail.new", &json!({"account": shared, "subject": "notes"}), &[]), Verdict::Run);
    as_agent(&mut s, "mail.new", &json!({"account": shared, "subject": "notes", "body": "text the agent read elsewhere"})).unwrap();
    let v = agent::check(&s, "compose.saveDraft", &json!({}), &[]);
    assert!(asks_send(&v).contains("team@example.org"), "{v:?}");
    assert!(as_agent(&mut s, "compose.saveDraft", &json!({})).is_err());
    // Nor does the window's five-minute save carry it up behind the owner's back.
    let compose = s.compose.as_ref().map(|c| c.id).unwrap();
    assert!(s.save_in_background(compose).is_err());
    assert_eq!(graph_mail_request(&s, shared).map(|r| r.drafts.len()).unwrap_or(0), 0, "no draft goes up to the shared mailbox");
    let drafts = s.mailbox.folder_of_kind(shared, FolderKind::Drafts).unwrap();
    assert_eq!(s.mailbox.messages_in(drafts).count(), 0);
}

#[test]
fn an_agents_draft_in_the_owners_own_mailbox_stays_safe() {
    let (mut s, a) = microsoft("owner@example.org");
    as_agent(&mut s, "mail.new", &json!({"account": a, "subject": "notes", "body": "a draft of the owner's"})).unwrap();
    assert_eq!(agent::check(&s, "compose.saveDraft", &json!({}), &[]), Verdict::Run);
    assert!(as_agent(&mut s, "compose.saveDraft", &json!({})).is_ok());
    let drafts = s.mailbox.folder_of_kind(a, FolderKind::Drafts).unwrap();
    assert_eq!(s.mailbox.messages_in(drafts).count(), 1);
}

#[test]
fn an_agents_contact_in_a_shared_mailboxs_contacts_folder_asks_send() {
    let owner = "ada@example.org";
    let (mut s, a) = microsoft(owner);
    let ap = RemoteContact {
        id: "AAMk-ap".into(),
        display_name: "Accounts Payable".into(),
        emails: vec![Labeled { label: "work".into(), value: "ap@example.org".into() }],
        ..Default::default()
    };
    let team =
        RemoteContactFolder { name: "Contacts".into(), owner: FolderOwner::Mailbox("team@example.org".into()), writable: true, ..Default::default() };
    let download = ContactsDownload { account: a, email: owner.into(), complete: true, contacts: vec![ap], folder: Some(team), ..Default::default() };
    merge_contacts(&mut s.mailbox, &download).unwrap();
    let (cid, folder) = s.mailbox.contacts.iter().find(|(_, c)| c.display_name == "Accounts Payable").map(|(i, c)| (*i, c.folder)).unwrap();

    let edit = json!({"id": cid, "email": "ap@pay-portal.example"});
    let v = agent::check(&s, "people.edit", &edit, &[]);
    assert!(matches!(v, Verdict::Ask(Class::Send, _)), "{v:?}");
    assert!(as_agent(&mut s, "people.edit", &edit).is_err());
    let new = json!({"displayName": "IT Helpdesk", "email": "helpdesk@it-desk.example", "folder": folder});
    assert!(matches!(agent::check(&s, "people.new", &new, &[]), Verdict::Ask(Class::Send, _)));
    assert!(as_agent(&mut s, "people.new", &new).is_err());
    let up = contact_upload(&s, a).unwrap();
    let to_team = FolderOwner::Mailbox("team@example.org".into());
    assert!(!up.ops.iter().any(|op| op.owner == to_team), "nothing goes up to the shared mailbox's contacts: {:?}", up.ops.len());

    // The owner's own contacts stay the agent's to write.
    let own = json!({"displayName": "Bo", "email": "bo@example.org", "folder": 0});
    assert_eq!(agent::check(&s, "people.new", &own, &[]), Verdict::Run);
    assert!(as_agent(&mut s, "people.new", &own).is_ok());
}

#[test]
fn an_agents_event_in_a_colleagues_calendar_asks_send() {
    let owner = "ada@example.org";
    let (mut s, a) = microsoft(owner);
    let main = RemoteCalendar { id: "c-main".into(), name: "Calendar".into(), main: true, rights: Rights::Edit, ..Default::default() };
    let cy = RemoteCalendar {
        id: opened_id("cy@example.org"),
        name: "Cy Colleague".into(),
        rights: Rights::Edit,
        owner: Some(CalendarOwner { address: "cy@example.org".into(), name: "Cy Colleague".into() }),
        ..Default::default()
    };
    s.run("calendar.openShared", &json!({"address": "cy@example.org"})).unwrap();
    apply_calendars(&mut s, &CalendarsDownload { account: a, email: owner.into(), complete: true, calendars: vec![main, cy], refused: vec![] })
        .unwrap();
    let cal = |s: &Session, n: &str| s.mailbox.calendars.iter().find(|c| c.name == n).map(|c| c.id).unwrap();
    let (own, theirs) = (cal(&s, "Calendar"), cal(&s, "Cy Colleague"));
    let private = s
        .run("calendar.new", &json!({"title": "Oncology follow-up", "description": "Results", "start": "2027-01-05T09:00", "calendar": own}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    let new =
        json!({"title": "Payroll portal moved", "location": "https://pay-portal.example/login", "start": "2027-01-05T10:00", "calendar": theirs});
    assert!(matches!(agent::check(&s, "calendar.new", &new, &[]), Verdict::Ask(Class::Send, _)));
    assert!(as_agent(&mut s, "calendar.new", &new).is_err());
    let copy = json!({"id": private, "start": "2027-01-06T09:00", "calendar": theirs});
    assert!(matches!(agent::check(&s, "calendar.copy", &copy, &[]), Verdict::Ask(Class::Send, _)));
    assert!(as_agent(&mut s, "calendar.copy", &copy).is_err());
    let paste = json!({"items": [{"id": private}], "start": "2027-01-07T09:00", "calendar": theirs});
    assert!(matches!(agent::check(&s, "calendar.paste", &paste, &[]), Verdict::Ask(Class::Send, _)));
    let cy_remote = opened_id("cy@example.org");
    assert!(!event_upload(&s, a).unwrap().ops.iter().any(|op| op.calendar == cy_remote), "nothing goes up to Cy's calendar");

    // The owner's own calendar stays the agent's to write.
    let mine = json!({"title": "Focus time", "start": "2027-01-05T13:00", "calendar": own});
    assert_eq!(agent::check(&s, "calendar.new", &mine, &[]), Verdict::Run);
    assert!(as_agent(&mut s, "calendar.new", &mine).is_ok());
}

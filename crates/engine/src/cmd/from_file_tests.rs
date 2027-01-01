// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Changes to events, contacts, to-dos and rules that came with a mailbox file go to no server
//! before the owner says so, whatever hands them over. Synthetic addresses only.

use std::path::Path;

use mailcraft_model::contact_sync::{ContactChange, ContactChangeKind, ContactFolder};
use mailcraft_model::remote::{EventChange, EventChangeKind};
use mailcraft_model::{
    Account, AccountKind, Address, Attendee, Calendar, Contact, Event, FolderKind, Id, Keep, Mailbox, Origin, Rule, RuleGone, Task, TaskGone,
};
use serde_json::json;

use crate::Session;
use crate::cmd::{contacts_remote, remote, rules_remote, tasks_remote};

const NOW: i64 = 1_790_000_000;

/// A mailbox file of a Microsoft account with changes of every kind waiting for its server.
fn file() -> (Session, Id) {
    let mut mb = Mailbox::with_local_account("", "");
    let microsoft = mailcraft_model::OAuth { directory: mailcraft_model::Directory::Organisation, ..Default::default() };
    let account =
        mb.add_account(Account { email: "ada@example.org".into(), kind: AccountKind::Microsoft, oauth: Some(microsoft), ..Default::default() });
    let inbox = mb.folder_of_kind(account, FolderKind::Inbox).unwrap();
    mb.folder_mut(inbox).unwrap().server = Some(mailcraft_model::ServerFolder { id: "in".into(), name: "Inbox".into(), ..Default::default() });
    let origin = |id: &str| Origin { account, id: id.into(), ..Default::default() };
    let calendar = mb.alloc_id();
    mb.calendars.push(Calendar { id: calendar, name: "Calendar".into(), visible: true, origin: origin(""), ..Default::default() });
    let invited = vec![Attendee { address: Address::new("Bo", "bo@example.org"), ..Default::default() }];
    let at = |hour| mailcraft_time::DateTime::new(mailcraft_time::Date::new(2026, 10, 1).unwrap(), hour, 0, 0).unwrap();
    let mut event = |title: &str, id: &str| {
        let e =
            Event { calendar, title: title.into(), start: at(10), end: at(11), attendees: invited.clone(), origin: origin(id), ..Default::default() };
        let id = mb.add_event(e).unwrap();
        mb.event(id).unwrap().clone()
    };
    let (new, changed, deleted) = (event("New", ""), event("Changed", "e2"), event("Deleted", "e3"));
    let note = |kind, e: &Event, base: Option<Event>| EventChange {
        account,
        kind,
        event: e.id,
        remote: e.origin.id.clone(),
        base: base.map(Box::new),
        send: true,
        token: "t".into(),
        ..Default::default()
    };
    let before = Event { title: "Before".into(), ..changed.clone() };
    mb.event_changes.push(note(EventChangeKind::Create, &new, None));
    mb.event_changes.push(note(EventChangeKind::Update, &changed, Some(before)));
    mb.event_changes.push(note(EventChangeKind::Delete, &deleted, Some(deleted.clone())));
    mb.remove_event(deleted.id).unwrap();
    let folder = mb.alloc_id();
    mb.contact_folders.push(ContactFolder { id: folder, ..ContactFolder::main(account) });
    let contact = mb.add_contact(Contact { display_name: "Cy".into(), folder, origin: origin(""), ..Default::default() });
    mb.contact_changes.push(ContactChange { account, kind: ContactChangeKind::Create, contact, folder, ..Default::default() });
    mb.add_task(Task { title: "New to-do".into(), origin: origin(""), ..Default::default() });
    let mut task = Task { title: "Changed to-do".into(), origin: origin("t2"), list: "L".into(), ..Default::default() };
    task.synced = Some(mailcraft_model::TaskFields { title: "Before".into(), ..task.fields() });
    mb.add_task(task);
    mb.task_gone.push(TaskGone { account, id: "t3".into(), list: "L".into(), ..Default::default() });
    let id = mb.alloc_id();
    let condition = mailcraft_model::Condition::SubjectContains(vec!["x".into()]);
    mb.rules.push(Rule {
        id,
        name: "New rule".into(),
        account,
        enabled: true,
        keep: Keep::Server,
        conditions: vec![condition],
        actions: vec![mailcraft_model::Action::MarkRead],
        ..Default::default()
    });
    mb.rule_gone.push(RuleGone { account, id: "r2".into(), ..Default::default() });
    (Session::at(mb, NOW, 0), account)
}

/// How many changes each thing that hands them to a host would hand over now: events, contacts,
/// to-dos and rules.
fn going(s: &Session, account: Id) -> [usize; 4] {
    let events = remote::event_upload(s, account).unwrap().ops.len();
    assert_eq!(remote::events_waiting(s, account).due, events);
    let contacts = contacts_remote::contact_upload(s, account).unwrap().ops.len();
    assert_eq!(contacts_remote::contacts_due(&s.mailbox, account, NOW), contacts > 0);
    let tasks = tasks_remote::task_upload(&s.mailbox, account).unwrap().ops.len();
    let rules = rules_remote::rule_upload(&s.mailbox, account).unwrap().ops.len();
    [events, contacts, tasks, rules]
}

#[test]
fn every_change_of_a_file_waits_for_the_owner_and_then_goes() {
    let (mut s, account) = file();
    let all = going(&s, account);
    assert_eq!(all, [3, 1, 3, 2]);
    let invites = |s: &Session| remote::event_upload(s, account).unwrap().ops.iter().any(|op| op.send && op.mails_others());
    assert!(invites(&s), "the file's new meeting would write to the people invited");
    assert_eq!(s.mailbox.hold_changes_from_file(), 9);
    assert_eq!(going(&s, account), [0; 4]);
    // Signing in anew, or trying again, is no yes to them.
    remote::retry_event_changes(&mut s, account);
    contacts_remote::retry_contact_changes(&mut s, account);
    assert_eq!(going(&s, account), [0; 4]);
    // The owner's own changes go meanwhile.
    s.mailbox.add_task(Task { title: "Mine".into(), origin: Origin { account, ..Default::default() }, ..Default::default() });
    assert_eq!(going(&s, account), [0, 0, 1, 0]);
    let answer = s.run("sync.sendHeldChanges", &json!({})).unwrap();
    assert_eq!(answer["sent"], 9);
    assert_eq!(going(&s, account), [3, 1, 4, 2]);
    assert!(s.run("sync.sendHeldChanges", &json!({})).is_err(), "nothing waits any more");
}

/// A rule deleted while the server was making it is told of once a read shows it: that deletion,
/// which gets its id only then, is held as well.
#[test]
fn a_deletion_that_finds_its_rule_later_is_held() {
    let (mut s, account) = file();
    let mut made = s.mailbox.rules.pop().unwrap();
    made.unanswered = true;
    s.mailbox.rule_gone = vec![RuleGone { account, made: Some(Box::new(made)), ..Default::default() }];
    s.mailbox.hold_changes_from_file();
    let theirs = mailcraft_model::remote_rules::RemoteRule {
        id: "owners".into(),
        name: "New rule".into(),
        sequence: 1,
        enabled: true,
        conditions: vec![mailcraft_model::Condition::SubjectContains(vec!["x".into()])],
        actions: vec![mailcraft_model::Action::MarkRead],
        ..Default::default()
    };
    let download = mailcraft_model::remote_rules::RulesDownload { account, email: "ada@example.org".into(), complete: true, rules: vec![theirs] };
    rules_remote::merge_rules(&mut s.mailbox, &download).unwrap();
    assert_eq!(s.mailbox.rule_gone[0].id, "owners", "it is found");
    assert_eq!(rules_remote::rule_upload(&s.mailbox, account).unwrap().ops.len(), 0, "and not deleted");
    s.mailbox.send_changes_from_file();
    assert_eq!(rules_remote::rule_upload(&s.mailbox, account).unwrap().ops.len(), 1);
}

#[test]
fn an_agent_never_gives_the_owners_yes() {
    assert_eq!(crate::agent::access("sync.sendHeldChanges"), Some(crate::agent::Access::Never));
}

/// Every place in the engine that makes something for a host to send, so that a new one is looked
/// at here: what it takes from the mailbox must leave out what is held ([`mailcraft_model::FromFile`],
/// and `Message::held` for mail). Add it to `going` above, or to the tests of the calendar server's and
/// contacts server's changes (`changes_that_came_with_a_mailbox_file_wait_for_the_owner`), and for
/// mail to `unconfirmed_outbox_tests::next_run_sends`; then to this list.
#[test]
fn every_place_that_hands_changes_to_a_host_is_known_here() {
    const MADE: [&str; 11] = [
        "SendUp {",
        "outbox.push(",
        "EventOp {",
        "DavCreate {",
        "DavUpdate {",
        "DavDelete {",
        "ContactOp {",
        "DavWrite {",
        "TaskOp {",
        "RuleOp {",
        "outbox.extend(",
    ];
    let known = [
        ("cmd/account.rs", "outbox.push(", 1),
        ("cmd/contacts_remote.rs", "ContactOp {", 1),
        ("cmd/dav_contacts_up.rs", "ContactOp {", 1),
        ("cmd/dav_contacts_up.rs", "DavWrite {", 1),
        ("cmd/dav_sync.rs", "DavCreate {", 1),
        ("cmd/dav_sync.rs", "DavDelete {", 1),
        ("cmd/dav_sync.rs", "DavUpdate {", 1),
        ("cmd/graph_send.rs", "SendUp {", 6),
        ("cmd/remote.rs", "EventOp {", 1),
        ("cmd/rules_remote.rs", "RuleOp {", 3),
        ("cmd/tasks_remote.rs", "TaskOp {", 3),
    ];
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut found, mut dirs) = (Vec::new(), vec![src.clone()]);
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                dirs.push(path);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let file = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
                for made in MADE {
                    let n = text.lines().filter(|l| l.contains(made) && !l.contains("->")).count();
                    if n > 0 {
                        found.push((file.clone(), made, n));
                    }
                }
            }
        }
    }
    found.sort();
    assert_eq!(found, known.map(|(file, made, n)| (file.to_string(), made, n)));
}

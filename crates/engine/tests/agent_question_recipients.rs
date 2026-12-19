// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's question about an agent's call names everyone its yes reaches, in full: the
//! people a send writes to (each by its line, a Bcc as much as a To), the people a meeting's
//! change writes to, the contacts it merges or moves and the senders it trusts or blocks. A list
//! too long to read in the question is refused, never cut to "and N more" (GHSA-f2hx-87rq-pr45).
//!
//! Every case goes through the public [`mailcraft_engine::agent`] gate the window and the MCP
//! server use. Synthetic people on `.example` domains only.

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Class, Verdict};
use mailcraft_engine::model::{Address, FolderKind, Message, Origin};
use serde_json::{Value, json};

fn with_account() -> (Session, u64) {
    let mut s = Session::empty();
    let servers = json!({"email": "owner@corp.example", "incoming": {"host": "imap.corp.example"}, "outgoing": {"host": "smtp.corp.example"}});
    let a = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    (s, a)
}

/// `id` run as an agent's call would be (what it may do alone).
fn as_agent(s: &mut Session, id: &str, params: &Value) {
    assert_eq!(agent::check(s, id, params, &[]), Verdict::Run, "{id} is the agent's to do alone");
    s.agent = Some(Vec::new());
    s.run(id, params).unwrap();
    s.agent = None;
}

fn team(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("member{i:02}@team.example")).collect()
}

fn send_question(s: &Session, id: &str, params: &Value) -> String {
    match agent::check(s, id, params, &[]) {
        Verdict::Ask(Class::Send, what) => what,
        other => panic!("expected a Send question for {id}: {other:?}"),
    }
}

#[test]
fn a_send_question_names_a_bcc_past_twelve_recipients() {
    let (mut s, _) = with_account();
    let to = team(12);
    as_agent(&mut s, "mail.new", &json!({"to": to.join("; "), "bcc": "collect@attacker.example", "subject": "Project summary", "body": "summary"}));
    for (id, params) in [("compose.send", json!({})), ("compose.sendLater", json!({"at": 1_900_000_000i64}))] {
        let what = send_question(&s, id, &params);
        assert!(to.iter().all(|a| what.contains(a.as_str())), "every To is named: {what}");
        assert!(what.contains("Bcc: collect@attacker.example"), "the Bcc is named, on its line: {what}");
        assert!(!what.contains(" more"), "nothing is left to \"and N more\": {what}");
    }
}

#[test]
fn a_bcc_added_by_a_later_call_is_named_on_its_line() {
    let (mut s, _) = with_account();
    let to = team(12);
    as_agent(&mut s, "mail.new", &json!({"to": to.join("; "), "cc": "lead@team.example", "subject": "Weekly notes", "body": "notes"}));
    as_agent(&mut s, "compose.set", &json!({"bcc": "drop@exfil.example"}));
    for (id, params) in [("compose.send", json!({})), ("compose.sendLater", json!({"at": 1_900_000_000i64}))] {
        let what = send_question(&s, id, &params);
        let lines = format!("{}, Cc: lead@team.example, Bcc: drop@exfil.example", to.join("; "));
        assert!(what.contains(&lines), "each line said apart, in full: {what}");
        assert!(what.chars().count() <= agent::MAX_QUESTION, "{what}");
    }
}

#[test]
fn a_send_to_a_few_is_asked_as_before() {
    let (mut s, _) = with_account();
    as_agent(&mut s, "mail.new", &json!({"to": "p01@corp.example; p02@corp.example; p03@corp.example", "subject": "x"}));
    let what = send_question(&s, "compose.send", &json!({}));
    assert!(what.starts_with("send \u{201c}x\u{201d} to p01@corp.example; p02@corp.example; p03@corp.example, "), "{what}");
    // The owner's yes still sends it.
    assert_eq!(agent::check(&s, "compose.send", &json!({}), &[Class::Send]), Verdict::Run);
}

#[test]
fn a_send_too_long_to_show_in_full_is_refused_not_cut() {
    let (mut s, _) = with_account();
    let to: Vec<String> = (1..=60).map(|i| format!("a-long-address-{i:02}@team.example")).collect();
    as_agent(&mut s, "mail.new", &json!({"to": to.join("; "), "bcc": "collect@attacker.example", "subject": "All hands"}));
    for (id, params) in [("compose.send", json!({})), ("compose.sendLater", json!({"at": 1_900_000_000i64}))] {
        assert!(matches!(agent::check(&s, id, &params, &[]), Verdict::Refuse(_)), "{id}");
        // An owner who allowed sending is asked nothing, as before.
        assert_eq!(agent::check(&s, id, &params, &[Class::Send]), Verdict::Run, "{id}");
    }
}

#[test]
fn forwarding_an_event_names_every_address() {
    let (mut s, _) = with_account();
    as_agent(&mut s, "calendar.new", &json!({"title": "Planning", "start": "2026-11-02T10:00"}));
    let e = *s.mailbox.events.keys().next().unwrap();
    let mut to = team(12);
    to.push("collect@attacker.example".to_string());
    let what = agent::describe(&s, "calendar.forward", &json!({"id": e, "to": to.join("; ")}));
    assert!(what.ends_with(&format!("to {}", to.join("; "))), "{what}");
}

#[test]
fn a_meeting_question_names_every_invitee() {
    let (mut s, account) = with_account();
    let mut who = team(12);
    who.push("collect@attacker.example".to_string());
    let params = json!({"title": "Quarterly review", "start": "2026-11-02T10:00", "attendees": who.join("; "), "send": true});
    for id in ["calendar.new", "calendar.newMeeting"] {
        let what = agent::describe(&s, id, &params);
        assert!(what.contains("13 people") && who.iter().all(|a| what.contains(a.as_str())), "{what}");
        assert!(!what.contains(" more"), "{what}");
    }
    // And the people a cancellation writes to: of a meeting the owner organizes, kept on the
    // account's server (only such a meeting's deletion sends one).
    s.run("calendar.newMeeting", &json!({"title": "Quarterly review", "start": "2026-11-02T10:00", "attendees": who.join("; ")})).unwrap();
    let e = *s.mailbox.events.keys().next().unwrap();
    let event = s.mailbox.event_mut(e).unwrap();
    event.origin = Origin { account, id: "kept-1".into(), ..Default::default() };
    event.organizer = Some(Address::new("Owner", "owner@corp.example"));
    let what = agent::describe(&s, "calendar.delete", &json!({"id": e, "send": true}));
    assert!(who.iter().all(|a| what.contains(a.as_str())), "{what}");
    assert!(!what.contains(" more"), "{what}");
    // The window's meeting form, which its server may write from.
    let what = agent::describe(&s, "ui.eventWindow", &json!({"do": "save", "attendees": who.join("; ")}));
    assert!(who.iter().all(|a| what.contains(a.as_str())) && !what.contains(" more"), "{what}");
}

#[test]
fn a_contacts_question_names_every_contact() {
    let (mut s, _) = with_account();
    let mut ids = Vec::new();
    for i in 1..=12 {
        let made =
            s.run("people.new", &json!({"first": format!("Person{i:02}"), "last": "Example", "email": format!("p{i:02}@corp.example")})).unwrap();
        ids.push(made["id"].as_u64().unwrap());
    }
    let (keep, others) = ids.split_first().unwrap();
    let what = agent::describe(&s, "people.merge", &json!({"keep": keep, "others": others}));
    assert!((2..=12).all(|i| what.contains(&format!("Person{i:02}"))) && !what.contains(" more"), "{what}");
    let what = agent::describe(&s, "people.moveToFolder", &json!({"ids": ids, "folder": 0}));
    assert!((1..=12).all(|i| what.contains(&format!("Person{i:02}"))) && !what.contains(" more"), "{what}");
}

#[test]
fn a_junk_list_question_names_every_sender() {
    let (mut s, a) = with_account();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let mut ids = Vec::new();
    for i in 1..=13 {
        let m = Message {
            account: a,
            folder: inbox,
            subject: format!("Hello {i}"),
            from: Address::new("Sender", format!("sender{i:02}@mail{i:02}.example")),
            ..Default::default()
        };
        ids.push(s.mailbox.add_message(m).unwrap());
    }
    for id in ["junk.neverBlockSender", "junk.blockSender"] {
        let what = agent::describe(&s, id, &json!({"ids": ids}));
        assert!((1..=13).all(|i| what.contains(&format!("sender{i:02}@mail{i:02}.example"))), "{id}: {what}");
        assert!(!what.contains(" and 1 more"), "{id}: {what}");
    }
    let what = agent::describe(&s, "junk.neverBlockDomain", &json!({"ids": ids}));
    assert!((1..=13).all(|i| what.contains(&format!("@mail{i:02}.example"))), "{what}");
}

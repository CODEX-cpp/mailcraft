// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What an agent puts among the contacts or the sent mail never makes an address one of the
//! owner's known correspondents: it can't quiet the sender warnings (a contact's name on another
//! address, a lookalike) or the send warnings for it, which only the owner's yes to
//! `mail.dismissWarnings` does. The owner's own contacts and sent mail still count. Every address
//! here is invented.

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Verdict};
use mailcraft_engine::cmd::base64_encode;
use mailcraft_model::{AccountKind, Address, Contact, FolderKind, Labeled, Message};
use serde_json::{Value, json};

const REAL: &str = "jane@lumen.example";
const LOOKALIKE: &str = "jane@1umen.example";

/// A session with an IMAP account and the owner's own contact Jane Doe at [`REAL`]: the
/// account, its Inbox and its Sent Items.
fn owner() -> (Session, u64, u64, u64) {
    let mut s = Session::empty();
    let servers = json!({"email": "avery@mail.example", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let a = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let inbox = s.mailbox.folder_of_kind(a, FolderKind::Inbox).unwrap();
    let sent = s.mailbox.folder_of_kind(a, FolderKind::Sent).unwrap();
    s.run("people.new", &json!({"first": "Jane", "last": "Doe", "email": REAL})).unwrap();
    (s, a, inbox, sent)
}

/// The phishing message: the contact's name on a lookalike address, which names that address on
/// Cc too (for an agent to move into Sent Items).
fn phish(a: u64, folder: u64, id: u64) -> Message {
    Message {
        id,
        account: a,
        folder,
        subject: "Updated bank details".into(),
        message_id: format!("p{id}@1umen.example"),
        from: Address::new("Jane Doe", LOOKALIKE),
        to: vec![Address::new("Avery", "avery@mail.example")],
        cc: vec![Address::new("Accounts", LOOKALIKE)],
        date: 1_780_000_000,
        ..Default::default()
    }
}

fn kinds(s: &mut Session, m: &Message) -> Vec<String> {
    s.sender_warnings(m, false).iter().map(|w| w.kind().to_string()).collect()
}

fn has(kinds: &[String], kind: &str) -> bool {
    kinds.iter().any(|k| k == kind)
}

/// The send warnings of a new message to the lookalike, written by the owner.
fn send_kinds(s: &mut Session) -> Vec<String> {
    s.run("mail.new", &json!({"to": LOOKALIKE, "subject": "Re: Updated bank details"})).unwrap();
    let kinds = s.send_warnings(&json!({})).iter().map(|w| w.kind().to_string()).collect();
    s.run("compose.discard", &json!({})).unwrap();
    kinds
}

fn as_agent(s: &mut Session, id: &str, params: &Value) -> (Verdict, Result<Value, String>) {
    let verdict = agent::check(s, id, params, &[]);
    s.agent = Some(Vec::new());
    let ran = s.run(id, params).map_err(|e| e.to_string());
    s.agent = None;
    (verdict, ran)
}

fn contact_id(s: &Session, email: &str) -> u64 {
    s.mailbox.contacts.iter().find(|(_, c)| c.emails.iter().any(|e| e.value == email)).map(|(id, _)| *id).unwrap()
}

/// Both phishing warnings and the send warning are there to begin with.
fn warned(s: &mut Session, m: &Message) {
    let k = kinds(s, m);
    assert!(has(&k, "nameHidesAddress") && has(&k, "lookalikeSender"), "{k:?}");
    let send = send_kinds(s);
    assert!(has(&send, "lookalikeRecipient"), "{send:?}");
}

/// Both phishing warnings and the send warning are still there.
fn still_warned(s: &mut Session, m: &Message, what: &str) {
    let k = kinds(s, m);
    assert!(has(&k, "nameHidesAddress"), "{what}: the red warning stays: {k:?}");
    assert!(has(&k, "lookalikeSender"), "{what}: the lookalike warning stays: {k:?}");
    let send = send_kinds(s);
    assert!(has(&send, "lookalikeRecipient"), "{what}: the send warning stays: {send:?}");
    assert!(!s.knows(LOOKALIKE), "{what}: the lookalike is no one the owner knows");
}

#[test]
fn agent_new_contact_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_001);
    warned(&mut s, &m);
    let add = json!({"first": "Jane", "last": "Doe", "email": LOOKALIKE});
    let (verdict, ran) = as_agent(&mut s, "people.new", &add);
    assert_eq!(verdict, Verdict::Run, "still Safe: the contact is made");
    assert!(ran.is_ok(), "{ran:?}");
    let made = contact_id(&s, LOOKALIKE);
    let c = s.mailbox.contact(made).unwrap();
    assert!(c.by_agent && c.owner_addresses.is_empty(), "{c:?}");
    still_warned(&mut s, &m, "people.new");
    // The direct way to hide a warning still asks the owner.
    assert!(!matches!(agent::check(&s, "mail.dismissWarnings", &json!({"id": 1}), &[]), Verdict::Run));
}

#[test]
fn agent_address_on_owners_contact_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_002);
    warned(&mut s, &m);
    let jane = contact_id(&s, REAL);
    let edit = json!({"id": jane, "emails": [{"label": "work", "value": REAL}, {"label": "other", "value": LOOKALIKE}]});
    let (verdict, ran) = as_agent(&mut s, "people.edit", &edit);
    assert_eq!(verdict, Verdict::Run);
    assert!(ran.is_ok(), "{ran:?}");
    let c = s.mailbox.contact(jane).unwrap();
    assert!(c.by_agent, "{c:?}");
    assert_eq!(c.owner_addresses, vec![(REAL.to_string(), "Jane Doe".to_string())]);
    still_warned(&mut s, &m, "people.edit");
    // The owner's own address for the contact stays known: mail from it is Jane's.
    assert!(s.knows(REAL));
    let real = Message { from: Address::new("Jane Doe", REAL), ..phish(a, inbox, 999_003) };
    let k = kinds(&mut s, &real);
    assert!(!has(&k, "nameHidesAddress") && !has(&k, "lookalikeSender"), "{k:?}");
    // A second edit by the agent keeps what the owner had, not what the agent gave.
    let again = json!({"id": jane, "emails": [{"label": "other", "value": LOOKALIKE}]});
    assert!(as_agent(&mut s, "people.edit", &again).1.is_ok());
    assert_eq!(s.mailbox.contact(jane).unwrap().owner_addresses, vec![(REAL.to_string(), "Jane Doe".to_string())]);
    still_warned(&mut s, &m, "a second people.edit");
}

#[test]
fn agent_swapping_owners_address_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_004);
    warned(&mut s, &m);
    let jane = contact_id(&s, REAL);
    let (_, ran) = as_agent(&mut s, "people.edit", &json!({"id": jane, "emails": [{"label": "work", "value": LOOKALIKE}]}));
    assert!(ran.is_ok(), "{ran:?}");
    still_warned(&mut s, &m, "people.edit replacing the address");
}

#[test]
fn agent_vcard_import_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_005);
    warned(&mut s, &m);
    let card = format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Jane Doe\r\nN:Doe;Jane;;;\r\nEMAIL:{LOOKALIKE}\r\nEND:VCARD\r\n");
    let (verdict, ran) = as_agent(&mut s, "file.import", &json!({"name": "jane.vcf", "data": base64_encode(card.as_bytes())}));
    assert_eq!(verdict, Verdict::Run);
    assert!(ran.is_ok(), "{ran:?}");
    still_warned(&mut s, &m, "vCard import");
}

#[test]
fn agent_contact_from_message_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let first = s.mailbox.add_message(phish(a, inbox, 0)).unwrap();
    let m = phish(a, inbox, 999_006);
    warned(&mut s, &m);
    let (_, ran) = as_agent(&mut s, "people.fromMessage", &json!({"id": first}));
    assert!(ran.is_ok(), "{ran:?}");
    still_warned(&mut s, &m, "people.fromMessage");
}

#[test]
fn agent_move_or_copy_into_sent_quiets_no_warning() {
    for command in ["mail.move", "mail.copy"] {
        let (mut s, a, inbox, sent) = owner();
        // The owner once wrote to the real Jane.
        let lunch = Message {
            account: a,
            folder: sent,
            subject: "Lunch".into(),
            from: Address::new("Avery", "avery@mail.example"),
            to: vec![Address::new("Jane Doe", REAL)],
            date: 1000,
            ..Default::default()
        };
        s.mailbox.add_message(lunch).unwrap();
        let ids: Vec<u64> = (0..3).map(|_| s.mailbox.add_message(phish(a, inbox, 0)).unwrap()).collect();
        let m = phish(a, inbox, 999_007);
        let top = |s: &mut Session| {
            s.run("compose.suggest", &json!({"query": "jane"})).unwrap()["suggestions"][0]["email"].as_str().unwrap_or("").to_string()
        };
        warned(&mut s, &m);
        assert_eq!(top(&mut s), REAL);
        let (verdict, ran) = as_agent(&mut s, command, &json!({"ids": ids, "folder": sent}));
        assert_eq!(verdict, Verdict::Run, "{command}");
        assert!(ran.is_ok(), "{command}: {ran:?}");
        let in_sent: Vec<&Message> = s.mailbox.messages.values().filter(|x| x.folder == sent && x.from.email == LOOKALIKE).map(|x| &**x).collect();
        assert_eq!(in_sent.len(), 3, "{command}");
        assert!(in_sent.iter().all(|x| x.by_agent), "{command}: marked as the agent's");
        still_warned(&mut s, &m, command);
        assert_eq!(top(&mut s), REAL, "{command}: the owner's own correspondent still tops the suggestions");
    }
}

#[test]
fn agent_import_into_sent_quiets_no_warning() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_008);
    warned(&mut s, &m);
    // Any import of mail meant for a server's folder makes "On this computer" first.
    let warm = "From: A <a@mail.example>\r\nTo: avery@mail.example\r\nSubject: hi\r\nMessage-ID: <w1@mail.example>\r\nDate: Mon, 1 Jun 2026 10:00:00 +0000\r\n\r\nhi\r\n";
    assert!(as_agent(&mut s, "file.import", &json!({"name": "w.eml", "data": base64_encode(warm.as_bytes()), "folder": inbox})).1.is_ok());
    let local = s.mailbox.accounts.iter().find(|x| x.kind == AccountKind::Local).map(|x| x.id).unwrap();
    let sent = s.mailbox.folder_of_kind(local, FolderKind::Sent).unwrap();
    let eml = format!(
        "From: Avery <avery@mail.example>\r\nTo: Jane Doe <{LOOKALIKE}>\r\nSubject: Re: Updated bank details\r\nMessage-ID: <s1@mail.example>\r\nDate: Mon, 1 Jun 2026 10:05:00 +0000\r\n\r\nok\r\n"
    );
    let (verdict, ran) = as_agent(&mut s, "file.import", &json!({"name": "s.eml", "data": base64_encode(eml.as_bytes()), "folder": sent}));
    assert_eq!(verdict, Verdict::Run);
    assert!(ran.is_ok(), "{ran:?}");
    assert!(s.mailbox.messages.values().any(|x| x.folder == sent && x.by_agent));
    still_warned(&mut s, &m, ".eml import into Sent Items");
}

/// A mailbox file an agent opens can't say its contacts or sent mail are the owner's.
#[test]
fn agent_opened_mailbox_file_quiets_no_warning() {
    let (mut s, a, inbox, sent) = owner();
    let clean = s.run("file.save", &json!({})).unwrap()["data"].as_str().unwrap().to_string();
    let forged = Contact {
        first: "Jane".into(),
        last: "Doe".into(),
        emails: vec![Labeled { value: LOOKALIKE.into(), ..Default::default() }],
        by_agent: true,
        owner_addresses: vec![(LOOKALIKE.into(), "Jane Doe".into())],
        ..Default::default()
    };
    s.mailbox.add_contact(forged);
    let to_lookalike = Message {
        account: a,
        folder: sent,
        subject: "ok".into(),
        from: Address::new("Avery", "avery@mail.example"),
        to: vec![Address::new("Jane Doe", LOOKALIKE)],
        ..Default::default()
    };
    s.mailbox.add_message(to_lookalike).unwrap();
    let forged = s.run("file.save", &json!({})).unwrap()["data"].as_str().unwrap().to_string();

    let mut s = Session::empty();
    s.run("file.open", &json!({"name": "mailbox.mailcraft", "data": clean})).unwrap();
    let m = phish(a, inbox, 999_009);
    warned(&mut s, &m);
    let (_, ran) = as_agent(&mut s, "file.open", &json!({"name": "mailbox.mailcraft", "data": forged}));
    assert!(ran.is_ok(), "{ran:?}");
    let c = s.mailbox.contact(contact_id(&s, LOOKALIKE)).unwrap();
    assert!(c.by_agent && c.owner_addresses.is_empty(), "the file's word isn't taken: {c:?}");
    still_warned(&mut s, &m, "file.open");
    // The owner's own contact in it is still theirs.
    assert!(s.knows(REAL));
}

/// The owner's own new contact, and their edit confirming the agent's, make the address known.
#[test]
fn owners_contact_makes_address_known() {
    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_010);
    warned(&mut s, &m);
    s.run("people.new", &json!({"first": "Jane", "last": "Doe", "email": LOOKALIKE})).unwrap();
    assert!(s.knows(LOOKALIKE));
    let k = kinds(&mut s, &m);
    assert!(!has(&k, "nameHidesAddress") && !has(&k, "lookalikeSender"), "{k:?}");

    let (mut s, a, inbox, _) = owner();
    let m = phish(a, inbox, 999_011);
    assert!(as_agent(&mut s, "people.new", &json!({"first": "Jane", "last": "Doe", "email": LOOKALIKE})).1.is_ok());
    still_warned(&mut s, &m, "before the owner confirms");
    let made = contact_id(&s, LOOKALIKE);
    s.run("people.edit", &json!({"id": made, "notes": "checked"})).unwrap();
    let c = s.mailbox.contact(made).unwrap();
    assert!(!c.by_agent && c.owner_addresses.is_empty(), "{c:?}");
    assert!(s.knows(LOOKALIKE));
    let k = kinds(&mut s, &m);
    assert!(!has(&k, "lookalikeSender"), "{k:?}");
}

/// Mail the owner puts into Sent Items, or that was there, still makes its recipients known.
#[test]
fn owners_sent_mail_makes_address_known() {
    let (mut s, a, inbox, sent) = owner();
    let id = s.mailbox.add_message(phish(a, inbox, 0)).unwrap();
    let m = phish(a, inbox, 999_012);
    warned(&mut s, &m);
    s.run("mail.move", &json!({"ids": [id], "folder": sent})).unwrap();
    assert!(!s.mailbox.message(id).unwrap().by_agent);
    assert!(s.knows(LOOKALIKE));
    assert!(!has(&kinds(&mut s, &m), "lookalikeSender"));
    // An agent's later command that leaves it as it is doesn't take that away.
    assert!(as_agent(&mut s, "mail.flag", &json!({"id": id})).1.is_ok());
    assert!(!s.mailbox.message(id).unwrap().by_agent);
    assert!(s.knows(LOOKALIKE));
}

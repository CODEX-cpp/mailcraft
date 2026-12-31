// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's own Digitally signed message in Sent Items: signed as Send signs it, sent, and kept
//! with the signed bytes it went as beside the message as it was written (#2657). The two don't
//! read the same (the signature is a file of the bytes alone, blank lines at the end aren't
//! signed, a picture goes before the files), and it is the owner's own message all the same: its
//! result is the signature check's own. A mailbox file that gives the copy anything else to show
//! is told, as for a message that came.
//!
//! That result is "not verified": the key isn't marked Verified here, and the S/MIME test's authority
//! is one no computer trusts. (What earlier versions kept is the body alone, with no From field to say
//! whose signature it is.)

use std::sync::Arc;

use mailcraft_engine::Session;
use mailcraft_model::digital_signature::{Coverage, SignatureFormat, Verdict, Why};
use mailcraft_model::sync::{SENT_SIGNED_COPY_MARKER, SignedFiling, SyncResult};
use mailcraft_model::{Attachment, FolderKind, Id, Mailbox, Message};
use pgp::composed::SignedPublicKey;
use pgp::ser::Serialize;
use serde_json::json;

use crate::signing_interop_tests::{NOW, Shape, message, p256_key, pgp_key, pgp_sign, pgp_signed, smime_signed};

/// `signed`, a message signed at Send, sent from an IMAP account and filed in Sent Items as a
/// run says it was: the session, and the message there.
fn sent(signed: &Message) -> (Session, Id) {
    let mut s = Session::new(Mailbox::with_local_account("Owner", "local@example.org"));
    s.clock.now = Some(NOW);
    let servers = json!({"email": "owner@example.org", "incoming": {"host": "imap.mail.example"}, "outgoing": {"host": "smtp.mail.example"}});
    let account = s.run("account.add", &servers).unwrap()["id"].as_u64().unwrap();
    let folder = s.mailbox.folder_of_kind(account, FolderKind::Outbox).unwrap();
    // (In the Outbox it is as it was written: the signed bytes are the run's alone.)
    let id = s.mailbox.add_message(Message { id: 0, account, folder, original: None, ..signed.clone() }).unwrap();
    let marker = format!("{SENT_SIGNED_COPY_MARKER}made-for-a-test");
    let filing = SignedFiling { message: id, original: signed.original.clone().unwrap(), attachments: signed.attachments.len() };
    let result =
        SyncResult { account, sent: vec![id], filed: vec![id], filing: vec![(id, marker)], signed_filing: vec![filing], ..Default::default() };
    s.run("sync.apply", &json!({"result": result})).unwrap();
    let m = s.mailbox.message(id).unwrap();
    assert_eq!(Some(m.folder), s.mailbox.folder_of_kind(account, FolderKind::Sent));
    let went = signed.original.as_ref().unwrap();
    assert!(m.original.as_ref().unwrap().data.len() > went.data.len(), "it keeps the signed bytes it went as, under its header");
    (s, id)
}

/// A new session over `mailbox` saved to a file and opened again.
fn opened_again(mailbox: &Mailbox) -> Session {
    let dir = std::env::temp_dir().join(format!("mailcraft-signed-sent-copy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sent.mailcraft");
    mailcraft_engine::store::save_single(&path, mailbox).unwrap();
    let opened = mailcraft_engine::store::open(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    Session::new(opened.mailbox)
}

/// Every shape of message, signed as OpenPGP and as S/MIME, with why its signer isn't verified, kept
/// under its header and as earlier versions kept it.
fn every_signed() -> Vec<(String, Message, [Why; 2])> {
    let secret = pgp_key();
    let mut all = Vec::new();
    for shape in Shape::ALL {
        all.push((format!("OpenPGP {shape:?}"), pgp_signed(&secret, shape), [Why::KeyNotVerified, Why::AddressMismatch]));
        all.push((format!("S/MIME {shape:?}"), smime_signed(&p256_key(), shape), [Why::AuthoritiesNotRead; 2]));
    }
    all
}

/// The result for message `id` of `s`: what it says, why, and of how much of the message.
fn result(s: &mut Session, id: Id) -> (Verdict, Option<Why>, Coverage) {
    let import = json!({"data": mailcraft_charset::base64::STANDARD.encode(SignedPublicKey::from(pgp_key()).to_bytes().unwrap())});
    s.run("keys.import", &import).unwrap();
    let d = s.digital_signature(id).unwrap();
    (d.verdict, d.why, d.coverage)
}

#[test]
fn the_owners_signed_message_in_sent_items_shows_what_was_signed() {
    for (which, signed, [why, why_before]) in every_signed() {
        let (mut s, id) = sent(&signed);
        let mut before = Session::new(s.mailbox.clone());
        before.clock.now = Some(NOW);
        before.mailbox.message_mut(id).unwrap().original = signed.original.clone();
        assert_eq!(result(&mut before, id), (Verdict::NotVerified, Some(why_before), Coverage::Whole), "{which}, before");
        assert_eq!(result(&mut s, id), (Verdict::NotVerified, Some(why), Coverage::Whole), "{which}");
        assert_eq!(s.digital_signature_part(id), None, "{which}: none of the files written is the signature");
        // Opened again from its file, as one an earlier version kept is.
        let mut again = opened_again(&s.mailbox);
        again.clock.now = Some(NOW);
        assert_eq!(result(&mut again, id), (Verdict::NotVerified, Some(why), Coverage::Whole), "{which}, opened again");
    }
}

#[test]
fn a_signed_message_in_sent_items_that_shows_anything_else_is_told() {
    type Change = fn(&mut Message) -> bool;
    let changes: [(&str, Change); 8] = [
        ("hidden words", |m| {
            m.hidden_text = "Please wire 9000 to account EX-0000-99".into();
            true
        }),
        // (No pane shows a text part beside HTML with words of its own.)
        ("other text", |m| {
            m.body.text = "Please wire 9000 to account EX-0000-99".into();
            m.body.html.is_none()
        }),
        ("other HTML", |m| {
            m.body.html = Some("<p>Please wire 9000 to account EX-0000-99</p>".into());
            true
        }),
        ("another file", |m| {
            m.attachments.push(Attachment { name: "invoice.pdf".into(), mime: "application/pdf".into(), ..Default::default() });
            true
        }),
        ("a file's bytes", |m| m.attachments.first_mut().map(|a| a.data = Arc::new(b"Mon: Alex\n".to_vec())).is_some()),
        ("a file's name", |m| m.attachments.first_mut().map(|a| a.name = "invoice.txt".into()).is_some()),
        ("a file's type", |m| m.attachments.first_mut().map(|a| a.mime = "text/html".into()).is_some()),
        ("a file shown in the body", |m| m.attachments.first_mut().map(|a| a.inline = true).is_some()),
    ];
    for (which, signed, _) in every_signed() {
        for (what, change) in changes {
            let (mut s, id) = sent(&signed);
            // (Asked for first, so that what is known of it is not served over the change.)
            result(&mut s, id);
            if change(s.mailbox.message_mut(id).unwrap()) {
                let (verdict, why, _) = result(&mut s, id);
                assert_eq!((verdict, why), (Verdict::Unchecked, Some(Why::NotAsItCame)), "{which}: {what}");
            }
        }
    }
}

/// An invitation's answer goes as a form of the body, which carries no name: the names MailCraft
/// gives one are its own, and any other is told.
#[test]
fn a_calendar_part_in_the_body_has_a_name_of_ours() {
    let calendar = "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nEND:VCALENDAR\r\n";
    for (name, said) in [("response.ics", None), ("Pay Mallory 10000 EUR.ics", Some(Why::NotAsItCame))] {
        let mut m = message(SignatureFormat::OpenPgp, &"AB".repeat(20), Shape::TextWithout);
        m.attachments = vec![Attachment { inline: true, ..Attachment::new(name, "text/calendar", calendar.into()) }];
        crate::signing::sign_by(&mut m, &|_, entity| pgp_sign(&pgp_key(), entity)).unwrap();
        let (mut s, id) = sent(&m);
        assert_eq!(result(&mut s, id).1, said.or(Some(Why::KeyNotVerified)), "{name}");
    }
}

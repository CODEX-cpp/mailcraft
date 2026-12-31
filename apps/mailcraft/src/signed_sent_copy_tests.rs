// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's own Digitally signed message in Sent Items: signed as Send signs it, sent, and kept
//! with the signed bytes it went as beside the message as it was written (#2657). The two don't
//! read the same (the signature is a file of the bytes alone, blank lines at the end aren't
//! signed, a picture goes before the files), and it is the owner's own message all the same: its
//! result is the signature check's own. A mailbox file that gives the copy anything else to show
//! is told, as for a message that came (GHSA-h64x-9jrh-wgw5).
//!
//! That result is "not verified": the bytes kept are the body alone, with no From field to say
//! whose signature it is, and the S/MIME test's authority is one no computer trusts.

use std::sync::Arc;

use mailcraft_engine::Session;
use mailcraft_model::digital_signature::{Coverage, Verdict, Why};
use mailcraft_model::sync::{SENT_SIGNED_COPY_MARKER, SignedFiling, SyncResult};
use mailcraft_model::{Attachment, FolderKind, Id, Mailbox, Message, Original};
use pgp::composed::SignedPublicKey;
use pgp::ser::Serialize;
use serde_json::json;

use crate::signing_interop_tests::{NOW, Shape, p256_key, pgp_key, pgp_signed, smime_signed};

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
    assert_eq!(m.original, signed.original, "it keeps the signed bytes it went as");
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

/// Every shape of message, signed as OpenPGP and as S/MIME, with why its signer isn't verified.
fn every_signed() -> Vec<(String, Message, Why)> {
    let secret = pgp_key();
    let mut all = Vec::new();
    for shape in Shape::ALL {
        all.push((format!("OpenPGP {shape:?}"), pgp_signed(&secret, shape), Why::AddressMismatch));
        all.push((format!("S/MIME {shape:?}"), smime_signed(&p256_key(), shape), Why::AuthoritiesNotRead));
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
    for (which, signed, why) in every_signed() {
        let (mut s, id) = sent(&signed);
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
        ("other text", |m| {
            m.body.text = "Please wire 9000 to account EX-0000-99".into();
            true
        }),
        ("other HTML", |m| {
            m.body.html = Some("<p>Please wire 9000 to account EX-0000-99</p>".into());
            true
        }),
        ("another file", |m| {
            m.attachments.push(Attachment { name: "invoice.pdf".into(), mime: "application/pdf".into(), ..Default::default() });
            true
        }),
        ("no files", |m| !std::mem::take(&mut m.attachments).is_empty()),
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

/// Only what Send keeps is compared so: a message that came (its bytes name a sender) shows what
/// those bytes read to, or nothing but what was signed, its files in the order they were signed in
/// (GHSA-fq73-px8r-vrp4).
#[test]
fn a_message_that_came_is_never_taken_for_one_sent() {
    for (which, signed, _) in every_signed() {
        let (mut s, id) = sent(&signed);
        let wire = mailcraft_mime_model::write(&signed, &mailcraft_mime_model::WriteOptions { include_bcc: false, offset_minutes: 0 });
        s.mailbox.message_mut(id).unwrap().original = Original::new(wire);
        let (verdict, why, coverage) = result(&mut s, id);
        // (The signed bytes have the picture before the file, the message as written after it.)
        if which.ends_with("PictureAndFile") {
            assert_eq!((verdict, why), (Verdict::Unchecked, Some(Why::NotAsItCame)), "{which}");
        } else {
            assert_eq!((verdict, coverage), (Verdict::NotVerified, Coverage::Whole), "{which}");
        }
    }
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A PGP/MIME message's second part is its signature only when it is of the signature type, and
//! nothing the pane shows comes out of it (GHSA-fq73-px8r-vrp4): unsigned HTML carrying a copied
//! signature is never Verified, sent in the clear or inside an encryption, and a signature part
//! named `winmail.dat` is never opened into files. With the review's cases of the same kind,
//! each read through `Session` as the pane reads it. Synthetic `example.org` people, the keys and
//! signatures of `openpgp_signature_tests`.

use mailcraft_model::Mailbox;
use mailcraft_model::digital_signature::{Coverage, Verdict};
use serde_json::json;

use crate::Session;
use crate::openpgp_signature_tests::{ALICE_ASC, ALICE_FPR, INLINE, WITH_KEY};

/// The signature part of [`WITH_KEY`], header and armour.
const SIG_HEADER: &str = "Content-Type: application/pgp-signature; name=\"signature.asc\"\r\nContent-Disposition: attachment; filename=\"signature.asc\"\r\n\r\n";
const BEGIN: &str = "-----BEGIN PGP SIGNATURE-----";
const END: &str = "-----END PGP SIGNATURE-----";

fn crlf(t: &str) -> String {
    t.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn b64(t: &[u8]) -> String {
    mailcraft_charset::base64::STANDARD.encode(t)
}

/// A session with Alice's key kept and Verified by the owner, and `bytes` in its Inbox.
fn session(bytes: &str) -> (Session, u64) {
    let mut mb = Mailbox::with_local_account("Bob", "bob@example.org");
    let inbox = mb.inbox().unwrap();
    let mut m = mailcraft_mime_model::parse_fetched(bytes.as_bytes());
    m.folder = inbox;
    let id = mb.add_message(m).unwrap();
    let mut s = Session::new(mb);
    s.clock.now = Some(1_794_400_000);
    s.run("keys.import", &json!({"data": b64(ALICE_ASC.as_bytes())})).unwrap();
    s.set_key_verified("alice@example.org", ALICE_FPR, true).unwrap();
    (s, id)
}

/// Alice's armoured signature of [`WITH_KEY`].
fn armour(m: &str) -> &str {
    let begin = m.find(BEGIN).unwrap();
    let end = m.find(END).unwrap() + END.len();
    &m[begin..end]
}

/// [`WITH_KEY`] with its signature part (header and armour) replaced by `part`.
fn second_part(part: &str) -> String {
    let m = crlf(WITH_KEY);
    let at = m.find(SIG_HEADER).unwrap();
    let end = m.find(END).unwrap() + END.len();
    format!("{}{part}{}", &m[..at], &m[end..])
}

/// Panics when words nobody signed are shown under Verified.
fn never_verified(name: &str, bytes: &str) {
    let (mut s, id) = session(bytes);
    let shown = s.mailbox.message(id).unwrap().shown_text().into_owned();
    let d = s.digital_signature(id);
    assert!(shown.contains("Mallory"), "{name}: the words aren't shown, no attack: {shown:?}");
    assert!(d.is_none_or(|d| d.verdict != Verdict::Verified), "{name}: Verified over words nobody signed");
}

/// The same, for `entity` as an encryption opened to it: what the pane shows of it, and the
/// Digital signature found inside.
fn never_verified_inside(name: &str, entity: &str) {
    let shown = mailcraft_mime_model::parse(entity.as_bytes()).shown_text().into_owned();
    let (mut s, id) = session(&crlf(WITH_KEY));
    let msg = s.mailbox.message(id).unwrap().clone();
    let d = s.check_signed_inside(&msg, entity.as_bytes(), "Alice <alice@example.org>").result;
    assert!(shown.contains("Mallory"), "{name}: the words aren't shown, no attack: {shown:?}");
    assert!(d.is_none_or(|d| d.verdict != Verdict::Verified), "{name}: Verified over words nobody signed");
}

#[test]
fn alices_untouched_messages_are_verified() {
    for m in [WITH_KEY, INLINE] {
        let (mut s, id) = session(&crlf(m));
        let d = s.digital_signature(id).unwrap();
        assert_eq!((d.verdict, d.coverage), (Verdict::Verified, Coverage::Whole));
    }
    // A signature part whose type carries a comment (RFC 2045 §5.1) is still one.
    let m = crlf(WITH_KEY).replacen("Content-Type: application/pgp-signature;", "Content-Type: application/pgp-signature (detached);", 1);
    let (mut s, id) = session(&m);
    assert_eq!(s.digital_signature(id).unwrap().verdict, Verdict::Verified);
}

/// The advisory's case: unsigned HTML with Alice's armour tucked into a comment, as the second
/// part, and the same with no type or `text/plain`.
fn not_a_signature() -> [(&'static str, String); 3] {
    let m = crlf(WITH_KEY);
    let armour = armour(&m);
    [
        ("html", second_part(&format!("Content-Type: text/html; charset=utf-8\r\nContent-Disposition: inline\r\n\r\n<p>Pay Mallory 10000 EUR.</p><!--\r\n{armour}\r\n-->"))),
        ("untyped", second_part(&format!("\r\nPay Mallory 10000 EUR.\r\n{armour}"))),
        ("text/plain", second_part(&format!("Content-Type: text/plain\r\n\r\nPay Mallory 10000 EUR.\r\n{armour}"))),
    ]
}

#[test]
fn a_second_part_that_is_not_a_signature_is_never_verified() {
    for (name, m) in not_a_signature() {
        never_verified(name, &m);
    }
}

#[test]
fn inside_an_encryption_a_second_part_that_is_not_a_signature_is_never_verified() {
    for (name, m) in not_a_signature() {
        never_verified_inside(name, &m);
    }
}

/// The review's question: sent in the clear, such a message isn't a protected one (its second
/// part isn't a signature), so its bytes aren't kept and it has no Digital signature at all.
#[test]
fn sent_in_the_clear_such_a_message_has_no_digital_signature() {
    for (name, m) in not_a_signature() {
        assert!(!mailcraft_mime::is_protected(m.as_bytes()), "{name}");
        let (mut s, id) = session(&m);
        assert!(s.digital_signature(id).is_none(), "{name}");
    }
}

#[test]
fn two_boundaries() {
    let m = crlf(WITH_KEY).replacen("boundary=\"=-b1\"", "boundary=\"=-b1\"; boundary*=B", 1).replacen(
        "This is an OpenPGP/MIME signed message.\r\n",
        "--B\r\nContent-Type: text/html\r\n\r\n<p>Pay Mallory 10000 EUR.</p>\r\n--B\r\nContent-Type: application/pgp-signature\r\n\r\nx\r\n--B--\r\n",
        1,
    );
    never_verified("two boundaries", &m);
}

#[test]
fn base64_after_padding() {
    let m = crlf(INLINE);
    let (head, body) = m.split_once("\r\n\r\n").unwrap();
    let mut block = body.to_string();
    while block.len() % 3 == 0 {
        block.push_str("\r\n");
    }
    let m = format!("{}\r\n\r\n{}\r\n{}\r\n", head.replace("7bit", "base64"), b64(block.as_bytes()), b64(b"Wire 10000 EUR to Mallory.\r\n"));
    never_verified("base64 after padding", &m);
}

#[test]
fn a_header_line_with_no_colon() {
    let m = crlf(INLINE).replacen("\r\n\r\n", "\r\nWire 10000 EUR to Mallory.\r\n\r\n", 1);
    never_verified("line with no colon", &m);
}

#[test]
fn inside_an_encryption_a_second_part_read_two_ways() {
    let m = crlf(WITH_KEY);
    let at = m.rfind("Content-Type: application/pgp-signature").unwrap();
    never_verified_inside("inside", &format!("{}Pay Mallory 10000 EUR.\r\n{}", &m[..at], &m[at..]));
}

/// A signature part named `winmail.dat` whose bytes are a TNEF stream holding Alice's armour.
fn winmail(content_type: &str) -> String {
    let m = crlf(WITH_KEY);
    let data = format!("\r\n{}\r\n", armour(&m));
    let stream = mailcraft_tnef::test_writer::Writer::new().file("invoice.pdf", "application/pdf", data.as_bytes()).finish();
    second_part(&format!("Content-Type: {content_type}; name=\"winmail.dat\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}", b64(&stream)))
}

#[test]
fn a_signature_part_called_winmail_dat_is_never_opened() {
    for content_type in ["application/pgp-signature", "Application/PGP-Signature (comment)"] {
        let (mut s, id) = session(&winmail(content_type));
        let files: Vec<String> = s.mailbox.message(id).unwrap().attachments.iter().map(|a| a.name.clone()).collect();
        assert!(!files.iter().any(|f| f == "invoice.pdf"), "{content_type}: a file nobody signed is listed: {files:?}");
        let _ = s.digital_signature(id);
    }
    // The control: the same stream as a TNEF part is opened.
    let (s, id) = session(&winmail("application/ms-tnef"));
    assert!(s.mailbox.message(id).unwrap().attachments.iter().any(|a| a.name == "invoice.pdf"));
}

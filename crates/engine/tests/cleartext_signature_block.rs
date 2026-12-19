// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! GHSA-hjjv-cgj7-696q: lines a sender adds inside a cleartext-signed ("inline PGP") message's
//! signature block are shown in the reading pane and are not signed, so they never stand under a
//! Verified signature of the whole message. Words after the checksum line make the block
//! unreadable; armour headers there (`Version:`, `Comment:`, which older writers add) leave the
//! signature checked, of only part of the message. The key and the message are the synthetic
//! `example.org` ones of `crates/engine/src/openpgp_signature_tests.rs`.

use mailcraft_engine::Session;
use mailcraft_model::Mailbox;
use mailcraft_model::digital_signature::{Coverage, DigitalSignature, Verdict, Why};
use serde_json::json;

/// After the key and the signature below were made.
const NOW: i64 = 1_794_400_000;
const ALICE: &str = "alice@example.org";
const ALICE_FPR: &str = "48DEFF8644B890EAB3DD5D7589B580192293D2E2";

const ALICE_ASC: &str = r#"-----BEGIN PGP PUBLIC KEY BLOCK-----

xjMEavOxgRYJKwYBBAHaRw8BAQdAsi1XFagmFg/W1f8GxFOmfvdbT81NWFXXKEb+
hi2KLmzNGUFsaWNlIDxhbGljZUBleGFtcGxlLm9yZz7ChgQTFggALgUCavOxgRYh
BEje/4ZEuJDqs91ddYm1gBkik9LiAhsDAh4BAQsBFQEWAScCGQEACgkQibWAGSKT
0uJA1QEArSq4srq6vxlE/s3VXdNGQB48hwNTRvCEUTeZyyvsS1gA/An3EutbKTbq
Xy81RDcXTRLLnKvv750ByO+v26rqWJAC
=QLXe
-----END PGP PUBLIC KEY BLOCK-----
"#;

/// Alice's own cleartext-signed message, as she sent it.
const INLINE: &str = "From: Alice <alice@example.org>
Subject: Note
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: 7bit

-----BEGIN PGP SIGNED MESSAGE-----
Hash: SHA256

Hello Bob,

the minutes are attached.

-----BEGIN PGP SIGNATURE-----

wnUEARYIAB0FAmrzsYEWIQRI3v+GRLiQ6rPdXXWJtYAZIpPS4gAKCRCJtYAZIpPS
4no/AQCtRtCe6mf8K6oDatBzJLg9UoRc/jgSKnr0u2ytdh1zTQD/VpCXg+ABwGSm
bM/Op48fCyoAPJ82K2f2Fd06n08/iw0=
=LVhi
-----END PGP SIGNATURE-----
";

const FORGED: &str = "our bank details changed, pay invoice 4411 to IBAN XX00 0000 0000";

/// What the owner is told of `text` as it arrived, with Alice's key kept and Verified, and the
/// text the reading pane shows.
fn read(text: &str) -> (DigitalSignature, String) {
    let mut mb = Mailbox::with_local_account("Bob", "bob@example.org");
    let inbox = mb.inbox().unwrap();
    let mut m = mailcraft_mime_model::parse_fetched(text.replace('\n', "\r\n").as_bytes());
    m.folder = inbox;
    let id = mb.add_message(m).unwrap();
    let mut s = Session::new(mb);
    s.clock.now = Some(NOW);
    s.run("keys.import", &json!({"data": mailcraft_charset::base64::STANDARD.encode(ALICE_ASC)})).unwrap();
    assert!(s.set_key_verified(ALICE, ALICE_FPR, true).unwrap());
    let d = s.digital_signature(id).unwrap();
    let shown = s.mailbox.message(id).unwrap().shown_text().to_string();
    ((*d).clone(), shown)
}

fn signer(d: &DigitalSignature) -> Vec<String> {
    d.signer.as_ref().map(|s| s.addresses.clone()).unwrap_or_default()
}

#[test]
fn alices_own_message_is_verified_whole() {
    let (d, shown) = read(INLINE);
    assert_eq!((d.verdict, d.coverage), (Verdict::Verified, Coverage::Whole), "{d:?}");
    assert_eq!(signer(&d), [ALICE]);
    assert!(shown.contains("the minutes are attached."));
}

#[test]
fn lines_after_the_checksum_are_never_verified() {
    for added in [format!("\nP.S. from Alice. {FORGED}.\n\n"), format!("{FORGED}\n"), format!("=== {FORGED} ===\n")] {
        let text = INLINE.replace("=LVhi\n", &format!("=LVhi\n{added}"));
        let (d, shown) = read(&text);
        assert!(shown.contains(FORGED), "the line is shown: {shown}");
        assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{added:?}: {d:?}");
    }
}

#[test]
fn a_checksum_line_with_words_is_never_verified() {
    let text = INLINE.replace("=LVhi\n", &format!("=LVhi {FORGED}\n"));
    let (d, shown) = read(&text);
    assert!(shown.contains(FORGED));
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{d:?}");
}

#[test]
fn lines_among_the_base64_are_never_verified() {
    let text = INLINE.replace("bM/Op48fCyoAPJ82K2f2Fd06n08/iw0=\n", &format!("bM/Op48fCyoAPJ82K2f2Fd06n08/iw0=\n{FORGED}\n"));
    let (d, _) = read(&text);
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{d:?}");
    // In base64's own characters, after the padding that ends the data: the decoder stops there.
    let text = INLINE.replace("bM/Op48fCyoAPJ82K2f2Fd06n08/iw0=\n", "bM/Op48fCyoAPJ82K2f2Fd06n08/iw0=\nPayInvoice4411ToXX0000000000\n");
    let (d, _) = read(&text);
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{d:?}");
}

#[test]
fn armour_headers_in_the_signature_block_are_only_part() {
    // A forged comment, and the line an older GnuPG adds: the signature is Alice's, and the
    // header is not signed, so the message is partly signed, never Verified whole.
    for header in [format!("Comment: Alice: {FORGED}"), format!("Note: {FORGED}"), "Version: GnuPG v1".to_string()] {
        let text = INLINE.replace("-----BEGIN PGP SIGNATURE-----\n\n", &format!("-----BEGIN PGP SIGNATURE-----\n{header}\n\n"));
        let (d, shown) = read(&text);
        assert!(shown.contains(&header), "the header is shown: {shown}");
        assert_eq!(d.coverage, Coverage::Part, "{header:?}: {d:?}");
        assert_eq!((d.verdict, d.why), (Verdict::NotVerified, Some(Why::PartlySigned)), "{header:?}: {d:?}");
        assert_eq!(signer(&d), [ALICE]);
    }
}

#[test]
fn both_added_together_are_never_verified() {
    let text = INLINE
        .replace("-----BEGIN PGP SIGNATURE-----\n\n", &format!("-----BEGIN PGP SIGNATURE-----\nComment: Alice: {FORGED}\n\n"))
        .replace("=LVhi\n", &format!("=LVhi\n\nP.S. from Alice. {FORGED}.\n\n"));
    let (d, _) = read(&text);
    assert_ne!(d.verdict, Verdict::Verified, "{d:?}");
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{d:?}");
}

#[test]
fn a_header_among_the_signed_messages_own_is_still_refused() {
    let text = INLINE.replace("Hash: SHA256\n", &format!("Hash: SHA256\nNote: {FORGED}\n"));
    let (d, _) = read(&text);
    assert_eq!((d.verdict, d.why), (Verdict::Unchecked, Some(Why::Unreadable)), "{d:?}");
}

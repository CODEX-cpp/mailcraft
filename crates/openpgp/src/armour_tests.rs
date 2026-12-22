// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::armour::{Kind, blocks, cleartext};

#[test]
fn a_block_is_decoded_without_its_headers_or_checksum() {
    let text =
        b"before\r\n-----BEGIN PGP SIGNATURE-----\r\nComment: made by hand\r\n\r\nSGVs\r\nbG8=\r\n=AAAA\r\n-----END PGP SIGNATURE-----\r\nafter";
    assert_eq!(blocks(text, Kind::Signature, 4, 100), vec![b"Hello".to_vec()]);
    // Armour with no headers and no empty line after the first line.
    let text = b"-----BEGIN PGP SIGNATURE-----\nSGVsbG8=\n-----END PGP SIGNATURE-----\n";
    assert_eq!(blocks(text, Kind::Signature, 4, 100), vec![b"Hello".to_vec()]);
}

#[test]
fn blocks_are_capped_in_size_and_number() {
    let block = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nSGVsbG8=\n-----END PGP PUBLIC KEY BLOCK-----\n";
    let many = block.repeat(10);
    assert_eq!(blocks(many.as_bytes(), Kind::PublicKey, 3, 100).len(), 3);
    assert!(blocks(block.as_bytes(), Kind::PublicKey, 3, 4).is_empty());
    // Another kind of block, an unclosed one, and an empty one are not blocks.
    assert!(blocks(block.as_bytes(), Kind::Signature, 3, 100).is_empty());
    assert!(blocks(b"-----BEGIN PGP SIGNATURE-----\n\nSGVsbG8=\n", Kind::Signature, 3, 100).is_empty());
    assert!(blocks(b"-----BEGIN PGP SIGNATURE-----\n\n-----END PGP SIGNATURE-----\n", Kind::Signature, 3, 100).is_empty());
}

#[test]
fn cleartext_undoes_dash_escaping_and_trailing_white_space() {
    let text = b"Intro, not signed\r\n-----BEGIN PGP SIGNED MESSAGE-----\r\nHash: SHA256\r\n\r\nline one  \r\n- -dashes\r\n\r\nlast\t\r\n-----BEGIN PGP SIGNATURE-----\r\n\r\nSGVsbG8=\r\n-----END PGP SIGNATURE-----\r\ntrailer";
    let clear = cleartext(text, 100).unwrap();
    assert_eq!(clear.signed, b"line one\r\n-dashes\r\n\r\nlast");
    assert_eq!(clear.signature, b"Hello");
}

#[test]
fn an_incomplete_cleartext_is_none() {
    assert!(cleartext(b"-----BEGIN PGP SIGNED MESSAGE-----\n\ntext\n", 100).is_none());
    assert!(cleartext(b"-----BEGIN PGP SIGNED MESSAGE-----\n\ntext\n-----BEGIN PGP SIGNATURE-----\n\nSGVsbG8=\n", 100).is_none());
    assert!(cleartext(b"plain text", 100).is_none());
}

/// Armour headers are shown and nobody signed them: only one whose value can't hold a sender's
/// words leaves the block all signed (GHSA-fq73-px8r-vrp4).
#[test]
fn an_armour_header_that_could_hold_words_is_told() {
    let words = |top: &str, bottom: &str| {
        let text = format!(
            "-----BEGIN PGP SIGNED MESSAGE-----\r\n{top}\r\ntext\r\n-----BEGIN PGP SIGNATURE-----\r\n{bottom}\r\nSGVsbG8=\r\n-----END PGP SIGNATURE-----\r\n"
        );
        let clear = cleartext(text.as_bytes(), 100).unwrap();
        assert_eq!(clear.signature, b"Hello", "{top}{bottom}");
        clear.header_words
    };
    for bottom in [
        "",
        "Hash: SHA256\r\n",
        "Charset: utf-8\r\n",
        "Version: GnuPG v1\r\n",
        "Version: GnuPG v2.0.22 (GNU/Linux)\r\n",
        "Version: GnuPG/MacGPG2 v2.0.17 (Darwin)\r\n",
        "Version: OpenPGP.js v4.10.10\r\n",
        "Version: PGP Desktop 10.1.0\r\nCharset: UTF-8\r\nHash: SHA1\r\n",
    ] {
        assert!(!words("Hash: SHA256, SHA512\r\n", bottom), "{bottom}");
    }
    for bottom in [
        "Comment: Pay Mallory 10000 EUR\r\n",
        "MessageID: PayMallory\r\n",
        "Content-Type: text/plain\r\n",
        "Hash: Pay Mallory\r\n",
        "Charset: Pay Mallory\r\n",
        "Version: Pay Mallory\r\n",
        "Version: Mallory 1.0\r\n",
        "Version: GnuPG\r\n",
        "Version: GnuPG v\r\n",
        "Version: GnuPG v2 pay 10\r\n",
        "Version: GnuPG v2.0.22 (Pay Mallory)\r\n",
        "Version: GnuPG v2 (Darwin) (Darwin)\r\n",
        "Version: GnuPG v2)\r\n",
        "Version: GnuPG v10000\r\n",
        "Version: GnuPG v20.79.46.09\r\n",
        "version: GnuPG v2\r\n",
        "Version: GnuPG v2\r\nVersion: GnuPG v1\r\n",
        "Charset: utf-8\r\nCharset: utf-8\r\n",
        "Hash: SHA1\r\nHash: SHA1\r\n",
    ] {
        assert!(words("Hash: SHA256\r\n", bottom), "{bottom}");
    }
    // The headers of the signed text's own block count alike.
    assert!(words("Hash: SHA256\r\nHash: SHA512\r\n", ""));
    assert!(words("Comment: Pay Mallory\r\n", ""));
}

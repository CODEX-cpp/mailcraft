// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! OpenPGP armour (RFC 9580 §6.2) and the Cleartext Signature Framework (RFC 9580 §7), read
//! here rather than in rPGP so that every size is ours to cap: the lines of a block are found,
//! its base64 is decoded up to a limit, and a cleartext-signed text is given back as the bytes
//! that were signed. Linear in the input; nothing here fails on any bytes.

use crate::mime;

/// The kinds of armour block this crate reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Signature,
    PublicKey,
    PrivateKey,
    /// An encrypted (or otherwise whole) OpenPGP message.
    Message,
}

impl Kind {
    fn label(self) -> &'static [u8] {
        match self {
            Kind::Message => b"MESSAGE",
            Kind::Signature => b"SIGNATURE",
            Kind::PublicKey => b"PUBLIC KEY BLOCK",
            Kind::PrivateKey => b"PRIVATE KEY BLOCK",
        }
    }
}

/// One line of `text`: its bytes without the line break, and without the white space it ends
/// in as well.
struct Line<'a> {
    raw: &'a [u8],
    text: &'a [u8],
    /// Where it starts in the text, and where the next line starts.
    start: usize,
    next: usize,
}

fn lines(text: &[u8]) -> impl Iterator<Item = Line<'_>> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        if at >= text.len() {
            return None;
        }
        let rest = text.get(at..).unwrap_or_default();
        let len = rest.iter().position(|b| *b == b'\n');
        let raw = rest.get(..len.unwrap_or(rest.len())).unwrap_or_default();
        let start = at;
        at = len.map_or(text.len(), |n| at.saturating_add(n).saturating_add(1));
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        Some(Line { raw, text: trim_end(raw), start, next: at })
    })
}

/// `line` without the spaces, tabs and CR it ends in.
pub(crate) fn trim_end(line: &[u8]) -> &[u8] {
    let end = line.iter().rposition(|b| !matches!(b, b' ' | b'\t' | b'\r')).map_or(0, |i| i.saturating_add(1));
    line.get(..end).unwrap_or_default()
}

fn marker(edge: &[u8], label: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(label.len().saturating_add(20));
    m.extend_from_slice(b"-----");
    m.extend_from_slice(edge);
    m.extend_from_slice(b" PGP ");
    m.extend_from_slice(label);
    m.extend_from_slice(b"-----");
    m
}

/// The decoded contents of every armour block of `kind` in `text`, at most `max_blocks`, each
/// at most `limit` bytes (a larger one is skipped). A byte-order mark before a line is allowed.
pub(crate) fn blocks(text: &[u8], kind: Kind, max_blocks: usize, limit: usize) -> Vec<Vec<u8>> {
    let begin = marker(b"BEGIN", kind.label());
    let end = marker(b"END", kind.label());
    let mut out = Vec::new();
    if max_blocks == 0 {
        return out;
    }
    let mut inside: Option<Body> = None;
    for line in lines(text) {
        let line_text = line.text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line.text);
        match inside.as_mut() {
            None if line_text == begin.as_slice() => inside = Some(Body::new(limit)),
            None => {}
            Some(body) if line_text == end.as_slice() => {
                if let Some(bytes) = body.finish() {
                    out.push(bytes);
                    if out.len() >= max_blocks {
                        return out;
                    }
                }
                inside = None;
            }
            Some(body) if line_text == begin.as_slice() => *body = Body::new(limit),
            Some(body) => body.line(line_text),
        }
    }
    out
}

/// The base64 of one block as its lines come: armour headers until the first empty line, then
/// data until the checksum line (`=` and four characters), which RFC 9580 lets a reader ignore.
/// How the block was written is noted besides, for one whose lines are shown ([`cleartext`]):
/// [`blocks`] doesn't look at it, for a key, an Encrypted message or a PGP/MIME signature part is
/// never shown as text.
struct Body {
    in_headers: bool,
    data: Vec<u8>,
    limit: usize,
    too_large: bool,
    done: bool,
    /// Armour headers came before the data (RFC 9580 §6.2.2.2: `Version:`, `Comment:`, …).
    headers: bool,
    /// A line that is none of the block's own: not base64 (padded only at the end of the data),
    /// not one checksum line of `=` and four characters, and not empty. Its words are passed
    /// over here, and would be shown.
    stray: bool,
    /// A data line ended in `=` padding: the base64 is over.
    padded: bool,
    /// How long the first data line is, and the last one so far; none: 0.
    columns: usize,
    last: usize,
    /// The data isn't lines of one length and a last one that may be shorter.
    ragged: bool,
    /// The checksum line, when there is one.
    checksum: Option<Vec<u8>>,
}

/// How long a data line of armour is, in the programs that write signatures: 60 in OpenPGP.js,
/// 64 in GnuPG and rPGP; 76 is the longest RFC 9580 §6 allows.
const COLUMNS: [usize; 3] = [60, 64, 76];

/// Whether `line` is a line of base64 data: the alphabet's characters, then at most two `=`.
fn base64_line(line: &[u8]) -> bool {
    let data = line.strip_suffix(b"==").or_else(|| line.strip_suffix(b"=")).unwrap_or(line);
    data.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

/// Whether `line` is an armour checksum (RFC 9580 §6.1): `=` and four characters of base64.
fn checksum_line(line: &[u8]) -> bool {
    line.len() == 5 && line.first() == Some(&b'=') && line.iter().skip(1).all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

/// The checksum line of an armoured `bytes`: `=` and their CRC-24 in base64 (RFC 9580 §6.1).
fn checksum(bytes: &[u8]) -> Vec<u8> {
    const START: u32 = 0x00b7_04ce;
    const POLYNOMIAL: u32 = 0x0086_4cfb;
    let crc = bytes.iter().fold(START, |crc, byte| {
        (0..8).fold(crc ^ (u32::from(*byte) << 16), |crc, _| {
            let next = (crc << 1) & 0x00ff_ffff;
            if crc & 0x0080_0000 == 0 { next } else { next ^ POLYNOMIAL }
        })
    });
    let [_, crc @ ..] = crc.to_be_bytes();
    [b"=".to_vec(), mime::to_base64(&crc)].concat()
}

impl Body {
    fn new(limit: usize) -> Body {
        Body {
            in_headers: true,
            data: Vec::new(),
            limit,
            too_large: false,
            done: false,
            headers: false,
            stray: false,
            padded: false,
            columns: 0,
            last: 0,
            ragged: false,
            checksum: None,
        }
    }

    fn line(&mut self, line: &[u8]) {
        if self.too_large {
            return;
        }
        // RFC 9580 §6.2: the checksum line is the last before the tail line.
        if self.done {
            self.stray |= !line.is_empty();
            return;
        }
        if self.in_headers {
            if line.is_empty() {
                self.in_headers = false;
                return;
            }
            // Armour without headers or the empty line after them: data from the first line.
            if line.contains(&b':') {
                self.headers = true;
                return;
            }
            self.in_headers = false;
        }
        if line.first() == Some(&b'=') {
            self.done = true;
            self.stray |= !checksum_line(line);
            self.checksum = Some(line.to_vec());
            return;
        }
        if line.is_empty() {
            return;
        }
        // The decoder stops at padding and skips what isn't base64: nothing else may be there.
        self.stray |= self.padded || !base64_line(line);
        self.padded |= line.ends_with(b"=");
        // Four characters of base64 are three bytes: stop collecting well before the limit.
        if self.data.len().saturating_add(line.len()) / 4 * 3 > self.limit {
            self.too_large = true;
            return;
        }
        self.data.extend_from_slice(line);
        // Only the last line may be shorter than the first, and none longer.
        if self.columns == 0 {
            self.columns = line.len();
        } else {
            self.ragged |= self.last != self.columns || line.len() > self.columns;
        }
        self.last = line.len();
    }

    /// Whether the block is `bytes`, what it decodes to, written the one way programs write them:
    /// no armour headers, base64 in lines of a usual length, and the checksum right if there is
    /// one. Then nothing in it is the sender's to choose but the bytes themselves.
    fn canonical(&self, bytes: &[u8]) -> bool {
        let one_line = self.last == self.data.len() && self.last <= COLUMNS.into_iter().max().unwrap_or_default();
        !self.headers
            && !self.stray
            && !self.ragged
            && (one_line || COLUMNS.contains(&self.columns))
            && self.data == mime::to_base64(bytes)
            && self.checksum.as_ref().is_none_or(|line| *line == checksum(bytes))
    }

    fn finish(&mut self) -> Option<Vec<u8>> {
        if self.too_large {
            return None;
        }
        let bytes = mime::base64(&self.data);
        (!bytes.is_empty() && bytes.len() <= self.limit).then_some(bytes)
    }
}

/// The hash names a `Hash:` armour header may give (RFC 9580 §7.1, the names of §9.5).
const HASH_NAMES: [&[u8]; 9] = [b"MD5", b"SHA1", b"RIPEMD160", b"SHA224", b"SHA256", b"SHA384", b"SHA512", b"SHA3-256", b"SHA3-512"];

/// Whether `line` is a `Hash:` header whose value is nothing but hash names, separated by
/// commas: any other words there would be shown and aren't signed.
fn hash_header(line: &[u8]) -> bool {
    let Some(value) = line.strip_prefix(b"Hash:") else { return false };
    value.split(|b| *b == b',').all(|name| {
        let name = name.trim_ascii();
        HASH_NAMES.iter().any(|known| name.eq_ignore_ascii_case(known))
    })
}

/// A cleartext-signed text (RFC 9580 §7): the bytes that were signed and the decoded
/// signature block after them.
#[derive(Debug)]
pub(crate) struct Cleartext {
    /// The text as it was signed: dash-escaping undone, white space at each line's end removed,
    /// lines joined by CR LF and no line break after the last one.
    pub(crate) signed: Vec<u8>,
    /// The signature packets, decoded from their armour.
    pub(crate) signature: Vec<u8>,
    /// Where the block is in the text: from its first line to the end of its last.
    pub(crate) span: (usize, usize),
    /// Nothing but white space around the block, and so no other block: the block is the text.
    pub(crate) alone: bool,
    /// Its armour headers are `Hash:` lines only, no line of the signed text is unescaped
    /// armour, and its signature block is base64 and one checksum line, nothing else. One that
    /// isn't would show words that aren't signed, so it can't be checked.
    pub(crate) well_formed: bool,
    /// The signature block is the armour of `signature` as programs write it, and nothing else
    /// ([`Body::canonical`]). One that isn't is still checked, for older writers put armour headers
    /// there (`Version:`, `Comment:`, RFC 9580 §6.2.2.2), but a sender can choose what it shows: it
    /// covers only part of what is shown. One that is can still hold bytes chosen to spell words,
    /// which [`crate::check::check_shown`] looks for.
    pub(crate) canonical: bool,
}

/// The first cleartext-signed text in `text`, if there is a whole one: `-----BEGIN PGP SIGNED
/// MESSAGE-----`, its `Hash:` headers and an empty line, the text, and a signature block, which
/// may be at most `limit` bytes.
pub(crate) fn cleartext(text: &[u8], limit: usize) -> Option<Cleartext> {
    let begin = marker(b"BEGIN", b"SIGNED MESSAGE");
    let sig_begin = marker(b"BEGIN", Kind::Signature.label());
    let sig_end = marker(b"END", Kind::Signature.label());
    #[derive(PartialEq)]
    enum At {
        Before,
        Headers,
        Text,
        Signature,
    }
    let mut at = At::Before;
    let mut signed: Vec<u8> = Vec::new();
    let mut first_line = true;
    let mut body = Body::new(limit);
    let (mut start, mut alone, mut well_formed) = (0usize, true, true);
    for line in lines(text) {
        let line_text = line.text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line.text);
        match at {
            At::Before if line_text == begin.as_slice() => {
                at = At::Headers;
                start = line.start;
            }
            At::Before => alone &= line_text.iter().all(u8::is_ascii_whitespace),
            // RFC 9580 §7.1: `Hash:` lines (or none, in newer writers), then an empty line.
            // Anything else there would be shown and isn't signed.
            At::Headers if line_text.is_empty() => at = At::Text,
            At::Headers => well_formed &= hash_header(line_text),
            At::Text if line_text == sig_begin.as_slice() => at = At::Signature,
            At::Text => {
                if !first_line {
                    signed.extend_from_slice(b"\r\n");
                }
                first_line = false;
                // Dash-escaping undone (§7.1), then the white space the line ends in removed
                // (§7.2). Every line that starts with a dash is escaped: one that isn't is
                // armour where text belongs.
                let raw = line.raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line.raw);
                if raw.starts_with(b"-") && !raw.starts_with(b"- ") {
                    well_formed = false;
                }
                signed.extend_from_slice(trim_end(raw.strip_prefix(b"- ").unwrap_or(raw)));
            }
            At::Signature if line_text == sig_end.as_slice() => {
                let signature = body.finish()?;
                alone &= text.get(line.next..).unwrap_or_default().iter().all(u8::is_ascii_whitespace);
                well_formed &= !body.stray;
                let canonical = body.canonical(&signature);
                return Some(Cleartext { signed, signature, span: (start, line.next), alone, well_formed, canonical });
            }
            At::Signature => body.line(line_text),
        }
    }
    None
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message the owner sent to themselves is in the mailbox twice: as it was sent, in Sent Items,
//! and as it arrived. A conversation has it once.

use std::collections::{HashMap, HashSet};

use crate::{Attachment, ContentRef, Id, MailIdentity, Message};

/// Of the messages `of` one conversation, those to leave out so that each one the owner sent to
/// themselves is there once. Of the two copies the one that is `kept` stays, else the one that
/// arrived; where both are, both do. `sent` is every Sent Items ([`crate::Mailbox::sent_folders`]).
///
/// They are two copies of one message by their Message-ID and who it is from; one in Sent Items and
/// one that isn't: any others that say the same id are as they come. All of that is what a sender
/// writes, so the two must be the same mail ([`MailIdentity::is_mail`]) and say the same too
/// ([`says_the_same`]): a message that only claims to be the owner's never hides what they sent.
///
/// `digest` names the words ([`bare_words`]) of a text that isn't in memory, by a hash nobody can find
/// another text for; `None` when it can't be read. Asked only where the names of the two differ,
/// which the line ends alone make them do.
pub fn second_copies(
    sent: &HashSet<Id>,
    of: &[&Message],
    kept: impl Fn(&Message) -> bool,
    digest: &dyn Fn(CopyText<'_>) -> Option<[u8; 32]>,
) -> HashSet<Id> {
    let key = |m: &Message, id: &str| (id.to_string(), m.account, m.from.email.to_ascii_lowercase());
    // (By the id it was sent with too, which the one that arrived has when the server filed the sent
    // one under another.)
    let sent: HashMap<_, &Message> = of
        .iter()
        .filter(|m| !m.draft && sent.contains(&m.folder))
        .flat_map(|m| [&m.message_id, &m.sent_id].into_iter().filter(|id| !id.is_empty()).map(|id| (key(m, id), *m)))
        .collect();
    let mut out = HashSet::new();
    if sent.is_empty() {
        return out;
    }
    for arrived in of.iter().filter(|m| !m.draft) {
        let Some(went) = sent.get(&key(arrived, &arrived.message_id)) else { continue };
        if went.folder == arrived.folder || !MailIdentity::of(went).is_mail(arrived, Some(true)) || !says_the_same(went, arrived, digest) {
            continue;
        }
        if !kept(went) {
            out.insert(went.id);
        } else if !kept(arrived) {
            out.insert(arrived.id);
        }
    }
    out
}

/// Whether the text, the HTML and the files of two messages are the same, by what is in memory or
/// by the names of what is kept outside it. What isn't all here, or can't be compared so, isn't the
/// same: both are shown then.
fn says_the_same(a: &Message, b: &Message, digest: &dyn Fn(CopyText<'_>) -> Option<[u8; 32]>) -> bool {
    if a.partly_here() || b.partly_here() || a.attachments.len() != b.attachments.len() {
        return false;
    }
    let alike = |a: Part<'_, str>, b: Part<'_, str>| {
        let here = |a: &str, b: &str| bare_words(a).eq(bare_words(b));
        same(a, b, here) || ((a.0.is_none() || b.0.is_none()) && words(a).and_then(digest).is_some_and(|a| words(b).and_then(digest) == Some(a)))
    };
    // (The files first: they cost nothing to compare.)
    a.attachments.iter().zip(&b.attachments).all(|(f, g)| f.name == g.name && f.content_id == g.content_id && same(file(f), file(g), |f, g| f == g))
        && alike(text(a), text(b))
        && alike(html(a), html(b))
}

/// A text to compare with another: in memory, or the name of it where it is kept outside.
#[derive(Clone, Copy)]
pub enum CopyText<'a> {
    Here(&'a str),
    Kept(ContentRef),
}

fn words(part: Part<'_, str>) -> Option<CopyText<'_>> {
    part.0.map(CopyText::Here).or(part.1.map(CopyText::Kept))
}

/// The bytes of `text` but for its line ends, which are those of the program that wrote it, or of the
/// way it came, and for the white space around it.
pub fn bare_words(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.trim().bytes().filter(|c| *c != b'\r')
}

/// A part when it is in memory, and the name of what is kept of it outside.
type Part<'a, T> = (Option<&'a T>, Option<ContentRef>);

fn text(m: &Message) -> Part<'_, str> {
    let kept = m.kept.as_deref().and_then(|k| k.text);
    // (Empty while it is kept outside.)
    (Some(m.body.text.as_str()).filter(|t| !t.is_empty() || kept.is_none()), kept)
}

fn html(m: &Message) -> Part<'_, str> {
    (m.body.html.as_deref(), m.kept.as_deref().and_then(|k| k.html))
}

fn file(f: &Attachment) -> Part<'_, [u8]> {
    (f.is_loaded().then_some(f.data.as_slice()), f.kept)
}

fn same<T: ?Sized>(a: Part<'_, T>, b: Part<'_, T>, alike: impl Fn(&T, &T) -> bool) -> bool {
    match (a, b) {
        ((Some(a), _), (Some(b), _)) => alike(a, b),
        ((_, Some(a)), (_, Some(b))) => a == b,
        ((None, None), (None, None)) => true,
        _ => false,
    }
}

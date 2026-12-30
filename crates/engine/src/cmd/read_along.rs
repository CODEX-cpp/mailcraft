// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! In conversation view, reading a reply reads the earlier messages it carries under its own text:
//! they are marked read with it, so that the conversation doesn't stay unread for mail the owner
//! has just read (#3650). The reading pane shows one message, so a message of the conversation is taken as
//! read only when the one shown answers it and quotes its text whole, word for word: an answer
//! beside it and one that is newer stay unread until they are opened. So do an invitation, which
//! waits for an answer, and one the owner marked unread. A reply leaves out the files and may leave
//! out the pictures of what it quotes: a message is read with it all the same.

use std::hash::{Hash, Hasher};

use mailcraft_model::{Id, Message};
use mailcraft_time::DateTime;

use crate::{Session, SortBy};

/// The most messages of a conversation looked at for one opened, the newest first.
const MOST: usize = 50;

/// The largest message looked at, and the most read for one opened, in bytes of text and HTML:
/// past them a message stays unread.
const LARGEST: u64 = 2 << 20;
const MOST_READ: u64 = 8 << 20;

/// What is marked read now that `id`, unread, is: it, and the earlier messages it carries.
pub(crate) fn read_now(s: &mut Session, id: Id) -> Vec<Id> {
    s.kept_unread.remove(&id);
    let mut read = vec![id];
    read.extend(read_with(s, id));
    read
}

/// The earlier messages read with the one opened, now that a text waited for has come from the
/// server, while that one is still the one selected.
pub(crate) fn arrived(s: &mut Session) -> Vec<Id> {
    let Some((id, waiting)) = s.read_along.take() else { return Vec::new() };
    if s.sel.messages != [id] || !s.mailbox.message(id).is_some_and(|m| !m.unfetched || waiting.contains(&id)) {
        return Vec::new();
    }
    if waiting.iter().all(|x| s.mailbox.message(*x).is_some_and(|m| m.unfetched)) {
        s.read_along = Some((id, waiting));
        return Vec::new();
    }
    read_with(s, id)
}

/// The unread messages of the conversation of `id` that are read with it. Notes those whose text
/// is still to come ([`Session::read_along`]).
fn read_with(s: &mut Session, id: Id) -> Vec<Id> {
    // (As the list groups it: only arranged by date.)
    if !s.view.conversations || s.view.sort != SortBy::Date {
        return Vec::new();
    }
    let Some(date) = s.mailbox.message(id).map(|m| m.date) else { return Vec::new() };
    let conversation = s.conversation(id);
    let earlier: Vec<Id> = conversation
        .iter()
        .rev()
        .copied()
        .filter(|x| *x != id && !s.kept_unread.contains(x))
        .filter(|x| s.mailbox.message(*x).is_some_and(|m| m.date <= date && may_be_read_with(m)))
        .take(MOST)
        .collect();
    if earlier.is_empty() {
        return Vec::new();
    }
    let to_come = |x: &Id| s.mailbox.message(*x).is_some_and(|m| m.unfetched);
    let waiting: Vec<Id> = std::iter::once(id).chain(earlier.iter().copied()).filter(to_come).collect();
    let here = !waiting.contains(&id);
    if !waiting.is_empty() {
        s.read_along = Some((id, waiting));
    }
    if !here {
        return Vec::new();
    }
    let mut left = MOST_READ;
    let Some(page) = whole(s, id, &mut left).and_then(|m| Page::of(&m)) else { return Vec::new() };
    earlier.into_iter().filter(|x| whole(s, *x, &mut left).is_some_and(|m| page.carries(&m))).collect()
}

/// Whether `m` may be read by way of another: not one that is sent or written here, nor one that
/// comes back by itself, nor an invitation.
fn may_be_read_with(m: &Message) -> bool {
    !m.read
        && !m.draft
        && !m.sending
        && !m.sealed_draft
        && m.snooze.is_none()
        && !m.message_id.is_empty()
        && !m.attachments.iter().any(crate::session::is_calendar_part)
}

/// Message `id` with its text and HTML in memory, when all of it is here and it is no larger than
/// what is `left` to read.
fn whole(s: &Session, id: Id, left: &mut u64) -> Option<std::sync::Arc<Message>> {
    let m = s.mailbox.message(id)?;
    if m.unfetched || m.incomplete || m.not_downloaded > 0 || m.parts_sealed || m.parts_cut || m.stale {
        return None;
    }
    let here = m.body.text.len().saturating_add(m.body.html.as_ref().map_or(0, String::len));
    let size = m.kept.as_ref().map_or(0, |k| k.len()).saturating_add(here as u64);
    if size > LARGEST {
        return None;
    }
    *left = left.checked_sub(size)?;
    // (A body that couldn't be read says so in its place.)
    s.loaded_message_where(id, |_| false).ok().filter(|m| !m.body_is_kept() && !m.kept.as_deref().is_some_and(|k| k.failed))
}

/// The message shown: its words in order, and what it answers.
struct Page {
    words: Vec<u64>,
    answers: Vec<String>,
}

impl Page {
    fn of(m: &Message) -> Option<Page> {
        let shown = m.shown();
        if shown.withheld.is_some() {
            return None;
        }
        let answers = m.references.iter().chain(std::iter::once(&m.in_reply_to)).cloned().collect();
        Some(Page { words: words(&shown.text), answers })
    }

    /// Whether `m` is one it answers, and all its text is quoted in it, under a line that names its
    /// sender and the year it was sent (every program writes both there, and nobody does before
    /// words of their own that happen to be the same).
    fn carries(&self, m: &Message) -> bool {
        if !self.answers.contains(&m.message_id) {
            return false;
        }
        let shown = m.shown();
        if shown.withheld.is_some() {
            return false;
        }
        let quoted = words(without_signature(&shown.text));
        let Some(before) = last_place(&self.words, &quoted).and_then(|at| self.words.get(..at)) else { return false };
        let named = |who: &str| {
            let who = words(who);
            !who.is_empty() && who.iter().all(|w| before.contains(w))
        };
        // (As it was in any time zone; written with four figures or two.)
        let dated = [-1, 1].into_iter().any(|day| {
            let year = DateTime::from_timestamp(m.date, 0).add_days(day).date.year;
            named(&year.to_string()) || named(&format!("{:02}", year.rem_euclid(100)))
        });
        dated && (named(&m.from.email) || named(&m.from.name))
    }
}

/// `text` without the signature after its last `-- ` line, which some programs leave out of what
/// they quote.
fn without_signature(text: &str) -> &str {
    let mut end = text.len();
    let mut at = 0usize;
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "-- " {
            end = at;
        }
        at = at.saturating_add(line.len());
    }
    text.get(..end).unwrap_or(text)
}

/// Where `part` is in `all` for the last time, in one pass over each (Knuth, Morris and Pratt),
/// whatever a sender wrote to make it slow. `None` for an empty one.
fn last_place(all: &[u64], part: &[u64]) -> Option<usize> {
    // How much of the start of `part` ends at each of its words.
    let step = |starts: &[usize], mut had: usize, word: &u64| {
        while had > 0 && part.get(had) != Some(word) {
            had = had.checked_sub(1).and_then(|i| starts.get(i)).copied().unwrap_or(0);
        }
        if part.get(had) == Some(word) { had.saturating_add(1) } else { 0 }
    };
    let mut starts: Vec<usize> = Vec::with_capacity(part.len());
    for (i, word) in part.iter().enumerate() {
        let had = if i == 0 { 0 } else { step(&starts, starts.last().copied().unwrap_or(0), word) };
        starts.push(had);
    }
    let (mut had, mut found) = (0usize, None);
    for (i, word) in all.iter().enumerate() {
        had = step(&starts, had, word);
        if had > 0 && had == part.len() {
            found = i.saturating_add(1).checked_sub(had);
        }
    }
    found
}

/// The most of a text in brackets that is left out ([`words`]), in bytes.
const BRACKETED: usize = 300;

/// The words of `text` in order, each by its hash, without the addresses in it (programs write a
/// link out, leave it out or send it another way as they quote it) nor what is in square brackets
/// (what they write for a picture they leave out: `[logo]`, `[image: logo.png]`, `[cid:…]`).
fn words(text: &str) -> Vec<u64> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        add_words(before, &mut found);
        rest = match after.find(['[', ']']) {
            Some(end) if end <= BRACKETED && after.get(end..).is_some_and(|a| a.starts_with(']')) => after.get(end..).unwrap_or(""),
            _ => after,
        };
    }
    add_words(rest, &mut found);
    found
}

fn add_words(text: &str, found: &mut Vec<u64>) {
    let pieces = text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '(' | ')' | ']'));
    for piece in pieces.filter(|w| !w.contains("://") && !w.starts_with("mailto:")) {
        for word in piece.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let mut hasher = std::hash::DefaultHasher::new();
            word.to_lowercase().hash(&mut hasher);
            found.push(hasher.finish());
        }
    }
}

#[cfg(test)]
pub(super) fn found_last(all: &str, part: &str) -> Option<usize> {
    last_place(&words(all), &words(part))
}

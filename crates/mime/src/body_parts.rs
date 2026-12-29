// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The text parts of a message put together as its body, in their order (RFC 2046 §5.1.3): Apple
//! Mail writes a text, a file, a text, a file and a text as so many parts of one
//! `multipart/mixed`. A part that the body can't show whole is listed as a file besides, so that
//! nothing of a message is lost.

use mailcraft_html as html;

use crate::Attachment;

/// The most parts looked for in the body (or in the other version of it) and not found, before
/// the rest are taken as not found too: each search may read all of it.
const MAX_MISSED: usize = 16;

/// One text part, or one version of a `multipart/alternative`.
struct Piece {
    /// Its plain text. Empty beside HTML when the text of a piece before it says the same.
    text: Option<String>,
    html: Option<String>,
    /// The part as a file, and how many files stand before it.
    file: (usize, Attachment),
    /// It has a file name of its own (one that Exchange made up, [`is_exchange_name`]).
    named: bool,
}

/// The text parts found by a walk over a message.
#[derive(Default)]
pub(crate) struct Pieces {
    list: Vec<Piece>,
    /// How many there were where the multipart being read starts.
    start: usize,
    /// Text parts to list as files, each with how many files stand before it.
    listed: Vec<(usize, Attachment)>,
}

/// Whether `name` is one that Exchange gives a text part that came without a name, for a part of
/// `media_type`: `ATT`, five or more digits, and the extension of its type (`ATT00001.htm`).
///
/// Exchange writes such a part with that name, a size and dates, and marks it `attachment`,
/// whatever its sender marked. (That is from public descriptions of such messages. It has not been
/// checked on a real one.)
pub(crate) fn is_exchange_name(name: &str, media_type: &str) -> bool {
    let Some((stem, extension)) = name.trim().rsplit_once('.') else { return false };
    let digits = stem.get(..3).filter(|s| s.eq_ignore_ascii_case("att")).and_then(|_| stem.get(3..)).unwrap_or_default();
    let fits = match media_type {
        "text/plain" => extension.eq_ignore_ascii_case("txt"),
        "text/html" => extension.eq_ignore_ascii_case("htm") || extension.eq_ignore_ascii_case("html"),
        _ => false,
    };
    fits && digits.len() >= 5 && digits.bytes().all(|b| b.is_ascii_digit())
}

impl Pieces {
    /// A multipart starts here: what [`Pieces::leave`] takes back.
    pub fn enter(&mut self) -> usize {
        std::mem::replace(&mut self.start, self.list.len())
    }

    pub fn leave(&mut self, start: usize) {
        self.start = start;
    }

    /// Whether the multipart being read has a text part already.
    pub fn has_text_here(&self) -> bool {
        self.list.len() > self.start
    }

    /// The pieces the multipart being read has so far, taken out: one version of a
    /// `multipart/alternative`.
    pub fn take_version(&mut self) -> Version {
        Version(self.list.split_off(self.start.min(self.list.len())))
    }

    /// Add the text part `text`, which is HTML or plain text. `file`: the part as a file, and how
    /// many files stand before it.
    pub fn add(&mut self, text: String, is_html: bool, named: bool, file: (usize, Attachment)) {
        // Exchange makes parts of nothing but an empty line too. (Only one that shows nothing,
        // hides no words and has no picture is left out.)
        if named && if is_html { shows_nothing(&text) } else { text.trim().is_empty() } {
            return;
        }
        let (text, html) = if is_html { (None, Some(text)) } else { (Some(text), None) };
        self.list.push(Piece { text, html, file, named });
    }

    /// Add the versions of a `multipart/alternative`: its first with HTML, and the text of its
    /// first without. The others are the same message again; their parts with a file name are
    /// listed as files.
    pub fn choose(&mut self, versions: Vec<Version>) {
        let (mut rich, mut plain) = (None, None);
        for Version(version) in versions.into_iter().filter(|v| !v.0.is_empty()) {
            let slot = if version.iter().any(|p| p.html.is_some()) { &mut rich } else { &mut plain };
            match slot {
                None => *slot = Some(version),
                Some(_) => self.list_named(version),
            }
        }
        let Some(mut rich) = rich else {
            self.list.extend(plain.unwrap_or_default());
            return;
        };
        if let Some(plain) = plain {
            let said = plain.iter().filter_map(|p| p.text.as_deref()).fold(String::new(), append);
            self.list_named(plain);
            if !said.trim().is_empty() {
                let mut missed = 0usize;
                for piece in &mut rich {
                    let own = piece.text.take().unwrap_or_default();
                    // Text the plain version doesn't have (a list's footer beside the HTML) is
                    // said after it.
                    let more = piece.html.is_none() && (missed >= MAX_MISSED || !said.contains(own.trim()));
                    missed = missed.saturating_add(usize::from(more));
                    piece.html.get_or_insert_with(|| html::from_text(&own));
                    piece.text = Some(if more { own } else { String::new() });
                }
                if let Some(first) = rich.first_mut() {
                    first.text = Some(append(said, first.text.as_deref().unwrap_or_default()));
                }
            }
        }
        self.list.extend(rich);
    }

    fn list_named(&mut self, version: Vec<Piece>) {
        self.listed.extend(version.into_iter().filter(|p| p.named).map(|p| p.file));
    }

    /// The text and the HTML of the body, of the pieces in order. When any of them is HTML the
    /// body is, with the plain ones written in it. The text is `None` when all is HTML.
    pub fn join(&mut self) -> (Option<String>, Option<String>) {
        let mut pieces = std::mem::take(&mut self.list);
        let blank = |p: &Piece| p.html.is_none() && p.text.as_deref().is_none_or(|t| t.trim().is_empty());
        if pieces.iter().all(blank) {
            pieces.truncate(1);
        } else {
            pieces.retain(|p| !blank(p));
        }
        if pieces.len() < 2 {
            return pieces.pop().map(|p| (p.text, p.html)).unwrap_or_default();
        }
        if pieces.iter().all(|p| p.html.is_none()) {
            return (Some(self.join_plain(pieces)), None);
        }
        let any_text = pieces.iter().any(|p| p.text.is_some());
        let (mut text, mut all) = (String::new(), String::new());
        let mut seen = Vec::new();
        let (mut later, mut after_html) = (0usize, false);
        for piece in pieces {
            let is_html = piece.html.is_some();
            // (`from_text` reads as much of a text; more than that is a file.)
            let whole = is_html || piece.text.as_deref().is_none_or(|t| t.len() <= html::MAX_INPUT);
            let part = piece.html.unwrap_or_else(|| html::from_text(piece.text.as_deref().unwrap_or_default()));
            if !seen.is_empty() {
                // (What follows the first part is read twice, here and in the body: no more of it
                // than the pane reads of a body.)
                later = later.saturating_add(part.len());
                if !whole || later > html::MAX_INPUT || all.len().saturating_add(part.len()) > html::MAX_INPUT_WITH_PICTURES {
                    self.listed.push(piece.file);
                    continue;
                }
            }
            let blocks = html::parse_text(&part);
            let shown = Shown::of(&blocks);
            if any_text {
                let own = piece.text.unwrap_or_else(|| html::blocks_to_text(&blocks));
                text = append(text, &own);
            }
            if is_html && after_html {
                if !ends_a_block(&all) {
                    all.push_str("<div></div>");
                }
                all.push('\n');
            }
            all.push_str(&part);
            after_html = is_html;
            seen.push((shown, piece.file));
        }
        let shown = Shown::of(&html::parse_text(&all));
        self.list_missing(&shown, seen);
        (any_text.then_some(text), Some(all))
    }

    fn join_plain(&mut self, pieces: Vec<Piece>) -> String {
        let mut all = String::new();
        let mut seen = Vec::new();
        for piece in pieces {
            let own = piece.text.unwrap_or_default();
            if !seen.is_empty() && all.len().saturating_add(own.len()) > html::MAX_INPUT {
                self.listed.push(piece.file);
                continue;
            }
            seen.push((Shown::of(&html::text_blocks(&own)), piece.file));
            all = append(all, &own);
        }
        let shown = Shown::of(&html::text_blocks(&all));
        self.list_missing(&shown, seen);
        all
    }

    /// List as files the parts of which `body` doesn't show all the words and pictures, in their
    /// order: past the most the pane reads, or taken in by HTML that another part left open (a
    /// comment, an element its style sheet hides).
    fn list_missing(&mut self, body: &Shown, parts: Vec<(Shown, (usize, Attachment))>) {
        // (Which part a picture of the body is of isn't told: with one short, all are listed.)
        let pictures = parts.iter().map(|(part, _)| part.pictures).sum::<usize>() <= body.pictures;
        let mut rest = body.words.as_str();
        let mut missed = 0usize;
        for (part, file) in parts {
            let at = if missed < MAX_MISSED { rest.find(part.words.as_str()) } else { None };
            match at {
                Some(at) => rest = rest.get(at.saturating_add(part.words.len())..).unwrap_or_default(),
                None => missed = missed.saturating_add(1),
            }
            if at.is_none() || !(pictures || part.pictures == 0) {
                self.listed.push(file);
            }
        }
    }

    /// `files` with the text parts that are listed as files each put in its place.
    pub fn with_listed(&mut self, mut files: Vec<Attachment>) -> Vec<Attachment> {
        let mut listed = std::mem::take(&mut self.listed);
        listed.sort_by_key(|(at, _)| *at);
        // (From the last, so that the places before it stay as they were counted.)
        for (at, file) in listed.into_iter().rev() {
            files.insert(at.min(files.len()), file);
        }
        files
    }
}

/// One version of a `multipart/alternative`.
pub(crate) struct Version(Vec<Piece>);

/// What the reading pane shows of a part or a body: its letters and digits alone (the marks of a
/// list or a quote depend on what is around it), and how many pictures.
struct Shown {
    words: String,
    pictures: usize,
}

impl Shown {
    fn of(blocks: &[html::Block]) -> Shown {
        Shown { words: html::blocks_to_text(blocks).chars().filter(|c| c.is_alphanumeric()).collect(), pictures: html::images(blocks).len() }
    }
}

/// `text` after `all`, a blank line between them.
fn append(mut all: String, text: &str) -> String {
    if text.trim().is_empty() {
        return all;
    }
    if !all.is_empty() {
        all.push_str(if all.ends_with('\n') { "\n" } else { "\n\n" });
    }
    all.push_str(text);
    all
}

/// Whether the HTML `text` shows nothing: no words, hidden ones among them, and no picture.
fn shows_nothing(text: &str) -> bool {
    let (words, hidden) = html::text_and_hidden(text);
    if !words.trim().is_empty() || !hidden.trim().is_empty() {
        return false;
    }
    let blocks = html::parse_text(text);
    html::images(&blocks).is_empty() && html::bg_pictures(&blocks).is_empty()
}

/// Whether what follows `html` starts on a line of its own.
fn ends_a_block(html: &str) -> bool {
    let bytes = html.trim_end().as_bytes();
    ["</html>", "</body>", "</div>", "</p>", "</table>"]
        .iter()
        .any(|end| bytes.len().checked_sub(end.len()).and_then(|at| bytes.get(at..)).is_some_and(|tail| tail.eq_ignore_ascii_case(end.as_bytes())))
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which mailbox files this installation wrote last: whose word a file is when it is opened
//! ([`super::Opened::written_here`]). Of each mailbox it saves it keeps, in its own settings and
//! never in the file, what the file's last saves came to ([`Trail`]): a file that comes to one of
//! them holds nobody else's word, wherever it lies now and however it is opened. Any other was
//! written by somebody else, by another computer or by a version before this.
//!
//! Each save is noted before it is written, beside the one before it: whichever of them a crash
//! leaves, the file is known. A note that can't be written is no reason not to save: the owner is
//! asked about the file when it is next opened.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use mailcraft_model::Mailbox;

use super::index::Trail;
use super::{AtomicFile, Digest, create_private_dir_all};
use crate::cmd::from_file::Known;

/// The notes' folder in the settings folder, a file for each mailbox.
const FOLDER: &str = "saved-mailboxes";

/// The last saves kept of a mailbox: a copy made a few changes ago is still known.
const SAVES: usize = 32;

/// The most mailboxes there are notes of; the one saved longest ago goes first.
const MAILBOXES: usize = 200;

/// What says that the window has started since notes are kept; no note, and never cleared as one.
const STARTED: &str = "started";

/// Before the digest of what sorts the owner's mail ([`sorting`]), and of what the owner let go to
/// each account's servers ([`answers`]), in a note.
const RULES: &str = "rules ";
const ANSWERS: &str = "answers ";

static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

#[cfg(test)]
thread_local! {
    /// For a test: the settings folder of this thread's saves and openings.
    pub(crate) static TEST_SETTINGS: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Has every save from now on noted in the settings folder `settings`. Without it no file is known
/// to have been written here.
pub fn note_saves_in(settings: &Path) {
    let _ = SETTINGS.set(settings.join(FOLDER));
}

/// Whether this is the window's first start since saves are noted, said once: the mailbox it starts
/// with was last written by a version that noted nothing. Not when that can't be kept.
pub fn first_start() -> bool {
    let Some(dir) = folder() else { return false };
    create_private_dir_all(&dir).is_ok() && super::create_private(&dir.join(STARTED)).is_ok()
}

/// Whether notes are kept.
pub fn kept() -> bool {
    folder().is_some()
}

fn folder() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_SETTINGS.with_borrow(Clone::clone) {
        return Some(dir.join(FOLDER));
    }
    SETTINGS.get().cloned()
}

/// The real name of the file at `path`, the same before it is first written and after.
pub fn real_name(path: &Path) -> PathBuf {
    let real = std::fs::canonicalize(path).ok().or_else(|| {
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Some(std::fs::canonicalize(dir).ok()?.join(path.file_name()?))
    });
    real.unwrap_or_else(|| path.to_path_buf())
}

/// The note of the mailbox file at `path`, known by its real name.
fn note_of(path: &Path) -> Option<PathBuf> {
    Some(folder()?.join(Digest::of(real_name(path).as_os_str().as_encoded_bytes()).hex()))
}

fn lines(note: &Path) -> Vec<String> {
    let mut text = String::new();
    let read = std::fs::File::open(note).and_then(|f| f.take(16 << 10).read_to_string(&mut text));
    if read.is_err() {
        return Vec::new();
    }
    text.lines().map(str::to_string).collect()
}

/// What sorts mail as it comes in `mailbox`, as one word: each rule that runs on this computer with
/// the folders it files into, and the Safe and Blocked Senders. `None` while that of a file is off.
fn sorting(mailbox: &Mailbox) -> Option<String> {
    if mailbox.from_file.rules_off {
        return None;
    }
    let mut rules = Vec::new();
    for rule in mailbox.rules.iter().filter(|r| !r.on_server()) {
        // (Another folder under the same id is another rule.)
        let into: Vec<_> = rule
            .actions
            .iter()
            .filter_map(|a| match a {
                mailcraft_model::Action::MoveTo(f) | mailcraft_model::Action::CopyTo(f) => mailbox.folder(*f),
                _ => None,
            })
            .map(|f| (f.id, f.account, f.kind, mailbox.folder_path(f.id), &f.remote, f.server.as_ref().map(|s| &s.id)))
            .collect();
        rules.push((mailcraft_model::Rule { server: None, ..rule.clone() }, into));
    }
    let all = serde_json::to_vec(&(rules, &mailbox.junk, &mailbox.junk_accounts)).ok()?;
    Some(Digest::of(&all).hex())
}

/// The owner's answers about each account's servers in `mailbox`, with the servers they are about, as
/// one word: what may go to them, and whether the account switches to Microsoft Graph.
fn answers(mailbox: &Mailbox) -> Option<String> {
    let of = |a: &mailcraft_model::Account| {
        let dav = a.dav.as_ref().map(|d| (d.asked_about(&a.email), d.send_calendars, d.send_contacts));
        (a.id, a.sign_in_server(false), a.graph_switch, a.keep_categories.clone(), dav)
    };
    let all: Vec<_> = mailbox.accounts.iter().map(of).collect();
    Some(Digest::of(&serde_json::to_vec(&all).ok()?).hex())
}

/// Notes that the file at `path` is about to say `trail`, with `mailbox` in it (`None`: what it
/// said before, in another form).
pub(super) fn note(path: &Path, trail: &Trail, mailbox: Option<&Mailbox>) {
    let Some(note) = note_of(path) else { return };
    let now = trail.end();
    let (mut known, mut saves): (Vec<String>, Vec<String>) = lines(&note).into_iter().partition(|l| l.contains(' '));
    for (what, says) in [(RULES, mailbox.and_then(sorting)), (ANSWERS, mailbox.and_then(answers))] {
        if let Some(says) = says {
            known.retain(|l| !l.starts_with(what));
            known.push(format!("{what}{says}"));
        }
    }
    saves.retain(|l| *l != now);
    saves.push(now);
    let over = saves.len().saturating_sub(SAVES);
    let text: String = known.iter().take(2).chain(saves.iter().skip(over)).map(|l| format!("{l}\n")).collect();
    let written = note.parent().map_or(Ok(()), create_private_dir_all).and_then(|()| {
        let new = !note.exists();
        let mut file = AtomicFile::create(&note)?;
        file.write_all(text.as_bytes())?;
        file.commit()?;
        if new {
            forget_the_oldest(&note);
        }
        Ok(())
    });
    if let Err(e) = written {
        log::warn!("the save of the mailbox couldn't be noted ({e}): what waits in it is asked about when it is next opened");
    }
}

/// Every note but `but`, with when it was last written.
fn notes(but: &Path) -> Vec<(std::time::SystemTime, PathBuf)> {
    let Some(entries) = but.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else { return Vec::new() };
    let at = |e: &std::fs::DirEntry| e.metadata().ok().filter(std::fs::Metadata::is_file).and_then(|m| m.modified().ok());
    entries
        .flatten()
        .take(10 * MAILBOXES)
        .filter_map(|e| Some((at(&e)?, e.path())))
        .filter(|(_, path)| path != but && !path.ends_with(STARTED))
        .collect()
}

fn forget_the_oldest(but: &Path) {
    let mut all = notes(but);
    all.sort();
    let over = all.len().saturating_sub(MAILBOXES);
    for (_, path) in all.into_iter().take(over) {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether what the file at `path` says, `trail`, is what this installation last saved, there or
/// elsewhere (a file that was moved or copied).
pub(super) fn wrote(path: &Path, trail: &Trail) -> bool {
    let Some(note) = note_of(path) else { return false };
    let now = trail.end();
    let says = |note: &Path| lines(note).contains(&now);
    says(&note) || notes(&note).iter().any(|(_, other)| says(other))
}

/// What of `mailbox`, which something else wrote last, is as this installation last saved it at
/// `path` all the same, so that it didn't come with the file there now.
pub fn known(path: &Path, mailbox: &Mailbox) -> Known {
    let Some(note) = note_of(path) else { return Known::default() };
    let noted = lines(&note);
    let is = |what: &str, says: Option<String>| says.is_some_and(|says| noted.contains(&format!("{what}{says}")));
    Known { rules: is(RULES, sorting(mailbox)), answers: is(ANSWERS, answers(mailbox)) }
}

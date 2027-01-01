// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What came with a mailbox file waits until the owner says what becomes of it
//! ([`mailcraft_model::FromFile`]): its changes for its servers, and what its rules do to mail as it
//! comes. These are those words.

use mailcraft_model::contact_sync::ContactChangeKind;
use mailcraft_model::{FolderKind, Id, Keep, Mailbox, Message, Origin};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use super::fail;
use crate::{CmdResult, CommandSpec, Session, p};

/// What a message waiting in an Outbox of a mailbox from a file is held with: it goes only when
/// the owner says so, whoever queued it. Kept in the message as it is here; whoever shows it puts it
/// into the owner's language.
pub const CAME_WITH_FILE: &str = "It came with a mailbox opened from a file, so it wasn't sent. Send Again sends it";

/// What a draft waiting there says instead ([`CAME_WITH_FILE`]): a draft goes with Send, with its
/// questions, never with Send Again (#1747).
pub const DRAFT_CAME_WITH_FILE: &str = "It came with a mailbox opened from a file, so it wasn't sent. Open the draft and send it";

/// What of a mailbox file somebody else wrote last is known to be this installation's own word
/// (`store::own::known`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// What sorts mail as it comes: the rules on this computer, the Safe and Blocked Senders.
    pub rules: bool,
    /// What the owner let go to each account's servers.
    pub answers: bool,
}

/// What [`hold`] held that wasn't before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Came {
    /// Messages in an Outbox.
    pub mail: usize,
    /// Changes for a server.
    pub changes: usize,
    /// Rules on this computer, or Safe or Blocked Senders, were turned off.
    pub rules: bool,
}

/// `mb` was read from a file this installation didn't write last (`store::Opened::written_here`):
/// nothing that came with it goes anywhere, changes a server or sorts the owner's mail until the
/// owner says so. Done as it is read, before anything acts on it or saves it, whether or not it has
/// a server account yet. What is `known` stays as it is.
pub fn hold(mb: &mut Mailbox, known: Known) -> Came {
    let (changes, off) = (mb.held_from_file().len(), mb.from_file.rules_off);
    // One an earlier run handed to a server and heard nothing back about may have gone: it is
    // held as that (AU3-26), which says more than that it came with the file.
    let marked: BTreeSet<Id> = mb.messages.values().filter(|m| m.sending).map(|m| m.account).collect();
    for account in marked {
        super::graph_send::hold_unanswered(mb, account, mailcraft_i18n::Lang::English, &mut Vec::new());
    }
    let waiting = waiting_to_go(mb);
    for id in &waiting {
        let Ok(m) = mb.message_mut(*id) else { continue };
        m.set_held(if m.draft { DRAFT_CAME_WITH_FILE } else { CAME_WITH_FILE }.to_string(), false);
    }
    if !known.answers {
        mb.take_back_answers();
    }
    let now = mb.hold_changes_from_file(!known.rules);
    Came { mail: waiting.len(), changes: now.saturating_sub(changes), rules: mb.from_file.rules_off && !off }
}

/// The messages of `mailbox` that wait to go from an Outbox, or a folder in one: every one not held
/// already, whether the next run would send it or a later one. One the file marks as the server's
/// own (`Message::server`) is among them: an IMAP run sends it all the same, and another account's
/// takes the mark off when its server doesn't have the message, which then goes at the run after.
pub fn waiting_to_go(mailbox: &Mailbox) -> Vec<Id> {
    let queues = outboxes(mailbox);
    if queues.is_empty() {
        return Vec::new();
    }
    mailbox.messages.values().filter(|m| queues.contains(&m.folder) && m.held.is_empty()).map(|m| m.id).collect()
}

/// Each Outbox and every folder under one, found once each (a file's folders may be many, and
/// nested deep).
fn outboxes(mailbox: &Mailbox) -> HashSet<Id> {
    let mut children: HashMap<Id, Vec<Id>> = HashMap::new();
    for f in &mailbox.folders {
        if let Some(parent) = f.parent {
            children.entry(parent).or_default().push(f.id);
        }
    }
    let mut queues: HashSet<Id> = HashSet::new();
    let mut next: Vec<Id> = mailbox.folders.iter().filter(|f| f.kind == FolderKind::Outbox).map(|f| f.id).collect();
    while let Some(id) = next.pop() {
        if queues.insert(id) {
            next.extend(children.get(&id).into_iter().flatten().copied());
        }
    }
    queues
}

/// The messages held because they came with a mailbox file.
pub fn held_mail(mailbox: &Mailbox) -> Vec<Id> {
    let ours = |m: &&std::sync::Arc<Message>| m.held == CAME_WITH_FILE || m.held == DRAFT_CAME_WITH_FILE;
    mailbox.messages.values().filter(ours).map(|m| m.id).collect()
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sync.sendHeldChanges", "Send Changes From This Mailbox File", "Send / Receive", send_held_changes)
            .pure()
            .when(|s| {
                let held = s.mailbox.from_file.mail || !s.mailbox.held_from_file().is_empty();
                if held || s.mailbox.from_file.rules_off || !held_mail(&s.mailbox).is_empty() { None } else { Some("nothing from a mailbox file waits") }
            })
            .params(r#"{"discard"?: bool, "all"?: bool, "seen"?: string} — the owner's word on the changes that came with a mailbox file and wait (to events, contacts, to-dos and rules, where a meeting's may write to the people invited, and to its mail, folders and categories): they go at the next Send/Receive. With all, everything that came with the file is the owner's own: the messages held in its Outbox go as well, and its rules on this computer and its Safe and Blocked Senders are on. With discard the changes never go: what its servers have is shown again, and what no server has stays on this computer. With seen (from the window's question), refused when what waits is no longer what was shown. Answers {"sent": number (how many changes are to go), "mail": number (how many messages), "discarded": number}"#),
        CommandSpec::new("sync.useFileRules", "Turn On Rules From This Mailbox File", "Send / Receive", use_file_rules)
            .pure()
            .when(|s| if s.mailbox.from_file.rules_off { None } else { Some("no rules from a mailbox file are off") })
            .params(r#"{"seen"?: string} — the owner's yes to the rules on this computer and the Safe and Blocked Senders that came with a mailbox file: from now on they sort mail as it comes. With seen (from the window's question), refused when they are no longer what was shown. Answers {"on": true}"#),
    ]
}

/// What is held, as one word: the owner's yes reaches what the question showed and nothing that
/// was added to it or changed in it since.
pub fn shown_as(s: &Session) -> String {
    let mb = &s.mailbox;
    let changed: HashSet<Id> = mb.event_changes.iter().map(|c| c.event).collect();
    let events: Vec<_> = mb.events.values().filter(|e| changed.contains(&e.id)).collect();
    let people: Vec<_> = mb.contact_changes.iter().map(|c| mb.contact(c.contact)).collect();
    let tasks: Vec<_> = mb.from_file.tasks.iter().map(|t| mb.task(*t)).collect();
    let mail: Vec<_> = held_mail(mb).into_iter().filter_map(|id| mb.messages.get(&id)).collect();
    hash(&(mb.held_from_file(), &mb.event_changes, events, &mb.contact_changes, people, tasks, mail, rules_shown_as(s)))
}

/// [`shown_as`] of what sorts mail as it comes.
pub fn rules_shown_as(s: &Session) -> String {
    let mb = &s.mailbox;
    hash(&(&mb.rules, &mb.junk, &mb.junk_accounts, mb.from_file.rules_off))
}

fn hash(what: &impl serde::Serialize) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    serde_json::to_string(what).unwrap_or_default().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// What the owner was shown (`seen`) is what is there now (`is`).
fn still_as_shown(v: &Value, is: impl FnOnce() -> String) -> Result<(), crate::CmdError> {
    if p::str(v, "seen").is_some_and(|seen| seen != is()) {
        return Err(fail("what waits has changed since it was shown, so nothing was done: look at it again"));
    }
    Ok(())
}

fn send_held_changes(s: &mut Session, v: &Value) -> CmdResult {
    still_as_shown(v, || shown_as(s))?;
    let (discard, all) = (p::bool(v, "discard").unwrap_or(false), p::bool(v, "all").unwrap_or(false));
    if discard && all {
        return Err(super::bad("`all` and `discard` are two answers: give one"));
    }
    let mut going = 0usize;
    let n = if discard {
        let (n, mail) = (s.mailbox.held_from_file().len(), s.mailbox.from_file.mail);
        drop_events_and_the_rest(s);
        s.mailbox.send_changes_from_file();
        if mail {
            s.mailbox.drop_held_mail();
        }
        n
    } else {
        s.mailbox.send_changes_from_file()
    };
    if all {
        for id in held_mail(&s.mailbox) {
            if let Ok(m) = s.mailbox.message_mut(id) {
                m.clear_held();
                going = going.saturating_add(1);
            }
        }
        s.mailbox.from_file = mailcraft_model::FromFile::default();
    }
    // (Undoing a step from before it would hold them again, some of them gone already.)
    s.forget_history();
    s.mailbox_changed();
    let (sent, discarded) = if discard { (0, n) } else { (n, 0) };
    Ok(json!({ "sent": sent, "mail": going, "discarded": discarded }))
}

/// The held changes to events, contacts, to-dos and rules go unsent: each is as its server has it
/// again, and one no server has is this computer's own.
fn drop_events_and_the_rest(s: &mut Session) {
    let mb = &mut s.mailbox;
    let held = mb.from_file.clone();
    let (events, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut mb.event_changes).into_iter().partition(|c| held.events.contains(&c.event));
    mb.event_changes = rest;
    // (The last first: the event ends as it was before the first of them.)
    for change in events.iter().rev() {
        super::remote::discard(mb, change);
    }
    mb.event_checks.retain(|c| !held.events.contains(&c.event));
    let (contacts, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut mb.contact_changes).into_iter().partition(|c| held.contacts.contains(&c.contact));
    mb.contact_changes = rest;
    for change in contacts {
        match (change.kind, change.base) {
            (ContactChangeKind::Create, _) => {
                if let Ok(c) = mb.contact_mut(change.contact) {
                    (c.folder, c.origin) = (0, Origin::default());
                }
            }
            (ContactChangeKind::Change, Some(base)) => {
                if let Ok(c) = mb.contact_mut(change.contact) {
                    *c = *base;
                }
            }
            (ContactChangeKind::Delete, Some(base)) => {
                if mb.contact(base.id).is_none() {
                    mb.add_contact(*base);
                }
            }
            (_, None) => {}
        }
    }
    for id in &held.tasks {
        if let Ok(task) = mb.task_mut(*id) {
            match task.synced.clone() {
                Some(synced) => task.set_fields(synced),
                None => task.local_only = true,
            }
        }
    }
    mb.task_gone.retain(|g| !g.held);
    for rule in mb.rules.iter_mut().filter(|r| held.rules.contains(&r.id)) {
        if rule.waiting() {
            (rule.keep, rule.enabled, rule.unanswered) = (Keep::Here, false, false);
        } else if rule.changed_here()
            && let Some(server) = rule.server.as_mut()
        {
            (rule.enabled, server.sequence) = (server.synced_enabled, server.synced_sequence);
            if !server.synced_conditions.is_empty() {
                rule.name.clone_from(&server.synced_name);
                rule.conditions.clone_from(&server.synced_conditions);
                rule.exceptions.clone_from(&server.synced_exceptions);
                rule.actions.clone_from(&server.synced_actions);
                rule.stop = server.synced_stop;
            }
        }
    }
    mb.rule_gone.retain(|g| !g.held);
}

fn use_file_rules(s: &mut Session, v: &Value) -> CmdResult {
    still_as_shown(v, || rules_shown_as(s))?;
    s.mailbox.from_file.rules_off = false;
    s.forget_history();
    s.mailbox_changed();
    Ok(json!({ "on": true }))
}

#[cfg(test)]
#[path = "from_file_tests.rs"]
mod tests;

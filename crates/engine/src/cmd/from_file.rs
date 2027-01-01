// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What came with a mailbox file waits until the owner says what becomes of it
//! ([`mailcraft_model::FromFile`]): its changes for its servers, and what its rules do to mail as it
//! comes. These are those words.

use mailcraft_model::contact_sync::{ContactChange, ContactChangeKind, MAX_CONTACT_CHANGES};
use mailcraft_model::remote::{EventChange, MAX_EVENT_CHANGES, MAX_EVENT_CHECKS, MAX_FORWARD};
use mailcraft_model::{CameFrom, FolderKind, Id, Keep, MAX_RULE_GONE, MAX_TASK_GONE, Mailbox, Message, Origin};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hasher;

use super::fail;
use crate::{CmdResult, CommandSpec, Session, p};

/// What a message waiting in an Outbox of a mailbox from a file is held with: it goes only when
/// the owner says so, whoever queued it. Kept in the message as it is here; whoever shows it puts it
/// into the owner's language.
pub const CAME_WITH_FILE: &str = "It came with a mailbox opened from a file, so it wasn't sent. Send Again sends it";

/// What a draft waiting there says instead ([`CAME_WITH_FILE`]): a draft goes with Send, with its
/// questions, never with Send Again (#1747).
pub const DRAFT_CAME_WITH_FILE: &str = "It came with a mailbox opened from a file, so it wasn't sent. Open the draft and send it";

/// What both say in the owner's own mailbox, where it is an earlier state of it or a version before this
/// one left it: nothing of it is somebody else's.
pub const WAITED: &str = "It was waiting in this mailbox when MailCraft opened it, so it wasn't sent. Send Again sends it";
pub const DRAFT_WAITED: &str = "It was waiting in this mailbox when MailCraft opened it, so it wasn't sent. Open the draft and send it";

/// What of a mailbox file somebody else wrote last is known to be this installation's own word
/// (`store::own::known`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// What sorts mail as it comes: the rules on this computer, the Safe and Blocked Senders.
    pub rules: bool,
    /// What the owner let go to each account's servers.
    pub answers: bool,
    /// Whose word the rest is.
    pub why: CameFrom,
}

impl Known {
    /// The installation's own mailbox at its first start since saves are noted: what sorts its mail and
    /// what was answered go on, and what waits is asked about once.
    pub const UPDATED: Known = Known { rules: true, answers: true, why: CameFrom::Update };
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
    // (With what an opening before this one left out, and nobody was told of yet.)
    let left_out = mb.from_file.left_out.saturating_add(cap(mb));
    let (changes, off) = (mb.held_count(), mb.from_file.rules_off);
    // One an earlier run handed to a server and heard nothing back about may have gone: it is
    // held as that (AU3-26), which says more than that it came with the file.
    let marked: BTreeSet<Id> = mb.messages.values().filter(|m| m.sending).map(|m| m.account).collect();
    for account in marked {
        super::graph_send::hold_unanswered(mb, account, mailcraft_i18n::Lang::English, &mut Vec::new());
    }
    let waiting = waiting_to_go(mb);
    for id in &waiting {
        let Ok(m) = mb.message_mut(*id) else { continue };
        let why = match (known.why, m.draft) {
            (CameFrom::Elsewhere, false) => CAME_WITH_FILE,
            (CameFrom::Elsewhere, true) => DRAFT_CAME_WITH_FILE,
            (CameFrom::Earlier | CameFrom::Update, false) => WAITED,
            (CameFrom::Earlier | CameFrom::Update, true) => DRAFT_WAITED,
        };
        m.set_held(why.to_string(), false);
    }
    if !known.answers {
        mb.take_back_answers();
        super::dav_contacts::rights_without_answers(mb);
    }
    let now = mb.hold_changes_from_file(!known.rules, known.why);
    mb.from_file.left_out = left_out;
    // (Who has nothing waiting after an update is asked nothing.)
    if known.why == CameFrom::Update && now == 0 && left_out == 0 && waiting.is_empty() {
        mb.from_file = mailcraft_model::FromFile::default();
    }
    Came { mail: waiting.len(), changes: now.saturating_sub(changes), rules: mb.from_file.rules_off && !off }
}

/// What `mb` has waiting beyond what MailCraft itself ever keeps of it goes before anything is worked
/// out of it: how much that was. It is queued work alone; an event or a contact it was about stays, as
/// the owner would have it by not sending the change. (The copies and moves of its mail have no such
/// limit, and the owner's own may be any number: they are all held, each once.)
fn cap(mb: &mut Mailbox) -> usize {
    fn over<T>(list: &mut Vec<T>, most: usize) -> Vec<T> {
        if list.len() > most { list.split_off(most) } else { Vec::new() }
    }
    let (events, contacts) = (over(&mut mb.event_changes, MAX_EVENT_CHANGES), over(&mut mb.contact_changes, MAX_CONTACT_CHANGES));
    let gone = over(&mut mb.event_checks, MAX_EVENT_CHECKS).len()
        + over(&mut mb.task_gone, MAX_TASK_GONE).len()
        + over(&mut mb.rule_gone, MAX_RULE_GONE).len();
    let mut left_out = events.len().saturating_add(contacts.len()).saturating_add(gone);
    for change in &mut mb.event_changes {
        left_out = left_out.saturating_add(over(&mut change.to, MAX_FORWARD).len());
    }
    drop_events(mb, &events);
    drop_contacts(mb, contacts);
    left_out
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

/// The messages held in an Outbox because they came with a mailbox file. (One taken out of it keeps
/// its mark and waits for nothing: put back, it is held still.)
pub fn held_mail(mailbox: &Mailbox) -> Vec<Id> {
    let queues = outboxes(mailbox);
    mailbox.messages.values().filter(|m| is_held(m) && queues.contains(&m.folder)).map(|m| m.id).collect()
}

pub(super) fn is_held(m: &Message) -> bool {
    [CAME_WITH_FILE, DRAFT_CAME_WITH_FILE, WAITED, DRAFT_WAITED].contains(&m.held.as_str())
}

/// Whether command `id` lets go of something that came with a mailbox file: it sends a message held for
/// that, writes one again that would go then, runs rules that are off for it, or is the owner's answer for
/// all of it. That is the owner's to do. Asked in one place, where every command runs
/// (`Session::run_here`), with [`Session::by_owner`]: never input from the control channel, and an agent's
/// only when the owner says yes to it there and then ([`crate::agent::classify`]).
pub fn lets_go(s: &Session, id: &str, params: &Value) -> bool {
    match id {
        "sync.sendHeldChanges" | "sync.useFileRules" => p::bool(params, "show") != Some(true),
        "mail.resend" => p::message_strict(params).ok().flatten().or(s.reading()).and_then(|m| s.mailbox.message(m)).is_some_and(is_held),
        "rules.run" => s.mailbox.from_file.rules_off,
        _ => sends_held(s, id, params),
    }
}

/// Whether command `id` sends a message that is held because it came with a mailbox file.
pub(crate) fn sends_held(s: &Session, id: &str, params: &Value) -> bool {
    let held = |m: Option<Id>| m.and_then(|m| s.mailbox.message(m)).is_some_and(is_held);
    match id {
        "mail.sendAgain" => held(p::message_strict(params).ok().flatten().or(s.reading())),
        "compose.send" | "compose.sendLater" => s.compose_named(params).is_some_and(|c| c.came_with_file || held(c.draft)),
        _ => false,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sync.sendHeldChanges", "Send Changes From This Mailbox File", "Send / Receive", send_held_changes)
            .pure()
            .when(|s| {
                let held = s.mailbox.from_file.mail || s.mailbox.from_file.left_out > 0 || s.mailbox.held_count() > 0;
                if held || !held_mail(&s.mailbox).is_empty() { None } else { Some("nothing from a mailbox file waits") }
            })
            .params(r#"{"seen": string, "discard"?: bool, "all"?: bool} | {"show": true} — the owner's word on the changes that came with a mailbox file and wait (to events, contacts, to-dos and rules, where a meeting's may write to the people invited, and to its mail, folders and categories): they go at the next Send/Receive. With all, the messages held in its Outbox go as well. (Its rules on this computer are a word of their own, sync.useFileRules.) With discard the changes never go: what its servers have is shown again, and what no server has stays on this computer. seen says what was looked at: show answers it, with what waits ({"seen", "groups": [{"does", "changes", "more"}], "mail": [message ids], "leftOut"}), and does nothing else; without it, or when what waits is no longer what was shown, nothing is done. Answers {"sent": number (how many changes are to go), "mail": number (how many messages), "discarded": number}"#),
        CommandSpec::new("sync.useFileRules", "Turn On Rules From This Mailbox File", "Send / Receive", use_file_rules)
            .pure()
            .when(|s| if s.mailbox.from_file.rules_off { None } else { Some("no rules from a mailbox file are off") })
            .params(r#"{"seen": string} | {"show": true} — the owner's yes to the rules on this computer and the Safe and Blocked Senders that came with a mailbox file: from now on they sort mail as it comes. seen says what was looked at: show answers it, with them ({"seen", "rules", "junk", "junkAccounts"}), and does nothing else; without it, or when they are no longer what was shown, nothing is done. Answers {"on": true}"#),
    ]
}

/// What is held, as one word: the owner's yes reaches what the question showed and nothing that
/// was added to it or changed in it since.
pub fn shown_as(s: &Session) -> String {
    let mb = &s.mailbox;
    let changed: HashSet<Id> = mb.event_changes.iter().map(|c| c.event).collect();
    let events: Vec<_> = mb.events.values().filter(|e| changed.contains(&e.id)).collect();
    let named: BTreeSet<Id> = mb.contact_changes.iter().map(|c| c.contact).collect();
    let people: Vec<_> = named.iter().map(|id| mb.contact(*id)).collect();
    let tasks: Vec<_> = mb.from_file.tasks.iter().map(|t| mb.task(*t)).collect();
    let mail: Vec<_> = held_mail(mb).into_iter().filter_map(|id| mb.messages.get(&id)).collect();
    let mut words = Words::default();
    mb.held_in_words(&mut |w| words.0.write(format!("{w:?}").as_bytes()));
    words.add(&(&mb.event_changes, events, &mb.contact_changes, people, tasks, mail, mb.from_file.left_out));
    words.add(&rules_shown_as(s));
    words.end()
}

/// [`shown_as`] of what sorts mail as it comes.
pub fn rules_shown_as(s: &Session) -> String {
    let mb = &s.mailbox;
    let mut words = Words::default();
    words.add(&(&mb.rules, &mb.junk, &mb.junk_accounts, mb.from_file.rules_off));
    words.end()
}

/// One word for everything written into it, none of which is kept.
#[derive(Default)]
struct Words(std::hash::DefaultHasher);

impl std::io::Write for Words {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.write(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Words {
    fn add(&mut self, what: &impl serde::Serialize) {
        let _ = serde_json::to_writer(self, what);
    }

    fn end(self) -> String {
        format!("{:016x}", self.0.finish())
    }
}

/// What the caller says was looked at (`seen`) is what is there now (`is`). Nobody's yes, a script's
/// neither, is taken for what it doesn't say it saw.
fn still_as_shown(v: &Value, is: impl FnOnce() -> String) -> Result<(), crate::CmdError> {
    match p::str(v, "seen") {
        None => {
            Err(super::bad("`seen` is missing, so nothing was done: run this with {\"show\": true}, look at what it answers, and give its `seen`"))
        }
        Some(seen) if seen != is() => Err(fail("what waits has changed since it was shown, so nothing was done: look at it again")),
        Some(_) => Ok(()),
    }
}

fn send_held_changes(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "show") == Some(true) {
        let groups: Vec<Value> =
            s.mailbox.held_groups().iter().map(|(does, changes, more)| json!({"does": does, "changes": changes, "more": more})).collect();
        return Ok(json!({"seen": shown_as(s), "groups": groups, "mail": held_mail(&s.mailbox), "leftOut": s.mailbox.from_file.left_out}));
    }
    still_as_shown(v, || shown_as(s))?;
    let (discard, all) = (p::bool(v, "discard").unwrap_or(false), p::bool(v, "all").unwrap_or(false));
    if discard && all {
        return Err(super::bad("`all` and `discard` are two answers: give one"));
    }
    let mut going = 0usize;
    let n = if discard {
        let (n, mail) = (s.mailbox.held_count(), s.mailbox.from_file.mail);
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
        s.mailbox.from_file = mailcraft_model::FromFile { rules_off: s.mailbox.from_file.rules_off, ..Default::default() };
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
    drop_events(mb, &events);
    mb.event_checks.retain(|c| !held.events.contains(&c.event));
    let (contacts, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut mb.contact_changes).into_iter().partition(|c| held.contacts.contains(&c.contact));
    mb.contact_changes = rest;
    drop_contacts(mb, contacts);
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

/// `changes` of events, which wait no more, go unsent.
fn drop_events(mb: &mut Mailbox, changes: &[EventChange]) {
    if changes.is_empty() {
        return;
    }
    log::warn!("calendar: {} waiting changes that came with a mailbox file were given up without being sent", changes.len());
    // (Looked up, not looked for: a file may have any number of each.)
    let mut there = super::remote::places(mb);
    // (The last first: the event ends as it was before the first of them.)
    for change in changes.iter().rev() {
        super::remote::discard(mb, change, &mut there);
    }
}

/// `changes` of contacts, which wait no more, go unsent.
fn drop_contacts(mb: &mut Mailbox, changes: Vec<ContactChange>) {
    for change in changes {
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
}

fn use_file_rules(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "show") == Some(true) {
        let mb = &s.mailbox;
        return Ok(json!({"seen": rules_shown_as(s), "rules": mb.rules, "junk": mb.junk, "junkAccounts": mb.junk_accounts}));
    }
    still_as_shown(v, || rules_shown_as(s))?;
    s.mailbox.from_file.rules_off = false;
    s.forget_history();
    s.mailbox_changed();
    Ok(json!({ "on": true }))
}

#[cfg(test)]
#[path = "from_file_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "from_file_large_tests.rs"]
mod large_tests;

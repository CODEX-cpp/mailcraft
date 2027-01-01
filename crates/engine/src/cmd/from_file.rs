// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What came with a mailbox file waits until the owner says what becomes of it
//! ([`mailcraft_model::FromFile`]): its changes for its servers, and what its rules do to mail as it
//! comes. These are those words.

use mailcraft_model::contact_sync::ContactChangeKind;
use mailcraft_model::{Keep, Origin};
use serde_json::{Value, json};
use std::hash::{Hash, Hasher};

use super::fail;
use crate::{CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sync.sendHeldChanges", "Send Changes From This Mailbox File", "Send / Receive", send_held_changes)
            .pure()
            .when(|s| {
                let held = s.mailbox.from_file.mail || !s.mailbox.held_from_file().is_empty();
                if held { None } else { Some("no change from a mailbox file waits") }
            })
            .params(r#"{"discard"?: bool, "seen"?: string} — the owner's word on the changes that came with a mailbox file and wait (to events, contacts, to-dos and rules, where a meeting's may write to the people invited, and to its mail, folders and categories): they go at the next Send/Receive. With discard they never go: what its servers have is shown again, and what no server has stays on this computer. With seen (from the window's question), refused when what waits is no longer what was shown. Answers {"sent": number (how many are to go), "discarded": number}"#),
        CommandSpec::new("sync.useFileRules", "Turn On Rules From This Mailbox File", "Send / Receive", use_file_rules)
            .pure()
            .when(|s| if s.mailbox.from_file.rules_off { None } else { Some("no rules from a mailbox file are off") })
            .params(r#"{} — the owner's yes to the rules on this computer and the Safe and Blocked Senders that came with a mailbox file: from now on they sort mail as it comes. Answers {"on": true}"#),
    ]
}

/// What is held, as one word: the owner's yes reaches what the question showed and nothing that
/// was added to it since.
pub fn shown_as(s: &Session) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    serde_json::to_string(&s.mailbox.held_from_file()).unwrap_or_default().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn send_held_changes(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "seen").is_some_and(|seen| seen != shown_as(s)) {
        return Err(fail("what waits has changed since it was shown, so nothing was done: look at it again"));
    }
    let discard = p::bool(v, "discard").unwrap_or(false);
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
    // (Undoing a step from before it would hold them again, some of them gone already.)
    s.forget_history();
    s.mailbox_changed();
    Ok(if discard { json!({ "sent": 0, "discarded": n }) } else { json!({ "sent": n, "discarded": 0 }) })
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

fn use_file_rules(s: &mut Session, _: &Value) -> CmdResult {
    s.mailbox.from_file.rules_off = false;
    s.forget_history();
    s.mailbox_changed();
    Ok(json!({ "on": true }))
}

#[cfg(test)]
#[path = "from_file_tests.rs"]
mod tests;

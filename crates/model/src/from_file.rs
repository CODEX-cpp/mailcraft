// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a mailbox file had queued for servers besides its mail: changes to events, contacts,
//! to-dos and rules. Confirming where the file's accounts connect says nothing about those, and
//! some of them write to other people (a meeting's invitations) or change what others share, so
//! each waits, neither sent nor dropped, until the owner says it may go
//! ([`Mailbox::send_changes_from_file`]).
//!
//! An item is held by its id rather than by its note: a note that is written anew (the owner
//! changes the held event once more, a download goes over it) is still held. Kept in the mailbox,
//! so that it holds at the next start as well.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::remote::{EventChange, EventChangeKind};
use crate::{Address, Event, Id, Mailbox, Rule, Task};

/// The items whose waiting changes came with a mailbox file and are held (the deletions of rules
/// and to-dos, whose items are gone, say so themselves: [`crate::RuleGone::held`],
/// [`crate::TaskGone::held`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FromFile {
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub events: BTreeSet<Id>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub contacts: BTreeSet<Id>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub tasks: BTreeSet<Id>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub rules: BTreeSet<Id>,
}

impl FromFile {
    pub fn is_empty(&self) -> bool {
        *self == FromFile::default()
    }
}

/// What a held change is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HeldKind {
    Event,
    Contact,
    Task,
    Rule,
}

/// One change that is held, for the owner to see what a yes sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldChange {
    pub kind: HeldKind,
    /// The item's title or name, as the file has it: text from outside. Empty for a deleted item
    /// of which only the server's id is known.
    pub name: String,
    /// It deletes the item on the server.
    pub deletes: bool,
    /// The people the server may write to because of it.
    pub to: Vec<Address>,
}

/// Whether a run would tell the to-do's server something of it.
fn task_waits(t: &Task) -> bool {
    t.origin.account != 0 && !t.local_only && (t.origin.id.is_empty() || t.patch().is_some())
}

fn rule_waits(r: &Rule) -> bool {
    r.account != 0 && (r.waiting() || r.changed_here())
}

impl Mailbox {
    /// Hold every change to events, contacts, to-dos and rules that waits for a server: the
    /// mailbox has just come from a file. How many are held.
    pub fn hold_changes_from_file(&mut self) -> usize {
        let mut events: BTreeSet<Id> = self.event_changes.iter().map(|c| c.event).collect();
        // (A deletion said to have finished a move: should a download still show the original, the
        // copy is deleted again, with no word from the owner.)
        for check in self.event_checks.iter().filter(|c| !c.moved.is_empty()) {
            events.insert(check.event);
            events.extend(self.events.values().filter(|e| e.origin.id == check.moved).map(|e| e.id));
        }
        self.from_file = FromFile {
            events,
            contacts: self.contact_changes.iter().map(|c| c.contact).collect(),
            tasks: self.tasks.values().filter(|t| task_waits(t)).map(|t| t.id).collect(),
            rules: self.rules.iter().filter(|r| rule_waits(r)).map(|r| r.id).collect(),
        };
        for gone in &mut self.rule_gone {
            gone.held = true;
        }
        for gone in &mut self.task_gone {
            gone.held = true;
        }
        self.held_from_file().len()
    }

    /// The owner's yes: what [`Mailbox::hold_changes_from_file`] held goes with the next run of
    /// its account. How many changes that is.
    pub fn send_changes_from_file(&mut self) -> usize {
        let held = self.held_from_file().len();
        self.from_file = FromFile::default();
        for gone in &mut self.rule_gone {
            gone.held = false;
        }
        for gone in &mut self.task_gone {
            gone.held = false;
        }
        held
    }

    /// The changes held since the mailbox came from a file, those of events first.
    pub fn held_from_file(&self) -> Vec<HeldChange> {
        let mut held = Vec::new();
        for change in self.event_changes.iter().filter(|c| self.from_file.events.contains(&c.event)) {
            let event = self.event(change.event).or(change.base.as_deref());
            held.push(HeldChange {
                kind: HeldKind::Event,
                name: event.map(|e| e.title.clone()).unwrap_or_default(),
                deletes: change.kind == EventChangeKind::Delete,
                to: self.written_to(change),
            });
        }
        for change in self.contact_changes.iter().filter(|c| self.from_file.contacts.contains(&c.contact)) {
            let contact = self.contact(change.contact).or(change.base.as_deref());
            held.push(HeldChange {
                kind: HeldKind::Contact,
                name: contact.map(|c| c.name()).unwrap_or_default(),
                deletes: change.kind == crate::contact_sync::ContactChangeKind::Delete,
                to: Vec::new(),
            });
        }
        let one = |kind, name: &str, deletes| HeldChange { kind, name: name.to_string(), deletes, to: Vec::new() };
        held.extend(
            self.tasks.values().filter(|t| self.from_file.tasks.contains(&t.id) && task_waits(t)).map(|t| one(HeldKind::Task, &t.title, false)),
        );
        held.extend(self.task_gone.iter().filter(|g| g.held).map(|_| one(HeldKind::Task, "", true)));
        held.extend(self.rules.iter().filter(|r| self.from_file.rules.contains(&r.id) && rule_waits(r)).map(|r| one(HeldKind::Rule, &r.name, false)));
        held.extend(self.rule_gone.iter().filter(|g| g.held).map(|g| one(HeldKind::Rule, g.made.as_deref().map_or("", |r| r.name.as_str()), true)));
        held
    }

    /// Who the server may write to for a change of an event: the people invited before it and
    /// after, those it is forwarded to, and the organizer an answer goes to.
    fn written_to(&self, change: &EventChange) -> Vec<Address> {
        let event = self.event(change.event);
        let invited = |e: Option<&Event>| e.map(|e| e.attendees.iter().map(|a| a.address.clone()).collect::<Vec<_>>()).unwrap_or_default();
        let mut to = match change.kind {
            EventChangeKind::Forward => change.to.clone(),
            EventChangeKind::Respond => event.or(change.base.as_deref()).and_then(|e| e.organizer.clone()).into_iter().collect(),
            _ => [invited(event), invited(change.base.as_deref())].concat(),
        };
        let mut seen = BTreeSet::new();
        to.retain(|a| seen.insert(a.email.to_ascii_lowercase()));
        to
    }
}

#[cfg(test)]
#[path = "from_file_tests.rs"]
mod tests;

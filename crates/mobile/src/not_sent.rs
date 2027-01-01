// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What no server has of the owner's, counted for the question before the data on the phone is
//! removed ([`crate::Core::not_sent`]). Everything is in one of three counts; one that can't be
//! told (a change that is held back, or was refused) counts as not there.

use std::collections::HashSet;

use mailcraft_engine::Session;
use mailcraft_engine::cmd::account;
use mailcraft_engine::cmd::contacts_remote::home;
use mailcraft_engine::sync_driver::round::server_accounts;
use mailcraft_model::{AccountKind, FolderKind, Id, Mailbox, Origin, Pending, Task};

use crate::text::count_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct NotSent {
    /// The messages in the Outbox, held ones and those with a Send time too.
    pub messages: u32,
    /// The changes to mail, calendars, to-dos and contacts that their servers haven't been told.
    pub changes: u32,
    /// What is kept on this phone alone, and waits for no server: mail, events, to-dos and contacts
    /// that are no server's (an imported calendar's, say), notes and journal entries.
    pub only_here: u32,
}

pub(crate) fn not_sent(s: &Session) -> NotSent {
    let mb = &s.mailbox;
    let outboxes: HashSet<Id> = mb.folders.iter().filter(|f| f.kind == FolderKind::Outbox).map(|f| f.id).collect();
    let messages = mb.messages.values().filter(|m| outboxes.contains(&m.folder)).count();
    let servers = server_accounts(s);
    let mail: usize = servers.iter().map(|id| account::unpushed(s, *id)).sum();
    let changes = mail + mb.event_changes.len() + mb.contact_changes.len() + tasks_changed(mb);
    let only_here = mail_only_here(s, &servers, &outboxes) + events_only_here(mb) + tasks_only_here(mb) + contacts_only_here(mb);
    NotSent { messages: count_of(messages), changes: count_of(changes), only_here: count_of(only_here + mb.notes.len() + mb.journal.len()) }
}

/// The mail outside the Outbox that is in no account with a server, or that an IMAP account's
/// server has never had and isn't about to be given (a draft, say). What another server hasn't
/// got is among its account's changes.
fn mail_only_here(s: &Session, servers: &[Id], outboxes: &HashSet<Id>) -> usize {
    let mb = &s.mailbox;
    let imap = |id: Id| mb.account(id).is_some_and(|a| a.kind == AccountKind::Imap);
    let mut counted: HashSet<Id> = servers.iter().filter(|id| imap(**id)).flat_map(|id| account::messages_to_place(s, *id)).collect();
    counted.extend(mb.pending.iter().filter_map(|p| match p {
        Pending::Move { message, uid, .. } if *uid != 0 => Some(*message),
        _ => None,
    }));
    let no_servers = |account: Id| !servers.contains(&account);
    mb.messages
        .values()
        .filter(|m| !outboxes.contains(&m.folder))
        .filter(|m| no_servers(m.account) || (imap(m.account) && m.uid == 0 && !counted.contains(&m.id)))
        .count()
}

fn on_no_server(origin: &Origin) -> bool {
    origin.is_local() || origin.id.is_empty()
}

/// (A copy of a calendar on the web is read again from there.)
fn events_only_here(mb: &Mailbox) -> usize {
    let waiting: HashSet<Id> = mb.event_changes.iter().map(|c| c.event).collect();
    let copied: HashSet<Id> = mb.calendars.iter().filter(|c| c.is_subscribed()).map(|c| c.id).collect();
    mb.events.values().filter(|e| on_no_server(&e.origin) && !waiting.contains(&e.id) && !copied.contains(&e.calendar)).count()
}

fn contacts_only_here(mb: &Mailbox) -> usize {
    let waiting: HashSet<Id> = mb.contact_changes.iter().map(|c| c.contact).collect();
    mb.contacts.values().filter(|c| (home(mb, c.folder).is_none() || on_no_server(&c.origin)) && !waiting.contains(&c.id)).count()
}

/// Waiting to be made on its account's server.
fn to_be_made(t: &Task) -> bool {
    !t.origin.is_local() && t.origin.id.is_empty() && !t.local_only
}

fn tasks_changed(mb: &Mailbox) -> usize {
    let changed = |t: &Task| to_be_made(t) || (!on_no_server(&t.origin) && t.patch().is_some());
    mb.task_gone.len() + mb.tasks.values().filter(|t| changed(t)).count()
}

fn tasks_only_here(mb: &Mailbox) -> usize {
    mb.tasks.values().filter(|t| on_no_server(&t.origin) && !to_be_made(t)).count()
}

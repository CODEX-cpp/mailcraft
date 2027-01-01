// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a mailbox file had queued for servers besides what waits in its Outbox: changes to events,
//! contacts, to-dos and rules, and those of its mail. Confirming where the file's accounts connect
//! says nothing about those, and some of them write to other people (a meeting's invitations),
//! change what others share or delete the owner's mail, so each waits, neither sent nor dropped,
//! until the owner says it may go ([`Mailbox::send_changes_from_file`]).
//!
//! An event, contact, to-do or rule is held by its id rather than by its note: a note that is
//! written anew (the owner changes the held event once more, a download goes over it) is still held.
//! The changes of its mail are mostly no notes at all but what a comparison with the server's last
//! word finds, and a listing may make more of them out of what the file says: they are held by one
//! switch for the whole mailbox ([`FromFile::mail`]), behind which nothing of any account's mail goes
//! up but what is sent. Kept in the mailbox, so that it holds at the next start as well.
//!
//! What the file would do to mail as it comes is off as well until the owner turns it on
//! ([`FromFile::rules_off`]): its rules on this computer, and its Safe and Blocked Senders.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::{AccountKind, Folder, FolderKind, FollowUp, Mailbox, Pending, Queued};
use crate::remote::{EventChange, EventChangeKind};
use crate::sync::{RemoteFlags, same_category};
use crate::{Address, Event, FlagStatus, Id, Message, Rule, Task, keywords};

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
    /// Something of its mail waited (marks, moves, deletions, copies, drafts, folders, categories,
    /// reminders, snoozes): none of that goes, whatever account it is of.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mail: bool,
    /// Its rules on this computer and its Safe and Blocked Senders leave mail that comes alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rules_off: bool,
    /// Every item with a lower id came with the file: a change that is only found later, by what the
    /// file said of it, is held too ([`Mailbox::came_with_file`]). 0: none did.
    #[serde(skip_serializing_if = "is_no_id")]
    pub before: Id,
}

fn is_no_id(id: &Id) -> bool {
    *id == 0
}

/// Whether the reminder `f` will flag its message when its time comes.
fn will_flag(f: FollowUp) -> bool {
    f.if_no_reply && f.raised.is_none() && !f.dismissed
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
    Mail,
    Draft,
    Folder,
    Category,
    Reminder,
}

/// One change that is held, for the owner to see what a yes sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldChange {
    pub kind: HeldKind,
    /// The rule, event or message it is about, where it is here; else 0.
    pub id: Id,
    /// The item's title or name, as the file has it: text from outside. Empty for a deleted item
    /// of which only the server's id is known.
    pub name: String,
    /// It deletes the item on the server.
    pub deletes: bool,
    /// The people the server may write to because of it.
    pub to: Vec<Address>,
    /// The folder a message goes into; 0 when it isn't moved.
    pub into: Id,
}

impl HeldChange {
    fn new(kind: HeldKind, id: Id, name: &str, deletes: bool) -> HeldChange {
        HeldChange { kind, id, name: name.to_string(), deletes, to: Vec::new(), into: 0 }
    }

    /// What matters most first: a rule, which acts from then on; what writes to people; what
    /// deletes; what moves; the rest.
    fn weight(&self) -> u8 {
        match self {
            HeldChange { kind: HeldKind::Rule, .. } => 0,
            HeldChange { to, .. } if !to.is_empty() => 1,
            HeldChange { deletes: true, .. } => 2,
            HeldChange { into, .. } if *into != 0 => 3,
            _ => 4,
        }
    }
}

/// Whether a run would tell the to-do's server something of it.
fn task_waits(t: &Task) -> bool {
    t.origin.account != 0 && !t.local_only && (t.origin.id.is_empty() || t.patch().is_some())
}

fn rule_waits(r: &Rule) -> bool {
    r.account != 0 && (r.waiting() || r.changed_here())
}

impl Mailbox {
    /// Hold every change that waits for a server: the mailbox has just come from a file. What its
    /// rules do to mail that comes is off besides, when `rules_off` and there is anything of it
    /// ([`Mailbox::sorts_mail`]). How many changes are held.
    pub fn hold_changes_from_file(&mut self, rules_off: bool) -> usize {
        // (What a server said it took and no download has shown: one that shows otherwise puts the
        // event back, or deletes the copy a move left, with no word from the owner.)
        let mut events: BTreeSet<Id> = self.event_changes.iter().map(|c| c.event).collect();
        for check in &self.event_checks {
            events.insert(check.event);
            if !check.moved.is_empty() {
                events.extend(self.events.values().filter(|e| e.origin.id == check.moved).map(|e| e.id));
            }
        }
        self.from_file = FromFile {
            events,
            contacts: self.contact_changes.iter().map(|c| c.contact).collect(),
            tasks: self.tasks.values().filter(|t| task_waits(t)).map(|t| t.id).collect(),
            // (One with nothing known of what the server last had may differ once that is read.)
            rules: self.rules.iter().filter(|r| rule_waits(r) || r.synced_empty()).map(|r| r.id).collect(),
            mail: !self.mail_waiting().is_empty(),
            rules_off: rules_off && self.sorts_mail(),
            before: self.next_id,
        };
        for gone in &mut self.rule_gone {
            gone.held = true;
        }
        for gone in &mut self.task_gone {
            gone.held = true;
        }
        self.held_from_file().len()
    }

    /// How many changes [`Mailbox::hold_changes_from_file`] would hold.
    pub fn count_changes_from_file(&self) -> usize {
        let tasks = self.tasks.values().filter(|t| task_waits(t)).count() + self.task_gone.len();
        let rules = self.rules.iter().filter(|r| rule_waits(r)).count() + self.rule_gone.len();
        self.event_changes.len() + self.contact_changes.len() + tasks + rules + self.mail_waiting().len()
    }

    /// The owner's yes: what [`Mailbox::hold_changes_from_file`] held goes with the next run of
    /// its account. How many changes that is. (Not a yes to its rules.)
    pub fn send_changes_from_file(&mut self) -> usize {
        let held = self.held_from_file().len();
        let was = std::mem::take(&mut self.from_file);
        self.from_file = FromFile { rules_off: was.rules_off, before: was.before, ..Default::default() };
        for gone in &mut self.rule_gone {
            gone.held = false;
        }
        for gone in &mut self.task_gone {
            gone.held = false;
        }
        held
    }

    /// Whether the item `id` came with a mailbox file ([`FromFile::before`]).
    pub fn came_with_file(&self, id: Id) -> bool {
        id < self.from_file.before
    }

    /// Whether anything here sorts mail as it comes: a rule that runs on this computer, or Safe or
    /// Blocked Senders. (A rule the server has runs there, and here only says which come after it.)
    pub fn sorts_mail(&self) -> bool {
        self.rules.iter().any(|r| !r.on_server() && r.enabled) || !self.junk.is_empty() || self.junk_accounts.values().any(|l| !l.is_empty())
    }

    /// The changes held since the mailbox came from a file, those that matter most first.
    pub fn held_from_file(&self) -> Vec<HeldChange> {
        let mut held = Vec::new();
        for change in self.event_changes.iter().filter(|c| self.from_file.events.contains(&c.event)) {
            let event = self.event(change.event).or(change.base.as_deref());
            let name = event.map(|e| e.title.as_str()).unwrap_or_default();
            let deletes = change.kind == EventChangeKind::Delete;
            held.push(HeldChange { to: self.written_to(change), ..HeldChange::new(HeldKind::Event, change.event, name, deletes) });
        }
        for change in self.contact_changes.iter().filter(|c| self.from_file.contacts.contains(&c.contact)) {
            let contact = self.contact(change.contact).or(change.base.as_deref());
            let name = contact.map(|c| c.name()).unwrap_or_default();
            held.push(HeldChange::new(HeldKind::Contact, change.contact, &name, change.kind == crate::contact_sync::ContactChangeKind::Delete));
        }
        let tasks = self.tasks.values().filter(|t| self.from_file.tasks.contains(&t.id) && task_waits(t));
        held.extend(tasks.map(|t| HeldChange::new(HeldKind::Task, t.id, &t.title, false)));
        held.extend(self.task_gone.iter().filter(|g| g.held).map(|_| HeldChange::new(HeldKind::Task, 0, "", true)));
        let rules = self.rules.iter().filter(|r| self.from_file.rules.contains(&r.id) && rule_waits(r));
        held.extend(rules.map(|r| HeldChange::new(HeldKind::Rule, r.id, &r.name, false)));
        let gone = self.rule_gone.iter().filter(|g| g.held);
        held.extend(gone.map(|g| HeldChange::new(HeldKind::Rule, 0, g.made.as_deref().map_or("", |r| r.name.as_str()), true)));
        if self.from_file.mail {
            held.extend(self.mail_waiting());
        }
        held.sort_by_key(HeldChange::weight);
        held
    }

    /// What of the mailbox waits for a server, or for its time to change what one has, besides what
    /// is sent and the changes to events, contacts, to-dos and rules. By what the mailbox says alone,
    /// whether or not the next run would take it: one that can't go yet may go once a folder is
    /// listed.
    fn mail_waiting(&self) -> Vec<HeldChange> {
        // Each list of the mailbox is named here, so that a new one doesn't build until it is
        // looked at: does it have a server told anything, or anything done to the owner's mail?
        let Mailbox {
            // Told of below.
            clear_markers,
            accounts,
            folders,
            messages,
            pending,
            reminder_actions,
            queued,
            account_categories,
            synced_categories,
            category_sweeps,
            category_renames,
            sent_copies_unwanted,
            follow_ups_pending,
            // Held by themselves ([`Mailbox::hold_changes_from_file`]).
            contacts: _,
            contact_changes: _,
            events: _,
            event_changes: _,
            event_checks: _,
            tasks: _,
            task_gone: _,
            rules: _,
            rule_gone: _,
            junk: _,
            junk_accounts: _,
            from_file: _,
            // What is here alone, what a server said, and how things are shown.
            version: _,
            draft_tag: _,
            account_order: _,
            default_account_id: _,
            contact_folders: _,
            contact_place: _,
            calendars: _,
            notes: _,
            journal: _,
            categories: _,
            signatures: _,
            dav_said: _,
            shared_task_lists: _,
            local_tasks: _,
            task_place: _,
            search_favorites: _,
            all_accounts_favorites: _,
            favorites_from_server: _,
            server_categories: _,
            local_categories: _,
            category_writes: _,
            own_lists_began: _,
            zone: _,
            redecoded: _,
            unhollowed: _,
            imap_windowed: _,
            public_keys: _,
            device_limits: _,
            next_id: _,
            organisation_domains: _,
            // Drafts and copies on a server that are hidden here; nothing is asked of it for them.
            refused_copies: _,
            sent_drafts_left: _,
            // Not in the file.
            categories_found: _,
            category_stamp: _,
            rule_work: _,
            tasks_awaiting_message: _,
            moved_across: _,
            gone_with_folders: _,
        } = self;
        let mut out = Vec::new();
        let on_server = |id: Id| self.account(id).is_some_and(|a| a.kind.has_server());
        let by_id: HashMap<Id, &Folder> = folders.iter().map(|f| (f.id, f)).collect();
        for m in messages.values() {
            self.message_waiting(m, &by_id, &mut out);
        }
        for p in pending {
            out.push(match p {
                Pending::Delete { seen, .. } => HeldChange::new(HeldKind::Mail, 0, seen.as_ref().map_or("", |s| s.subject.as_str()), true),
                Pending::Move { message, to, .. } => self.moved(*message, *to),
            });
        }
        for q in queued {
            out.push(match q {
                Queued::DeleteFolder { shown, .. } => HeldChange::new(HeldKind::Folder, 0, &shown.name, true),
                Queued::DeleteMessage { kept, .. } => HeldChange::new(HeldKind::Mail, 0, kept.as_deref().map_or("", |m| m.subject.as_str()), true),
                Queued::CopyMessage { copy, .. } => self.moved(*copy, self.message(*copy).map_or(0, |m| m.folder)),
                Queued::PlaceMessage { message, .. } => self.moved(*message, self.message(*message).map_or(0, |m| m.folder)),
            });
        }
        for f in folders {
            // (An IMAP or JMAP server is told nothing of a folder by itself.)
            let kind = self.account(f.account).map(|a| a.kind);
            if !matches!(kind, Some(AccountKind::Microsoft | AccountKind::Exchange)) {
                continue;
            }
            let waits = match &f.server {
                None if f.awaiting_listing => false,
                None => f.kind == FolderKind::Custom || (f.kind == FolderKind::Archive && kind == Some(AccountKind::Exchange)),
                Some(s) if s.well_known || f.kind != FolderKind::Custom => false,
                Some(s) => {
                    let parent = f.parent.and_then(|p| by_id.get(&p));
                    f.name != s.name || parent.map_or("", |p| p.server.as_ref().map_or("", |s| s.id.as_str())) != s.parent
                }
            };
            // (That Archive is made only for mail put into it.)
            if waits && (f.kind == FolderKind::Custom || self.messages_in(f.id).next().is_some()) {
                out.push(HeldChange::new(HeldKind::Folder, 0, &f.name, false));
            }
        }
        for (owner, synced) in synced_categories.iter().filter(|(owner, _)| on_server(**owner)) {
            let here = account_categories.get(owner).map(Vec::as_slice).unwrap_or_default();
            let local = |name: &str| self.category_is_local(*owner, name);
            let changed = here.iter().filter(|c| !local(&c.name) && !synced.contains(c));
            out.extend(changed.map(|c| HeldChange::new(HeldKind::Category, 0, &c.name, false)));
            let gone = synced.iter().filter(|s| !here.iter().any(|c| !local(&c.name) && same_category(&c.name, &s.name)));
            out.extend(gone.map(|s| HeldChange::new(HeldKind::Category, 0, &s.name, true)));
        }
        let renamed = category_sweeps.values().flatten().map(|s| &s.to).chain(category_renames.values().flat_map(|r| r.values()));
        out.extend(renamed.map(|name| HeldChange::new(HeldKind::Category, 0, name, false)));
        if !reminder_actions.is_empty() {
            let titles: HashMap<(Id, &str), &str> =
                self.events.values().map(|e| ((e.origin.account, e.origin.id.as_str()), e.title.as_str())).collect();
            out.extend(reminder_actions.iter().map(|a| {
                let title = titles.get(&(a.account, a.remote.as_str())).copied().unwrap_or_default();
                HeldChange::new(HeldKind::Reminder, 0, title, false)
            }));
        }
        out.extend(clear_markers.iter().map(|_| HeldChange::new(HeldKind::Draft, 0, "", true)));
        // (A reminder "if nobody replies" flags the mail it is for, on its server too.)
        out.extend(follow_ups_pending.iter().map(|_| HeldChange::new(HeldKind::Reminder, 0, "", false)));
        out.extend(sent_copies_unwanted.iter().map(|_| HeldChange::new(HeldKind::Mail, 0, "", true)));
        for kept in accounts.iter().flat_map(|a| &a.snoozes_kept) {
            out.push(HeldChange { into: kept.snooze.from, ..HeldChange::new(HeldKind::Mail, 0, &kept.seen.subject, false) });
        }
        out
    }

    fn moved(&self, id: Id, to: Id) -> HeldChange {
        let subject = self.message(id).map_or("", |m| m.subject.as_str());
        HeldChange { into: to, ..HeldChange::new(HeldKind::Mail, id, subject, false) }
    }

    /// What of the message `m` waits, of [`Mailbox::mail_waiting`].
    fn message_waiting(&self, m: &Message, folders: &HashMap<Id, &Folder>, out: &mut Vec<HeldChange>) {
        let Some(account) = self.account(m.account) else { return };
        // (What is in an Outbox is sent, and held as that.)
        let folder = folders.get(&m.folder);
        let queued = folder.is_some_and(|f| f.kind == FolderKind::Outbox);
        if m.moving_out.is_some() {
            out.push(self.moved(m.id, m.folder));
        }
        if let Some(draft) = &m.server_draft {
            if draft.pending && !queued {
                out.push(HeldChange::new(HeldKind::Draft, m.id, &m.subject, false));
            }
            // (A copy a save may have left on the server of one that goes Encrypted, looked for there.)
            let sealed = m.encrypt == Some(true) || m.encrypt_with.is_some() || m.sealed_draft || m.local_only || account.encryption.when_possible;
            if sealed && !draft.clear_looked && !draft.marker.is_empty() && (!m.draft || m.local_only) {
                out.push(HeldChange::new(HeldKind::Draft, m.id, &m.subject, true));
            }
        }
        if let Some(z) = m.snooze.filter(|z| z.waiting()) {
            out.push(self.moved(m.id, z.from));
        }
        if m.follow_up.is_some_and(will_flag) {
            out.push(HeldChange::new(HeldKind::Reminder, m.id, &m.subject, false));
        }
        if queued {
            return;
        }
        let mut marked = m.gmail_move_waiting().is_some();
        if let Some(base) = m.synced.filter(|base| m.uid != 0 && base.uid == m.uid) {
            let here = RemoteFlags::of(m, base.uid);
            marked |= (here.read, here.flagged, here.answered) != (base.read, base.flagged, base.answered);
            if account.kind == AccountKind::Imap {
                let (add, remove) = keywords::changes(m, |name| self.category_of(m.account, name).is_some());
                marked |= !add.is_empty() || !remove.is_empty();
            }
        }
        // (One the file says is gone from there too: a listing may find it there after all.)
        if let Some(s) = m.server.as_ref().filter(|s| !s.id.is_empty()) {
            let has = |list: &[String], name: &String| list.iter().any(|c| same_category(c, name));
            let jmap = account.kind == AccountKind::Jmap;
            marked |= m.read != s.read.unwrap_or(false)
                || (jmap && (m.answered, m.forwarded) != (s.answered, s.forwarded))
                || (jmap && (m.flag == FlagStatus::Flagged) != (s.flag == FlagStatus::Flagged))
                || (!jmap && (m.flag != s.flag || (m.flag == FlagStatus::Flagged && m.flag_due != s.flag_due)))
                || (!jmap && !(m.categories.iter().all(|c| has(&s.categories, c)) && s.categories.iter().all(|c| has(&m.categories, c))))
                || (!jmap && m.server_draft.is_none() && m.importance != s.importance);
            let there = folder.and_then(|f| f.server.as_ref()).is_some_and(|f| f.id == s.folder);
            // (Refused before, or filed there by the server itself: not asked for.)
            let drafts = |f: &&Folder| f.kind == FolderKind::Drafts && f.server.as_ref().is_some_and(|f| f.id == s.folder);
            let sent = m.sent_here && folder.is_some_and(|f| f.kind == FolderKind::Sent) && folders.values().any(|f| drafts(f));
            if !there && (jmap || (s.refused_move != Some(m.folder) && !sent)) {
                out.push(self.moved(m.id, m.folder));
            }
        }
        if marked {
            out.push(HeldChange::new(HeldKind::Mail, m.id, &m.subject, false));
        }
    }

    /// The owner won't have what is held of the mail sent: it is as its server has it again, as far
    /// as that is known here, and each folder is read afresh for the rest. What no server has stays
    /// on this computer.
    pub fn drop_held_mail(&mut self) {
        for p in std::mem::take(&mut self.pending) {
            let Pending::Move { account, message, from, uid, synced, .. } = p else { continue };
            let back = self.folders.iter().find(|f| f.account == account && f.remote == from && !from.is_empty()).map(|f| f.id);
            let taken = self.messages.values().any(|m| Some(m.folder) == back && m.uid == uid);
            if let (Some(back), false, Ok(m)) = (back, taken, self.message_mut(message))
                && m.account == account
                && m.uid == 0
            {
                (m.folder, m.uid, m.synced) = (back, uid, synced);
            }
        }
        for q in std::mem::take(&mut self.queued) {
            // (A copy the server never made is no message of its folder there: it is one of this
            // computer's own.)
            if let Queued::CopyMessage { copy: id, .. } | Queued::PlaceMessage { message: id, .. } = q
                && let Ok(m) = self.message_mut(id)
            {
                m.placed.clear();
            }
        }
        let there: HashMap<(Id, String), Id> =
            self.folders.iter().filter_map(|f| f.server.as_ref().map(|s| ((f.account, s.id.clone()), f.id))).collect();
        let outboxes: BTreeSet<Id> = self.folders.iter().filter(|f| f.kind == FolderKind::Outbox).map(|f| f.id).collect();
        let waiting: Vec<Id> = self.messages.values().filter(|m| !outboxes.contains(&m.folder)).map(|m| m.id).collect();
        for id in waiting {
            let Some(mut m) = self.message(id).cloned() else { continue };
            let was = m.clone();
            (m.moving_out, m.snooze) = (None, m.snooze.filter(|z| !z.waiting()));
            m.follow_up = m.follow_up.filter(|f| !will_flag(*f));
            if let Some(draft) = m.server_draft.as_mut() {
                (draft.pending, draft.clear_looked) = (false, true);
            }
            if m.gmail_move_waiting().is_some() {
                m.gmail_category = m.gmail_synced;
            }
            if let Some(base) = m.synced.filter(|base| m.uid != 0 && base.uid == m.uid) {
                (m.read, m.answered) = (base.read, base.answered);
                if base.flagged != (m.flag == FlagStatus::Flagged) {
                    m.flag = if base.flagged { FlagStatus::Flagged } else { FlagStatus::None };
                }
                // (A category put on here stays here; one taken off comes back with the server's word.)
                let (add, remove) = keywords::changes(&m, |_| true);
                m.keywords.took(&[], &remove, &add);
            }
            if let Some(s) = m.server.clone().filter(|s| !s.id.is_empty()) {
                (m.read, m.flag, m.flag_due) = (s.read.unwrap_or(false), s.flag, s.flag_due);
                if self.account(m.account).is_some_and(|a| a.kind == AccountKind::Jmap) {
                    (m.answered, m.forwarded) = (s.answered, s.forwarded);
                } else {
                    (m.categories, m.importance) = (s.categories.clone(), s.importance);
                }
                match there.get(&(m.account, s.folder.clone())) {
                    Some(folder) => m.folder = *folder,
                    // (Nothing here is that folder: the message is this computer's own, and the
                    // server's comes down again where it is.)
                    None => (m.server, m.server_draft) = (None, None),
                }
            }
            if m != was
                && let Ok(now) = self.message_mut(id)
            {
                *now = m;
            }
        }
        let moved: Vec<(Id, Option<Id>)> = self
            .folders
            .iter()
            .filter_map(|f| f.server.as_ref().filter(|s| !s.well_known).map(|s| (f.id, there.get(&(f.account, s.parent.clone())).copied())))
            .collect();
        for (id, parent) in moved {
            if let Ok(f) = self.folder_mut(id)
                && f.kind == FolderKind::Custom
                && let Some(s) = &f.server
            {
                (f.name, f.parent) = (s.name.clone(), parent);
            }
        }
        for f in &mut self.folders {
            // (Read again from its start: what was deleted here comes back.)
            f.imap_status = None;
            match f.server.as_mut() {
                Some(s) => {
                    s.sync_state.clear();
                    (s.counts, s.relist, s.relist_gen) = (None, true, s.relist_gen.wrapping_add(1));
                }
                None => {}
            }
        }
        self.keep_unsent_folders_here();
        for (owner, synced) in &self.synced_categories {
            let local: Vec<_> =
                self.account_categories.get(owner).into_iter().flatten().filter(|c| self.category_is_local(*owner, &c.name)).cloned().collect();
            self.account_categories.insert(*owner, synced.iter().cloned().chain(local).collect());
        }
        self.category_sweeps.clear();
        self.category_renames.clear();
        self.reminder_actions.clear();
        self.clear_markers.clear();
        self.sent_copies_unwanted.clear();
        self.follow_ups_pending.clear();
        self.accounts.iter_mut().for_each(|a| a.snoozes_kept.clear());
        // (Should anything of it be left, it is still held, and still shown.)
        self.from_file.mail = !self.mail_waiting().is_empty();
    }

    /// The folders no server has, of an account whose server would be told to make them, go; the mail
    /// in them goes into the folder for imported mail on this computer.
    fn keep_unsent_folders_here(&mut self) {
        let makes: BTreeSet<Id> =
            self.accounts.iter().filter(|a| matches!(a.kind, AccountKind::Microsoft | AccountKind::Exchange)).map(|a| a.id).collect();
        let unsent = |f: &&Folder| makes.contains(&f.account) && f.server.is_none() && !f.awaiting_listing;
        let custom: Vec<Id> = self.folders.iter().filter(unsent).filter(|f| f.kind == FolderKind::Custom).map(|f| f.id).collect();
        let from: BTreeSet<Id> =
            self.folders.iter().filter(unsent).filter(|f| f.kind == FolderKind::Archive).map(|f| f.id).chain(custom.iter().copied()).collect();
        let mail: Vec<Id> = self.messages.values().filter(|m| from.contains(&m.folder)).map(|m| m.id).collect();
        if !mail.is_empty() {
            let Ok(into) = self.imported_folder(false) else { return };
            let local = self.local_account();
            for id in mail {
                if let Ok(m) = self.message_mut(id) {
                    (m.account, m.folder, m.uid, m.synced, m.server, m.server_draft) = (local, into, 0, None, None, None);
                }
            }
        }
        self.remove_folders(&custom);
        for a in &mut self.accounts {
            a.snoozed_folder = a.snoozed_folder.filter(|f| !custom.contains(f));
        }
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

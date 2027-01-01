// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a removal loses for good: everything a mailbox can hold is in one count, or on a server.

use std::sync::Arc;

use mailcraft_engine::Session;
use mailcraft_model::contact_sync::{ContactChange, ContactFolder};
use mailcraft_model::remote::EventChange;
use mailcraft_model::subscription::Subscription;
use mailcraft_model::sync::ServerMessage;
use mailcraft_model::{
    Account, AccountKind, Calendar, Contact, Event, FolderKind, Id, JournalEntry, Mailbox, Message, Note, Origin, Pending, Task, TaskFields, TaskGone,
};

use crate::not_sent::{NotSent, not_sent};

const LOCAL: Id = 1;
const GRAPH: Id = 2;
const IMAP: Id = 3;
/// A calendar of this phone, one of the Microsoft account's, and a copy of one on the web.
const HERE: Id = 901;
const THERE: Id = 902;
const WEB: Id = 903;

fn mailbox() -> Mailbox {
    let mut mb = Mailbox::with_local_account_from("", "", 1_000);
    for kind in [AccountKind::Microsoft, AccountKind::Imap] {
        mb.add_account(Account { kind, email: "owner@example.org".into(), ..Default::default() });
    }
    // (Numbers the cases can name.)
    for (account, id) in mb.accounts.iter_mut().zip([LOCAL, GRAPH, IMAP]) {
        mb.folders.iter_mut().filter(|f| f.account == account.id).for_each(|f| f.account = id);
        account.id = id;
    }
    mb.calendars = vec![
        Calendar { id: HERE, name: "Imported".into(), ..Default::default() },
        Calendar { id: THERE, name: "Work".into(), origin: there("cal"), ..Default::default() },
        Calendar { id: WEB, name: "Holidays".into(), subscription: Some(Subscription::default()), ..Default::default() },
    ];
    mb.contact_folders = vec![ContactFolder { id: 800, account: GRAPH, ..Default::default() }];
    mb
}

fn there(id: &str) -> Origin {
    Origin { account: GRAPH, id: id.into(), ..Default::default() }
}

fn mail(mb: &mut Mailbox, account: Id, kind: FolderKind, m: Message) -> Id {
    let folder = mb.folder_of_kind(account, kind).unwrap();
    mb.add_message(Message { account, folder, ..m }).unwrap()
}

fn event(mb: &mut Mailbox, calendar: Id, origin: Origin) {
    mb.events.insert(500, Arc::new(Event { id: 500, calendar, origin, ..Default::default() }));
}

fn contact(mb: &mut Mailbox, folder: Id, origin: Origin) {
    mb.contacts.insert(600, Arc::new(Contact { id: 600, folder, origin, ..Default::default() }));
}

fn task(mb: &mut Mailbox, t: Task) {
    mb.tasks.insert(700, Arc::new(Task { id: 700, title: "Seeds".into(), ..t }));
}

#[test]
fn all_that_no_server_has_is_in_one_count() {
    type Make = fn(&mut Mailbox);
    let cases: [(&str, (u32, u32, u32), Make); 25] = [
        ("nothing", (0, 0, 0), |_| ()),
        ("a message to be sent", (1, 0, 0), |mb| _ = mail(mb, GRAPH, FolderKind::Outbox, Message::default())),
        ("one an account with no server holds", (1, 0, 0), |mb| _ = mail(mb, LOCAL, FolderKind::Outbox, Message::default())),
        ("one brought in here", (0, 0, 1), |mb| _ = mail(mb, LOCAL, FolderKind::Inbox, Message::default())),
        ("one of a server", (0, 0, 0), |mb| {
            let server = Some(ServerMessage { id: "m".into(), ..Default::default() });
            mail(mb, GRAPH, FolderKind::Inbox, Message { server, ..Default::default() });
        }),
        ("one of an IMAP server", (0, 0, 0), |mb| _ = mail(mb, IMAP, FolderKind::Inbox, Message { uid: 7, ..Default::default() })),
        ("a draft an IMAP server hasn't", (0, 0, 1), |mb| _ = mail(mb, IMAP, FolderKind::Drafts, Message { draft: true, ..Default::default() })),
        ("one on its way to another IMAP mailbox", (0, 1, 0), |mb| {
            let inbox = mb.folder_of_kind(IMAP, FolderKind::Inbox).unwrap();
            let folder = mb.folders.iter_mut().find(|f| f.id == inbox).unwrap();
            (folder.remote, folder.uid_validity) = ("INBOX".into(), 1);
            let message = mail(mb, IMAP, FolderKind::Deleted, Message::default());
            let to = mb.folder_of_kind(IMAP, FolderKind::Deleted).unwrap();
            mb.pending.push(Pending::Move { account: IMAP, message, from: "INBOX".into(), uid: 7, synced: None, to });
        }),
        ("an event brought in here", (0, 0, 1), |mb| event(mb, HERE, Origin::default())),
        ("an event of a server", (0, 0, 0), |mb| event(mb, THERE, there("e"))),
        ("an event of the web", (0, 0, 0), |mb| event(mb, WEB, Origin::default())),
        ("an event changed or made", (0, 1, 0), |mb| {
            event(mb, THERE, Origin { account: GRAPH, ..Default::default() });
            mb.event_changes.push(EventChange { account: GRAPH, event: 500, ..Default::default() });
        }),
        ("an event its server was never told of", (0, 0, 1), |mb| event(mb, THERE, Origin { account: GRAPH, ..Default::default() })),
        ("a contact of this phone", (0, 0, 1), |mb| contact(mb, 0, Origin::default())),
        ("a contact of a server", (0, 0, 0), |mb| contact(mb, 800, there("c"))),
        ("a contact changed or made", (0, 1, 0), |mb| {
            contact(mb, 800, Origin::default());
            mb.contact_changes.push(ContactChange { account: GRAPH, contact: 600, folder: 800, ..Default::default() });
        }),
        ("a contact whose account is gone", (0, 0, 1), |mb| contact(mb, 801, there("c"))),
        ("a to-do of this phone", (0, 0, 1), |mb| task(mb, Task::default())),
        ("a to-do kept here", (0, 0, 1), |mb| task(mb, Task { local_only: true, kept_here: true, ..Default::default() })),
        ("a to-do to be made", (0, 1, 0), |mb| task(mb, Task { origin: Origin { account: GRAPH, ..Default::default() }, ..Default::default() })),
        ("a to-do changed", (0, 1, 0), |mb| {
            task(mb, Task { origin: there("t"), synced: Some(TaskFields { title: "Seed".into(), ..Default::default() }), ..Default::default() });
        }),
        ("a to-do as its server has it", (0, 0, 0), |mb| {
            task(mb, Task { origin: there("t"), synced: Some(TaskFields { title: "Seeds".into(), ..Default::default() }), ..Default::default() });
        }),
        ("a to-do deleted", (0, 1, 0), |mb| mb.task_gone.push(TaskGone { account: GRAPH, ..Default::default() })),
        ("a note", (0, 0, 1), |mb| _ = mb.notes.insert(1, Arc::new(Note::default()))),
        ("a journal entry", (0, 0, 1), |mb| _ = mb.journal.insert(1, Arc::new(JournalEntry::default()))),
    ];
    let mut wrong = Vec::new();
    for (what, (messages, changes, only_here), make) in cases {
        let mut mb = mailbox();
        make(&mut mb);
        let (found, right) = (not_sent(&Session::new(mb)), NotSent { messages, changes, only_here });
        if found != right {
            wrong.push((what, found));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

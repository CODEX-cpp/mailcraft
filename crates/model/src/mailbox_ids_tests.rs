// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Every item has a number of its own: none replaces another, whatever number it says it has and wherever
//! the counter is.

use std::sync::Arc;

use super::super::{Account, FolderKind, Mailbox, Queued};
use super::{MAX_ID, ROOM};
use crate::remote::{EventChange, EventChangeKind};
use crate::{CameFrom, Contact, Event, Id, Message, Task};

fn mailbox() -> (Mailbox, Id) {
    let mb = Mailbox::with_local_account("Ada", "ada@example.org");
    let inbox = mb.folder_of_kind(mb.accounts[0].id, FolderKind::Inbox).unwrap();
    (mb, inbox)
}

fn mail(subject: &str, id: Id, folder: Id) -> Message {
    Message { id, folder, subject: subject.into(), ..Default::default() }
}

/// An item that says it has a number nobody was given here, or one that is taken, takes another; one put
/// back has the number it had.
#[test]
fn an_item_is_added_under_a_number_given_here_or_a_new_one() {
    let (mut mb, inbox) = mailbox();
    let first = mb.add_message(mail("first", 0, inbox)).unwrap();
    for id in [first, inbox, MAX_ID - 1, MAX_ID, MAX_ID + 1, Id::MAX, mb.next_id, 0] {
        let before = mb.next_id;
        let given = mb.add_message(mail("m", id, inbox)).unwrap();
        let (c, t) = (mb.add_contact(Contact { id, ..Default::default() }), mb.add_task(Task { id, ..Default::default() }));
        let e = mb.add_event(Event { id, ..Default::default() }).unwrap();
        assert_eq!([given, c, t, e], [before, before + 1, before + 2, before + 3], "{id}");
    }
    assert_eq!(mb.message(first).unwrap().subject, "first");
    // (Nor does a counter that is behind give one that is taken.)
    let (next, n) = (mb.next_id, mb.messages.len());
    mb.next_id = first;
    assert!(mb.add_message(mail("m", 0, inbox)).unwrap() > first && mb.messages.len() == n + 1);
    mb.next_id = next + 1;
    mb.messages.remove(&first);
    assert_eq!(mb.add_message(mail("back", first, inbox)).unwrap(), first);
}

/// At the end of the numbers what can be refused is, and leaves the mailbox as it was; nothing else takes
/// the place of an item either. Opened again, it has room.
#[test]
fn at_the_end_of_the_numbers_nothing_is_replaced() {
    let (mut mb, inbox) = mailbox();
    let gone = mb.add_message(mail("gone", 0, inbox)).unwrap();
    mb.messages.remove(&gone);
    mb.next_id = MAX_ID;
    let last = mb.add_message(mail("last", 0, inbox)).unwrap();
    assert_eq!(last, MAX_ID);
    let was = mb.clone();
    for id in [0, last, MAX_ID + 1, Id::MAX] {
        assert!(mb.add_message(mail("more", id, inbox)).is_err());
        assert!(mb.add_event(Event { id, calendar: 77, ..Default::default() }).is_err());
        assert!(mb.add_folder(mb.accounts[0].id, None, "More").is_err());
        assert!(mb == was, "{id}");
    }
    let mut given: Vec<Id> = (0..3).map(|_| mb.add_contact(Contact::default())).collect();
    given.extend((0..3).map(|_| mb.add_task(Task::default())));
    given.extend([mb.add_account(Account { email: "bo@example.org".into(), ..Default::default() }), mb.alloc_id()]);
    let n = given.len();
    given.sort_unstable();
    given.dedup();
    assert!(given.len() == n && given.iter().all(|id| *id != 0 && *id < MAX_ID && *id != inbox), "{given:?}");
    assert!(mb.folders.iter().map(|f| f.id).collect::<std::collections::HashSet<_>>().len() == mb.folders.len());
    mb.repair();
    for n in 0..5 {
        mb.add_message(mail(&format!("after {n}"), 0, inbox)).unwrap();
    }
    assert_eq!(mb.messages.values().filter(|m| m.subject.starts_with("after")).count(), 5);
    assert!(mb.messages.values().any(|m| m.subject == "last"));
}

/// Where there is no room after the highest item, those above where the counter goes on take new numbers,
/// with what waits for them; what came with a file and what was made since are still told apart; and that
/// is done once.
#[test]
fn a_mailbox_without_room_is_numbered_once_and_keeps_what_waits() {
    for top in [MAX_ID - ROOM, MAX_ID - 9, MAX_ID - 4] {
        let (mut mb, inbox) = mailbox();
        let account = mb.accounts[0].id;
        mb.next_id = top;
        let theirs = mb.add_message(mail("theirs", 0, inbox)).unwrap();
        let came = mb.add_event(Event { title: "theirs".into(), ..Default::default() }).unwrap();
        mb.mail_from_file = Some((mb.next_id, CameFrom::Elsewhere));
        (mb.from_file.before, mb.from_file.events) = (mb.next_id, [came].into());
        let mine = mb.add_message(mail("mine", 0, inbox)).unwrap();
        let event = mb.add_event(Event { title: "mine".into(), ..Default::default() }).unwrap();
        mb.add_task(Task { title: "task".into(), message: Some(mine), ..Default::default() });
        for event in [came, event] {
            mb.event_changes.push(EventChange { account, kind: EventChangeKind::Create, event, ..Default::default() });
        }
        for message in [theirs, mine] {
            let marker = format!("m-{message}");
            mb.queued.push(Queued::PlaceMessage { account, message, marker, copy: false, from: None, tries: 0, stored: false });
        }
        let check = |mb: &Mailbox, what: &str| {
            let message = |s: &str| mb.messages.values().find(|m| m.subject == s).unwrap();
            let event = |s: &str| mb.events.values().find(|e| e.title == s).unwrap().id;
            assert!(mb.mail_came(message("theirs")) && !mb.mail_came(message("mine")), "{what}");
            assert!(mb.came_with_file(event("theirs")) && !mb.came_with_file(event("mine")), "{what}");
            assert!(mb.messages.iter().all(|(id, m)| *id == m.id) && mb.events.iter().all(|(id, e)| *id == e.id), "{what}");
            assert!(mb.next_id > mb.mapped_ids().max().unwrap() && mb.next_id < MAX_ID - ROOM, "{what}: {}", mb.next_id);
            assert_eq!(mb.tasks.values().next().unwrap().message, Some(message("mine").id), "{what}");
            assert!(mb.from_file.events.contains(&event("theirs")) && !mb.from_file.events.contains(&event("mine")), "{what}");
        };
        let waits = |mb: &Mailbox| {
            (
                mb.event_changes.iter().map(|c| c.event).collect::<Vec<_>>(),
                mb.queued
                    .iter()
                    .filter_map(|q| match q {
                        Queued::PlaceMessage { message, .. } => Some(*message),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            )
        };
        // (Before the rest of `repair`, which drops what this account has no server for.)
        let mut numbered = mb.clone();
        numbered.repair();
        check(&numbered, &format!("{top}"));
        let (events, messages) = waits(&numbered);
        assert!(events.iter().all(|e| numbered.events.contains_key(e)) && messages.iter().all(|m| numbered.messages.contains_key(m)), "{top}");
        let once = numbered.clone();
        for _ in 0..3 {
            let id = numbered.add_message(mail("new", 0, inbox)).unwrap();
            numbered.messages.remove(&id);
            numbered.repair();
        }
        assert!(numbered.messages == once.messages && numbered.events == once.events, "{top}: once");
        check(&numbered, &format!("{top}, again"));
    }
}

/// A healthy mailbox goes on from where it was: the number of an item that is gone is never given again.
#[test]
fn a_mailbox_with_room_goes_on_from_where_it_was() {
    let (mut mb, inbox) = mailbox();
    for _ in 0..9 {
        let id = mb.add_message(mail("m", 0, inbox)).unwrap();
        mb.messages.remove(&id);
    }
    let next = mb.next_id;
    mb.repair();
    assert_eq!(mb.next_id, next);
    // (0 is no number: what has it gets one.)
    mb.messages.insert(0, Arc::new(mail("none", 0, inbox)));
    mb.contacts.insert(0, Arc::new(Contact::default()));
    mb.repair();
    assert!(mb.messages.contains_key(&next) && mb.contacts.contains_key(&(next + 1)) && mb.next_id == next + 2);
    let next = mb.next_id;
    mb.messages.insert(next + 5, Arc::new(mail("beyond", next + 5, inbox)));
    mb.repair();
    assert_eq!(mb.next_id, next + 6);
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The messages a search looks at ([`crate::list::messages_in_view`]) are those a walk over
//! every message finds in view ([`crate::list::in_view`]), in the order it meets them, for every
//! scope, from every folder, whether or not the session has the folders counted (#2594).

use mailcraft_model::Id;

use crate::*;

const NOW: i64 = 1_791_993_600;

/// What a walk over every message finds in view, in the order it meets them.
fn walked(s: &Session) -> Vec<Id> {
    let in_view = crate::list::in_view(s);
    s.mailbox.messages.values().filter(|m| in_view(m)).map(|m| m.id).collect()
}

fn looked_at(s: &Session) -> Vec<Id> {
    crate::list::messages_in_view(s).map(|m| m.id).collect()
}

#[test]
fn a_search_looks_at_what_a_walk_over_every_message_finds_in_view_in_its_order() {
    let mut s = Session::at(sample::mailbox(NOW, 0), NOW, 0);
    // A message in every folder, Deleted Items and Junk E-mail among them, so each scope leaves
    // out or takes in something of its own.
    let template = s.mailbox.messages.values().find(|m| !m.draft).map(|m| (**m).clone()).unwrap();
    let folders: Vec<Id> = s.mailbox.folders.iter().map(|f| f.id).collect();
    for (i, folder) in folders.iter().enumerate() {
        let mut m = template.clone();
        (m.id, m.folder, m.subject) = (0, *folder, format!("invoice {i}"));
        s.mailbox.add_message(m).unwrap();
    }
    s.view.search = "invoice".into();
    for counted in [false, true] {
        if counted {
            let _ = s.folder_counts();
        }
        for folder in &folders {
            s.view.folder = *folder;
            for scope in [Scope::Folder, Scope::Subfolders, Scope::Mailbox, Scope::Everywhere] {
                s.view.scope = scope;
                assert_eq!(s.fresh_counts().is_some(), counted);
                assert_eq!(looked_at(&s), walked(&s), "{scope:?} from folder {folder}, counted: {counted}");
            }
        }
    }
}

/// The list of a folder is the same of mail put away in memory, and one arranged by date or
/// importance leaves it put away: it is worked out again at each change (#2883).
#[test]
fn a_list_is_the_same_of_mail_put_away_and_leaves_it_so() {
    use crate::{Filter, SortBy};
    use mailcraft_model::{FlagStatus, FolderKind, Importance, Mailbox, Message};
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@lumen-works.example");
    let (account, inbox) = (mb.accounts[0].id, mb.inbox().unwrap());
    let sent = mb.folder_of_kind(account, FolderKind::Sent).unwrap();
    for i in 0..4_000i64 {
        let m = Message {
            account,
            folder: if i % 7 == 0 { sent } else { inbox },
            subject: format!("Topic {}", i % 900),
            received: if i % 13 == 0 { 0 } else { 1_791_000_000 - i * 5_000 },
            date: 1_791_000_000 - i * 5_000,
            read: i % 3 != 0,
            flag: [FlagStatus::None, FlagStatus::Flagged, FlagStatus::Complete][(i % 5).min(2) as usize],
            importance: [Importance::Normal, Importance::High, Importance::Low][(i % 11).min(2) as usize],
            pinned: i % 500 == 0,
            unfetched: i % 2 == 0,
            ..Message::default()
        };
        mb.add_message(m).unwrap();
    }
    let mut s = Session::at(mb, 1_791_993_600, 0);
    s.view.folder = inbox;
    for sort in [SortBy::Date, SortBy::Importance, SortBy::Size, SortBy::From] {
        for filter in [Filter::All, Filter::Unread, Filter::Flagged, Filter::Attachments, Filter::ToMe] {
            for conversations in [true, false] {
                (s.view.sort, s.view.filter, s.view.conversations) = (sort, filter, conversations);
                let whole = crate::list::rows(&s);
                // (The conversations are read once and kept.)
                s.look_at_mail();
                s.look_at_mail();
                while s.put_mail_away(usize::MAX) {}
                let open = |s: &Session| s.mailbox.messages.chunks().values().filter(|c| !c.is_away()).count();
                assert_eq!(open(&s), 0);
                let rows = crate::list::rows(&s);
                let light = matches!(sort, SortBy::Date | SortBy::Importance) && matches!(filter, Filter::All | Filter::Unread | Filter::Flagged);
                assert!(!light || open(&s) == 0, "{sort:?} {filter:?} {conversations}: {} opened", open(&s));
                assert_eq!(rows, whole, "{sort:?} {filter:?} {conversations}");
            }
        }
    }
}

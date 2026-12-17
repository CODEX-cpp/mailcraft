// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! All Accounts (#625): every account's Inbox (Drafts, Sent Items, Deleted Items, Archive) in one
//! list. A view over the accounts' own folders: no message is copied, and what is done to one
//! (read, flag, move, delete, reply) is done to it in its own account, so each account's
//! synchronisation is what it would be had the owner opened that account's folder.

use mailcraft_model::{FolderKind, Id, Mailbox};

use crate::Session;

/// The kinds of folder All Accounts offers, in the order the folder pane lists them.
pub const KINDS: [FolderKind; 5] = [FolderKind::Inbox, FolderKind::Drafts, FolderKind::Sent, FolderKind::Deleted, FolderKind::Archive];

/// The folders of `kind` the list shows: each account's top-level one, shared mailboxes' too, in
/// the folder pane's order.
pub fn folders(mb: &Mailbox, kind: FolderKind) -> Vec<Id> {
    mb.accounts_in_order().into_iter().filter_map(|a| mb.folder_of_kind(a.id, kind)).collect()
}

/// Whether the folder pane offers All Accounts: two mailboxes at least (accounts, or an account
/// and a shared mailbox).
pub fn offered(mb: &Mailbox) -> bool {
    mb.accounts.len() >= 2
}

/// The kind of folder the list shows of every account, when it shows one: while the folder in
/// view is a top-level folder of that kind (anything that puts another folder in view leaves it).
pub fn of(s: &Session) -> Option<FolderKind> {
    let kind = s.view.unified?;
    s.mailbox.folder(s.view.folder).is_some_and(|f| f.kind == kind && f.parent.is_none()).then_some(kind)
}

/// The folders the list in view shows instead of the folder in view, while it shows every
/// account's ([`of`]).
pub fn in_view(s: &Session) -> Option<Vec<Id>> {
    of(s).map(|kind| folders(&s.mailbox, kind))
}

/// The folder that stands in view for every account's of `kind` ([`of`]): the default account's,
/// else the first that has one.
pub fn anchor(mb: &Mailbox, kind: FolderKind) -> Option<Id> {
    mb.default_account().and_then(|a| mb.folder_of_kind(a.id, kind)).or_else(|| folders(mb, kind).first().copied())
}

/// The rows of All Accounts the owner put among the Favorites (#2904), in the order they were put
/// there: while All Accounts is offered, each kind once, and only one that an account has a folder
/// of. With a single mailbox none shows, as All Accounts doesn't; they are kept, and come back with
/// a second.
pub fn favorites(mb: &Mailbox) -> Vec<FolderKind> {
    if !offered(mb) {
        return Vec::new();
    }
    let mut out: Vec<FolderKind> = Vec::new();
    for kind in &mb.all_accounts_favorites {
        if KINDS.contains(kind) && !out.contains(kind) && !folders(mb, *kind).is_empty() {
            out.push(*kind);
        }
    }
    out
}

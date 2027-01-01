// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message the owner sent to themselves is in the mailbox twice: as it was sent, in Sent Items,
//! and as it arrived. A conversation has it once.

use std::collections::{HashMap, HashSet};

use crate::{Id, Message};

/// Of the messages `of` one conversation, those to leave out so that each one the owner sent to
/// themselves is there once. Of the two copies the one that is `kept` stays, else the one that
/// arrived; where both are, both do. `sent` is every Sent Items ([`crate::Mailbox::sent_folders`]).
///
/// They are two copies of one message by their Message-ID and who it is from; one in Sent Items and
/// one that isn't: any others that say the same id are as they come.
pub fn second_copies(sent: &HashSet<Id>, of: &[&Message], kept: impl Fn(&Message) -> bool) -> HashSet<Id> {
    let key = |m: &Message| (m.message_id.clone(), m.account, m.from.email.to_ascii_lowercase());
    let sent: HashMap<_, &Message> =
        of.iter().filter(|m| !m.message_id.is_empty() && !m.draft && sent.contains(&m.folder)).map(|m| (key(m), *m)).collect();
    let mut out = HashSet::new();
    if sent.is_empty() {
        return out;
    }
    for arrived in of.iter().filter(|m| !m.draft) {
        let Some(went) = sent.get(&key(arrived)) else { continue };
        if went.folder == arrived.folder {
            continue;
        }
        if !kept(went) {
            out.insert(went.id);
        } else if !kept(arrived) {
            out.insert(arrived.id);
        }
    }
    out
}

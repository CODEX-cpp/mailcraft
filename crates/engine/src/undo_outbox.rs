// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Undo of what was done with a message that is in an Outbox by now, when something came of its send
//! since: what the step changed of it goes back, and what the sending made of it stays (#3632).

use mailcraft_model::{Message, sync::same_category};

/// `m`, as it is now, gets what `changed` of it from `before`; of the categories, which its server
/// changes too, only what the step did with them (it left `given`).
pub(crate) fn put_back(m: &mut Message, before: &Message, given: Option<&[String]>, changed: u128) {
    let now = m.categories.clone();
    put_fields(m, before, changed);
    if let Some(given) = given {
        m.categories = now;
        categories_back(&mut m.categories, &before.categories, given);
    }
}

/// Categories as a list that others add to too (R3 spec S17): what the change added (from `before` to
/// `after`) is taken off and what it took off is put back; one added in Outlook meanwhile stays.
pub(crate) fn categories_back(categories: &mut Vec<String>, before: &[String], after: &[String]) {
    if before == after {
        return;
    }
    let has = |list: &[String], name: &String| list.iter().any(|c| same_category(c, name));
    categories.retain(|c| has(before, c) || !has(after, c));
    for c in before.iter().filter(|c| !has(after, c)) {
        if !has(categories, c) {
            categories.push(c.clone());
        }
    }
    // One the change only wrote another way (`Work`, `WORK`) is written as it was.
    for name in before.iter().filter(|name| has(after, name) && !after.contains(name)) {
        if let Some(c) = categories.iter_mut().find(|c| after.contains(c) && same_category(c, name)) {
            c.clone_from(name);
        }
    }
}

/// Every field of [`Message`] is in one of these lists. One that isn't doesn't compile, so that a
/// new field is decided on too:
/// - `sending`: what became of it, where its server has it, and what was decided at Send. Never a
///   step's to put back.
/// - `marks`: what the owner notes on it, which nobody it goes to sees.
/// - `content`: what goes out, and what stands for it here.
/// - `body`: content that goes back as one: the text, where it is kept and what the sender hid (#688).
macro_rules! fields {
    (sending: $($s:ident)*; marks: $($m:ident)*; content: $($c:ident)*; body: $($b:ident)*;) => {
        // (A bit for each field that is noted, and one for the body.)
        const _: () = assert!([$(stringify!($m),)* $(stringify!($c),)*].len() < 128);

        /// What differs, a bit for each field, but for those of the sending.
        pub(crate) fn changed(before: &Message, after: &Message) -> u128 {
            let Message { $($s: _,)* $($m: _,)* $($c: _,)* $($b: _,)* } = before;
            let (mut changed, mut bit) = (0u128, 1u128);
            $(if before.$m != after.$m { changed |= bit; } bit = bit.wrapping_shl(1);)*
            $(if before.$c != after.$c { changed |= bit; } bit = bit.wrapping_shl(1);)*
            if $(before.$b != after.$b)||* { changed |= bit; }
            changed
        }

        /// `m`, as it is now, gets what `changed` of it from `before`. (While it is being sent, only
        /// the marks: what goes out is with the run already, and it is kept here as what was sent.)
        fn put_fields(m: &mut Message, before: &Message, changed: u128) {
            let mut bit = 1u128;
            $(if changed & bit != 0 { m.$m.clone_from(&before.$m); } bit = bit.wrapping_shl(1);)*
            if m.sending {
                return;
            }
            $(if changed & bit != 0 { m.$c.clone_from(&before.$c); } bit = bit.wrapping_shl(1);)*
            if changed & bit != 0 { $(m.$b.clone_from(&before.$b);)* }
        }
    };
}

fields! {
    sending:
        id account folder draft message_id sent_id uid synced keywords server server_draft server_attachments
        gmail_category gmail_synced gmail_refusals gmail_id gmail_labels
        moving_out returned placed vanished rules_waiting rule_alert
        held held_unsent sending sealed blind_copies blind_sent
        sign_with encrypt_with unsigned_at_send
        sent_signed sent_here sent_clear sent_kept sent_kept_by sent_moved_from;
    marks:
        read flag flag_due follow_up categories answered forwarded pinned snooze warnings_dismissed;
    content:
        in_reply_to references from reply_to to cc bcc subject date received send_at
        attachments attachments_on_server attachments_changed_here
        importance read_receipt delivery_receipt reaction draft_plain agent_started always_cc
        headers header_block read_header read_header_cut fresh_stamps hops_kept results_ends_kept results_asides_kept
        headers_cut parts_cut categories_cut parts_sealed sealed_listing
        not_downloaded unfetched refetch refetched incomplete stale
        sign signature encrypt local_only sealed_draft answers
        original parts_removed original_wanted original_asked original_tries original_refused original_retry
        original_no_room original_placed;
    body:
        body kept hidden_text;
}

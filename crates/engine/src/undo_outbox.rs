// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Undo of what was done with a message that waits in an Outbox, when something came of its send
//! since: what the step changed of it goes back, and what the sending made of it stays (#3632).

use mailcraft_model::Message;

/// Every field of [`Message`] is in one of these lists. One that isn't doesn't compile, so that a
/// new field is decided on too:
/// - `sending`: what became of it, and where its server has it. Never a step's to put back.
/// - `marks`: what the owner notes on it, which nobody it goes to sees.
/// - `content`: what goes out, and what stands for it here.
macro_rules! fields {
    (sending: $($s:ident)*; marks: $($m:ident)*; content: $($c:ident)*;) => {
        /// The fields that differ, but for those of the sending.
        pub(crate) fn changed(before: &Message, after: &Message) -> Vec<&'static str> {
            let Message { $($s: _,)* $($m: _,)* $($c: _,)* } = before;
            let mut changed = Vec::new();
            $(if before.$m != after.$m { changed.push(stringify!($m)); })*
            $(if before.$c != after.$c { changed.push(stringify!($c)); })*
            changed
        }

        /// `m`, as it is now, gets its fields `changed` from `before`. (While it is being sent, only the
        /// marks: what goes out is with the run already, and it is kept here as what was sent.)
        pub(crate) fn put_back(m: &mut Message, before: &Message, changed: &[&str]) {
            $(if changed.contains(&stringify!($m)) { m.$m.clone_from(&before.$m); })*
            if m.sending {
                return;
            }
            $(if changed.contains(&stringify!($c)) { m.$c.clone_from(&before.$c); })*
            // (The body goes back as one with where it is kept and what the sender hid, #688.)
            if ["body", "kept", "hidden_text"].iter().any(|part| changed.contains(part)) {
                m.body.clone_from(&before.body);
                m.kept.clone_from(&before.kept);
                m.hidden_text.clone_from(&before.hidden_text);
            }
        }
    };
}

fields! {
    sending:
        id account folder draft message_id sent_id uid synced keywords server server_draft server_attachments
        gmail_category gmail_synced gmail_refusals gmail_id gmail_labels
        moving_out returned placed vanished rules_waiting rule_alert
        held held_unsent sending sealed blind_copies blind_sent
        sent_signed sent_here sent_clear sent_kept sent_kept_by sent_moved_from;
    marks:
        read flag flag_due follow_up categories answered forwarded pinned snooze warnings_dismissed;
    content:
        in_reply_to references from reply_to to cc bcc subject date received send_at
        body kept hidden_text attachments attachments_on_server attachments_changed_here
        importance read_receipt delivery_receipt reaction draft_plain agent_started always_cc
        headers header_block read_header read_header_cut fresh_stamps hops_kept results_ends_kept results_asides_kept
        headers_cut parts_cut categories_cut parts_sealed sealed_listing
        not_downloaded unfetched refetch refetched incomplete stale
        sign sign_with unsigned_at_send signature encrypt encrypt_with local_only sealed_draft answers
        original parts_removed original_wanted original_asked original_tries original_refused original_retry
        original_no_room original_placed;
}

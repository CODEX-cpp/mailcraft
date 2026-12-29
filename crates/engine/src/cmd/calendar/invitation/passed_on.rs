// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An invitation somebody passed on, in an account whose server keeps its calendar (#3465).
//!
//! The server puts a meeting on the calendar when the organizer invites the owner. One that a
//! colleague passes on as a file it leaves alone, and an answer that waits for the server waits
//! for ever. Such an invitation, and no other, is answered as in an account whose calendar is kept
//! here: by mail to the organizer, with the meeting in a calendar on this computer. Only when the
//! message isn't from the organizer, and only once the server was asked about the day of the
//! meeting since the message came and hasn't got it ([`by_mail`]). When the server shows the
//! meeting after all, the copy on this computer goes ([`merge_copies`]), so that it isn't there
//! twice.

use std::sync::Arc;

use mailcraft_model::remote::EventsDownload;
use mailcraft_model::{Event, Id, Response};
use mailcraft_time::Timestamp;

use super::{Invitation, answered_there, in_own_calendar, is_mine, matches_uid, remote, same_organizer};
use crate::Session;

/// Most stretches of a calendar remembered as read.
const MAX_STRETCHES: usize = 16;

/// The stretches of an account's main calendar its server was asked for, and when.
#[derive(Default)]
pub(crate) struct DaysRead {
    /// The version of the mailbox they were read into ([`Session::openings`],
    /// [`Session::restored`]): an undo may have taken out what a read brought.
    version: (u64, u64),
    email: String,
    /// From, up to (not with), and when.
    stretches: Vec<(Timestamp, Timestamp, Timestamp)>,
}

fn version(s: &Session) -> (u64, u64) {
    (s.openings(), s.restored())
}

/// Note that the server's answer about a stretch of a calendar was taken in. Only of an account's
/// main calendar, where a server puts the meetings the owner is invited to, and only an answer
/// that says all there is in it.
pub(crate) fn note_read(s: &mut Session, download: &EventsDownload) {
    if !download.calendar.trim().is_empty() || download.free_busy || !(download.complete || download.unchanged) {
        return;
    }
    let Some(email) = s.mailbox.account(download.account).map(|a| a.email.trim().to_lowercase()) else { return };
    let (at, now) = (version(s), s.now());
    let read = s.calendar_days_read.entry(download.account).or_default();
    if read.version != at || read.email != email {
        *read = DaysRead { version: at, email, stretches: Vec::new() };
    }
    read.stretches.retain(|(from, to, _)| !(download.from <= *from && *to <= download.to));
    if read.stretches.len() >= MAX_STRETCHES {
        read.stretches.remove(0);
    }
    read.stretches.push((download.from, download.to, now));
    s.calendar_reads = s.calendar_reads.wrapping_add(1);
}

/// Whether the server of `account` was asked about the moment `at` since `came`. (Not for a message
/// that doesn't say when it came.)
fn read_since(s: &Session, account: Id, at: Timestamp, came: Timestamp) -> bool {
    let (Some(read), Some(owner)) = (s.calendar_days_read.get(&account), s.mailbox.account(account)) else { return false };
    came > 0
        && read.version == version(s)
        && owner.email.trim().to_lowercase() == read.email
        && read.stretches.iter().any(|(from, to, when)| *from <= at && at < *to && *when >= came)
}

/// Whether an invitation to an account whose server keeps its calendar is answered by mail all the
/// same: it names somebody else to answer, came from another address than that, and the server was
/// asked since and hasn't got the meeting (the caller has looked). One occurrence of a series isn't: the
/// series may be on the server under another day than the one that was asked about.
pub(super) fn by_mail(s: &Session, invitation: &Invitation) -> bool {
    let event = &invitation.event;
    let Some(organizer) = event.organizer.as_ref().filter(|who| who.is_valid() && !is_mine(s, who)) else { return false };
    let Some(message) = s.mailbox.message(invitation.message) else { return false };
    let from = message.from.email.trim();
    let starts = mailcraft_model::zoned::instant_at(event.start, &remote::offset_of(s));
    invitation.method == "REQUEST"
        && invitation.instance.is_none()
        && !from.is_empty()
        && !from.eq_ignore_ascii_case(organizer.email.trim())
        && read_since(s, invitation.account, starts, message.received)
}

/// Take away the copies on this computer of meetings the server of `account` shows by now: those
/// answered here by mail ([`by_mail`]) before it did. A copy is known by the `UID` (as Exchange
/// may write it, [`matches_uid`]), the organizer, and the answer the account's owner gave in it. The
/// server's says when the meeting is; nothing is sent, and the answer stays noted on the
/// invitation. Returns how many went.
pub(crate) fn merge_copies(s: &mut Session, account: Id) -> usize {
    let Some(me) = s.mailbox.account(account).map(|a| a.email.trim().to_owned()).filter(|me| !me.is_empty()) else { return 0 };
    let answered_here = |event: &&Event| {
        event.origin.is_local()
            && !event.uid.trim().is_empty()
            && event.organizer.as_ref().is_some_and(|who| who.is_valid() && !is_mine(s, who))
            && event.attendees.iter().any(|who| who.response != Response::None && who.address.email.trim().eq_ignore_ascii_case(&me))
            && !s.mailbox.calendar(event.calendar).is_some_and(|c| c.is_subscribed())
    };
    let copies: Vec<&Event> = s.mailbox.events.values().map(Arc::as_ref).filter(answered_here).collect();
    if copies.is_empty() {
        return 0;
    }
    let shown: Vec<&Event> = s
        .mailbox
        .events
        .values()
        .map(Arc::as_ref)
        .filter(|event| event.origin.account == account && event.origin.guest && answered_there(s, event) && in_own_calendar(s, event))
        .collect();
    let there = |copy: &&Event| shown.iter().any(|event| matches_uid(s, event, copy.uid.trim(), account) && same_organizer(event, copy));
    let gone: Vec<Id> = copies.into_iter().filter(there).map(|copy| copy.id).collect();
    for id in &gone {
        let _ = s.mailbox.remove_event(*id);
        if s.sel.event == Some(*id) {
            (s.sel.event, s.sel.event_day) = (None, None);
        }
    }
    if !gone.is_empty() {
        log::debug!("calendar: {} meetings answered by mail are on their server's calendar by now, and only there", gone.len());
        s.mailbox_changed();
    }
    gone.len()
}

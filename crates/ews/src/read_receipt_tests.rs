// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A sender's read-receipt request is never answered by an Exchange server for MailCraft
//! (GHSA-c82m-r6hw-f697): every `UpdateItem` that marks a message read and every `DeleteItem` of
//! messages tells the server not to (`SuppressReadReceipts="true"`, [MS-OXWSCORE]), asked in a
//! version whose schema has that attribute. A server older than Exchange 2013 has no such
//! attribute: the request goes without it, as it must to be taken at all.

use std::sync::atomic::AtomicBool;

use mailcraft_model::FlagStatus;
use mailcraft_model::sync::{EwsMailRequest, EwsMailResult, FlagUp, MessageChange, MessageOutcome};

use crate::changes::{DeleteItem, UpdateItem};
use crate::soap::{Version, envelope};
use crate::standin::{AUTHORIZATION, StandIn, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";
const SUPPRESS: &str = "SuppressReadReceipts=\"true\"";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn run(standin: &StandIn, messages: Vec<MessageChange>) -> EwsMailResult {
    let request = EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), inbox_pass: false, messages, ..Default::default() };
    let mut all = EwsMailResult::default();
    let cancel = AtomicBool::new(false);
    block_on(sync_mail(&client(), standin, &request, &cancel, &mut |_| true, &mut |piece| all.absorb(piece))).unwrap();
    all
}

fn read(id: &str, read: bool) -> MessageChange {
    MessageChange::Update { message: 1, id: id.to_owned(), read: Some(read), flag: None, categories: None, importance: None }
}

/// The bodies of the requests of `operation` the stand-in was sent.
fn bodies(standin: &StandIn, operation: &str) -> Vec<String> {
    standin.state().requests.iter().filter(|r| r.operation == operation).map(|r| r.body.clone()).collect()
}

// ---- the operations as they are written ----

#[test]
fn a_read_mark_tells_the_server_not_to_answer_a_receipt() {
    let mark = ItemUpdate { read: Some(true), ..ItemUpdate::default() };
    for op in [UpdateItem::marks("AAMkAD-example", mark.clone()), UpdateItem::marks("AAMkAD-example", mark).keyed("CQAAAB-example")] {
        let xml = op.element().write();
        assert!(xml.contains("<t:IsRead>true</t:IsRead>"), "{xml}");
        assert!(
            xml.starts_with(&format!("<m:UpdateItem MessageDisposition=\"SaveOnly\" ConflictResolution=\"AlwaysOverwrite\" {SUPPRESS}>")),
            "{xml}"
        );
        // The whole request, at the version a client asks for unless told otherwise: raised to the
        // first whose schema has the attribute.
        let whole = envelope(Version::default(), &op.element());
        assert!(whole.contains("<t:RequestServerVersion Version=\"Exchange2013_SP1\"/>") && whole.contains(SUPPRESS), "{whole}");
    }
}

#[test]
fn every_delete_tells_the_server_not_to_answer_a_receipt() {
    for (mode, name) in [(DeleteMode::MoveToDeletedItems, "MoveToDeletedItems"), (DeleteMode::SoftDelete, "SoftDelete")] {
        for op in [DeleteItem::new("AAMkAD-example", mode), DeleteItem::many(&["AAMkAD-one", "AAMkAD-two"], mode)] {
            let xml = op.element().write();
            assert!(xml.starts_with(&format!("<m:DeleteItem DeleteType=\"{name}\" {SUPPRESS}>")), "{xml}");
            let whole = envelope(Version::default(), &op.element());
            assert!(whole.contains("Version=\"Exchange2013_SP1\"") && whole.contains(SUPPRESS), "{whole}");
        }
    }
}

#[test]
fn a_change_that_marks_nothing_read_is_asked_as_before() {
    // Marked unread, flagged, given an importance: no receipt is at stake, and the request is the
    // one it always was.
    let flag = FlagUp { status: FlagStatus::Flagged, ..Default::default() };
    for update in [
        ItemUpdate { read: Some(false), ..ItemUpdate::default() },
        ItemUpdate { flag: Some(flag), ..ItemUpdate::default() },
        ItemUpdate { importance: Some(mailcraft_model::Importance::High), ..ItemUpdate::default() },
    ] {
        let op = UpdateItem::marks("AAMkAD-example", update);
        let whole = envelope(Version::default(), &op.element());
        assert!(!whole.contains("SuppressReadReceipts") && whole.contains("Version=\"Exchange2013\""), "{whole}");
    }
}

#[test]
fn a_newer_version_is_kept_and_an_older_one_goes_without_the_attribute() {
    let op = UpdateItem::marks("AAMkAD-example", ItemUpdate { read: Some(true), ..ItemUpdate::default() }).element();
    for version in [Version::Exchange2013Sp1, Version::Exchange2015, Version::Exchange2016] {
        let whole = envelope(version, &op);
        assert!(whole.contains(&format!("Version=\"{}\"", version.as_str())) && whole.contains(SUPPRESS), "{whole}");
    }
    // Exchange 2007 and 2010's schema has no such attribute: a request naming it would be refused whole.
    for version in [Version::Exchange2007, Version::Exchange2010, Version::Exchange2010Sp2] {
        let whole = envelope(version, &op);
        assert!(whole.contains(&format!("Version=\"{}\"", version.as_str())) && !whole.contains("SuppressReadReceipts"), "{whole}");
        assert!(whole.contains("<t:IsRead>true</t:IsRead>"), "the mark itself still goes: {whole}");
    }
}

// ---- against the stand-in ----

#[test]
fn a_message_marked_read_is_read_on_the_server_and_its_receipt_is_not_answered() {
    let standin = StandIn::new();
    let id = standin.state().deliver("inbox", "Kickoff", false);
    let result = run(&standin, vec![read(&id, true)]);
    assert!(matches!(result.messages[0].outcome, MessageOutcome::Done { .. }), "{:?}", result.messages[0].outcome);
    let state = standin.state();
    assert!(state.item(&id).unwrap().read, "the owner's read mark still reaches the server");
    assert!(state.receipts_answered.is_empty(), "{:?}", state.receipts_answered);
    drop(state);
    let updates = bodies(&standin, "UpdateItem");
    assert_eq!(updates.len(), 1);
    assert!(updates[0].contains(SUPPRESS) && updates[0].contains("Version=\"Exchange2013_SP1\""), "{}", updates[0]);
    // Marked unread again: it goes as it always did.
    run(&standin, vec![read(&id, false)]);
    assert!(!standin.state().item(&id).unwrap().read);
    assert!(!bodies(&standin, "UpdateItem")[1].contains("SuppressReadReceipts"));
}

#[test]
fn a_message_deleted_unread_has_no_receipt_answered() {
    let standin = StandIn::new();
    let one = standin.state().deliver("inbox", "One", false);
    let two = standin.state().deliver("inbox", "Two", false);
    let three = standin.state().deliver("inbox", "Three", false);
    // One delete by itself, and two asked in one request.
    run(&standin, vec![MessageChange::Delete { id: one.clone() }]);
    run(&standin, vec![MessageChange::Delete { id: two.clone() }, MessageChange::Delete { id: three.clone() }]);
    let state = standin.state();
    assert!(state.item(&one).is_none() && state.item(&two).is_none() && state.item(&three).is_none());
    assert!(state.receipts_answered.is_empty(), "{:?}", state.receipts_answered);
    drop(state);
    let deletes = bodies(&standin, "DeleteItem");
    assert_eq!(deletes.len(), 2);
    assert!(deletes.iter().all(|body| body.contains(SUPPRESS)), "{deletes:?}");
}

#[test]
fn the_stand_in_answers_a_receipt_for_a_read_mark_that_does_not_suppress_it() {
    // (The stand-in itself: a mark asked without the attribute, as in Exchange 2010's version, is
    // one whose receipt Exchange would send, so a request that lost it would be seen.)
    let standin = StandIn::new();
    let id = standin.state().deliver("inbox", "Kickoff", false);
    let op = UpdateItem::marks(&id, ItemUpdate { read: Some(true), ..ItemUpdate::default() });
    let client = client().with_version(Version::Exchange2010Sp2);
    let reply = block_on(client.call(&standin, &op.element())).unwrap().unwrap();
    op.answer(&reply).unwrap();
    assert!(standin.state().item(&id).unwrap().read);
    assert_eq!(standin.state().receipts_answered, [id]);
}

#[test]
fn the_stand_in_refuses_the_attribute_in_a_version_whose_schema_lacks_it() {
    let standin = StandIn::new();
    let id = standin.state().deliver("inbox", "Kickoff", false);
    let op = DeleteItem::new(&id, DeleteMode::SoftDelete).element();
    let request = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"{}\" xmlns:m=\"{}\" xmlns:t=\"{}\"><s:Header><t:RequestServerVersion Version=\"Exchange2013\"/></s:Header><s:Body>{}</s:Body></s:Envelope>",
        crate::soap::SOAP,
        crate::soap::MESSAGES,
        crate::soap::TYPES,
        op.write()
    );
    let http = HttpRequest::soap(URL, &Secret::new(AUTHORIZATION), request).unwrap();
    block_on(standin.exchange(&http)).unwrap().unwrap();
    assert_eq!(standin.state().requests.last().unwrap().code, "ErrorSchemaValidation");
    assert!(standin.state().item(&id).is_some(), "nothing was deleted");
}

#[test]
fn on_exchange_2010_the_read_mark_and_the_delete_go_without_the_attribute() {
    let standin = StandIn::new();
    standin.state().exchange2010 = true;
    let marked = standin.state().deliver("inbox", "Kickoff", false);
    let deleted = standin.state().deliver("inbox", "Budget", false);
    let result = run(&standin, vec![read(&marked, true), MessageChange::Delete { id: deleted.clone() }]);
    for message in &result.messages {
        assert!(matches!(message.outcome, MessageOutcome::Done { .. }), "{:?}", message.outcome);
    }
    let state = standin.state();
    assert!(state.item(&marked).unwrap().read && state.item(&deleted).is_none());
    drop(state);
    for operation in ["UpdateItem", "DeleteItem"] {
        let sent = bodies(&standin, operation);
        assert!(!sent.is_empty() && sent.iter().all(|body| !body.contains("SuppressReadReceipts") && body.contains("Exchange2010_SP2")), "{sent:?}");
    }
}

#[test]
fn a_server_that_knows_no_exchange_2013_sp1_steps_down_and_the_delete_still_goes() {
    // The first request a client makes may be the delete: asked in Exchange 2013 SP1 (for the
    // attribute), refused for the version, and made once more in the fallback, without it.
    let standin = StandIn::new();
    standin.state().exchange2010 = true;
    let id = standin.state().deliver("inbox", "Budget", false);
    let client = client();
    let op = DeleteItem::new(&id, DeleteMode::SoftDelete);
    let reply = block_on(client.call(&standin, &op.element())).unwrap().unwrap();
    op.answer(&reply).unwrap();
    assert!(standin.state().item(&id).is_none());
    assert_eq!(standin.state().versions, ["Exchange2013_SP1", "Exchange2010_SP2"]);
    assert_eq!(client.version(), Version::FALLBACK);
}

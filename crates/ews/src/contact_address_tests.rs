// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An address added to an Exchange server contact that had one: what "It's them" does (#2959),
//! and what typing a second address in the contact does. The change names the addresses alone:
//! the one the contact had is written again under its key (`EmailAddress1`, read as "work"), the
//! new one, labelled "other", under `EmailAddress3`, and `EmailAddress2`, which no address takes,
//! is deleted (`DeleteItemField`), never written empty. The reference says an e-mail entry can't
//! be empty (`Entry (EmailAddress)`), and an on-premises Exchange server refused the change that
//! wrote one so: the contact was put back as the server had it, the new address gone with it, and
//! the next message from that address was warned of again.

use std::future::{Future, ready};
use std::sync::Mutex;

use mailcraft_model::Labeled;
use mailcraft_model::contact_sync::{ContactChangeKind, ContactField, ContactOp, ContactOutcome, ContactResult, ContactsUpload};
use mailcraft_model::remote::RemoteContact;

use super::rules_tests::ok;
use crate::directory_run::sync_directory;
use crate::http::{HttpExchange, HttpRequest, HttpResponse, TransportError};
use crate::standin::response;

/// What the server refuses a change with that writes an entry empty. (Which code a server gives
/// for it is not what this is about: any refusal puts the contact back.)
const REFUSED: &str = "ErrorPropertyUpdate";

/// A server that holds e-mail entries to the reference: an `UpdateItem` with an empty `Entry` is
/// refused, any other is made, under a new version. It writes the requests down.
#[derive(Default)]
struct Strict {
    asked: Mutex<Vec<String>>,
}

impl Strict {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// Whether `body` has an `Entry` element with nothing in it.
fn empty_entry(body: &str) -> bool {
    body.match_indices("<t:Entry").any(|(at, _)| {
        let rest = &body[at..];
        let Some(end) = rest.find('>') else { return false };
        rest[..end].ends_with('/') || rest[end + 1..].starts_with("</t:Entry>")
    })
}

impl HttpExchange for Strict {
    fn exchange(&self, request: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let answer = if !body.contains("<m:UpdateItem") {
            response("Nothing", "")
        } else if empty_entry(&body) {
            response(
                "UpdateItem",
                &format!(
                    r#"<m:UpdateItemResponseMessage ResponseClass="Error"><m:ResponseCode>{REFUSED}</m:ResponseCode></m:UpdateItemResponseMessage>"#
                ),
            )
        } else {
            ok("UpdateItem", r#"<t:Contact><t:ItemId Id="c-1" ChangeKey="k-2"/></t:Contact>"#)
        };
        self.asked.lock().unwrap().push(body);
        ready(Ok(HttpResponse::new(200, answer.into_bytes())))
    }
}

/// Send the change of contact `c-1` to `emails` up through `server`: its outcome.
fn push(server: &Strict, emails: Vec<Labeled>) -> ContactOutcome {
    let op = ContactOp {
        kind: ContactChangeKind::Change,
        contact: 8,
        remote: "c-1".into(),
        fields: [ContactField::Emails].into_iter().collect(),
        values: RemoteContact { change_key: "k-1".into(), display_name: "Grace Hopper".into(), emails, ..Default::default() },
        ..Default::default()
    };
    let client = crate::Client::new("http://127.0.0.1/EWS/Exchange.asmx", crate::Secret::new("test")).unwrap();
    let request = mailcraft_model::sync::EwsDirectoryRequest {
        account: 1,
        email: "ada@example.org".into(),
        contact_changes: Some(ContactsUpload { account: 1, email: "ada@example.org".into(), ops: vec![op] }),
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = crate::standin::block_on(sync_directory(&client, server, &request, &cancel, &mut |_| true)).unwrap();
    result.contacts_uploaded.unwrap().outcomes.into_iter().next().unwrap()
}

fn set(key: &str, address: &str) -> String {
    format!(
        r#"<t:SetItemField><t:IndexedFieldURI FieldURI="contacts:EmailAddress" FieldIndex="{key}"/><t:Contact><t:EmailAddresses><t:Entry Key="{key}">{address}</t:Entry></t:EmailAddresses></t:Contact></t:SetItemField>"#
    )
}

fn deleted(key: &str) -> String {
    format!(r#"<t:DeleteItemField><t:IndexedFieldURI FieldURI="contacts:EmailAddress" FieldIndex="{key}"/></t:DeleteItemField>"#)
}

/// The contact read with its work address alone, given a second one labelled "other": the server
/// takes the change, and the request says each key as the reference has it.
#[test]
fn an_address_added_to_a_contact_with_one_is_taken() {
    let server = Strict::default();
    let outcome = push(&server, vec![Labeled::new("work", "grace@work.example"), Labeled::new("other", "grace@elsewhere.example")]);
    assert_eq!((outcome.result, outcome.change_key.as_str()), (ContactResult::Done, "k-2"), "{outcome:?}");
    let asked = server.asked();
    let [update] = asked.as_slice() else { panic!("one request: {asked:?}") };
    assert!(update.contains(&set("EmailAddress1", "grace@work.example")), "{update}");
    assert!(update.contains(&set("EmailAddress3", "grace@elsewhere.example")), "{update}");
    assert!(update.contains(&deleted("EmailAddress2")), "{update}");
    assert!(!empty_entry(update), "no entry is written empty: {update}");
}

/// The same for each place the second address can take, and for a contact whose one address had
/// no label of its own: whichever keys are left over are deleted, never written empty.
#[test]
fn no_address_change_writes_an_entry_empty() {
    let lists = [
        vec![Labeled::new("work", "grace@work.example"), Labeled::new("home", "grace@home.example")],
        vec![Labeled::new("other", "grace@elsewhere.example")],
        vec![Labeled::new("", "grace@work.example"), Labeled::new("other", "grace@elsewhere.example")],
        vec![Labeled::new("home", "grace@home.example"), Labeled::new("other", "grace@elsewhere.example")],
        Vec::new(),
    ];
    for emails in lists {
        let server = Strict::default();
        let outcome = push(&server, emails.clone());
        assert_eq!(outcome.result, ContactResult::Done, "{emails:?}: {outcome:?}");
        // Each list changes the contact's addresses, so each sends its one change.
        let asked = server.asked();
        let [update] = asked.as_slice() else { panic!("{emails:?}: one request: {asked:?}") };
        assert!(!empty_entry(update), "{emails:?}: {update}");
    }
}

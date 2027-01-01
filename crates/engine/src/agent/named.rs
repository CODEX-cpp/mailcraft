// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a call names by a number only MailCraft knows, by what the owner knows it by: a question
//! about `{"id": 79}` says which calendar that is. A question with a sentence of its own says it
//! there; one that shows the call as it came has it said after ([`said`]).

use mailcraft_model::Id;
use serde_json::Value;

use super::bind::{self, Object};
use super::{account_said, calendar_text, event_titled, every_message_text, quoted, quoted_name, titled, writing};
use crate::{Session, p};

/// What the param `key` names, when it is one that names something by its number.
pub(super) fn by_key(s: &Session, key: &str, value: &Value) -> Option<String> {
    let id = p::whole(value).filter(|id| *id != 0)?;
    match key {
        "account" => s.mailbox.account(id).map(account_said),
        "calendar" => s.mailbox.calendar(id).map(|c| calendar_text(s, c)),
        "folder" | "parent" => folder(s, id).or_else(|| contact_folder(s, id)),
        "message" => s.mailbox.message(id).map(|m| titled(&m.subject)),
        _ => None,
    }
}

fn folder(s: &Session, id: Id) -> Option<String> {
    let f = s.mailbox.folder(id)?;
    let whose = s.mailbox.account(f.account).map(|a| format!(" of {}", account_said(a))).unwrap_or_default();
    Some(format!("{}{whose}", quoted(&s.mailbox.folder_path(id))))
}

fn contact_folder(s: &Session, id: Id) -> Option<String> {
    let f = s.mailbox.contact_folder(id)?;
    let whose = s.mailbox.account(f.account).map(|a| format!(" of {}", account_said(a))).unwrap_or_default();
    Some(format!("{}{whose}", quoted(&f.name)))
}

/// `; on the calendar “Team” …`: what a call shown as it came is about, and what else it names by
/// its number. What its numbers don't find is said to be nothing that is there.
pub(super) fn said(s: &Session, id: &str, params: &Value) -> String {
    let mut out: Vec<String> = object(s, id, params).into_iter().collect();
    for key in ["account", "calendar", "folder", "parent", "message"] {
        if let Some(named) = params.get(key).and_then(|v| by_key(s, key, v)) {
            out.push(format!("the {key} {named}"));
        }
    }
    if out.is_empty() { String::new() } else { format!(", on {}", out.join(", ")) }
}

/// What the command acts on, as it reads its params: what `id` or `ids` name, or the selection.
fn object(s: &Session, id: &str, params: &Value) -> Option<String> {
    let mb = &s.mailbox;
    let one = p::id(params, "id");
    let given = |key: &str| params.get(key).is_some_and(|v| !v.is_null());
    match bind::object(id)? {
        // (Said by its key.)
        Object::Messages if given("message") => None,
        Object::Messages => {
            let ids = crate::cmd::targets_now(s, params).unwrap_or_default();
            (!ids.is_empty()).then(|| every_message_text(s, &ids))
        }
        Object::Event if super::NEW_EVENT.contains(&id) => super::new_event_calendar(s, id, params).map(|c| format!("the {c}")),
        Object::Event => {
            let e = super::named_event(s, params)?;
            let day = if e.recurrence.is_some() { String::new() } else { format!(" on {}", e.start.date.iso()) };
            let into = mb.calendar(e.calendar).map(|c| format!(" in the {}", calendar_text(s, c))).unwrap_or_default();
            Some(format!("the event {}{day}{into}", event_titled(e)))
        }
        Object::Calendar => mb.calendar(one?).map(|c| format!("the {}", calendar_text(s, c))),
        Object::Contact => {
            let c = one.or(s.sel.contact).filter(|_| !given("ids"));
            let ids: Vec<Id> = super::taken(params).into_iter().chain(c).collect();
            let mut names: Vec<String> = Vec::new();
            for name in ids.iter().filter_map(|c| mb.contact(*c)).map(|c| quoted_name(&c.shown_name(80))) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            (!names.is_empty()).then(|| format!("the contact {}", names.join(", ")))
        }
        Object::Task => mb.task(one.or(s.sel.task)?).map(|t| format!("the task {}", titled(&t.title))),
        Object::Folder | Object::FolderContent => folder(s, one?).map(|f| format!("the folder {f}")),
        Object::Account => mb.account(one?).map(|a| format!("the account {}", account_said(a))),
        Object::Rule => mb.rules.iter().find(|r| Some(r.id) == one).map(|r| format!("the rule {}", quoted(&r.name))),
        Object::Compose => s.compose_named(params).map(|_| format!("the message {}", writing(s, params))),
        // (A signature is named by its name; the rest have no number.)
        Object::Signature | Object::Category | Object::Window | Object::Mailbox | Object::Undo | Object::Options => None,
    }
}

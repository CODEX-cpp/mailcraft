// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a window's command takes when an agent's call names nothing: the first account that signs
//! in with Microsoft, the meeting selected, the message being read. It is put in the call before the
//! owner is asked, so that the question names it and the yes is for it, whatever is first or
//! selected by then.

use mailcraft_engine::p;
use mailcraft_model::Id;
use serde_json::{Value, json};

use crate::MailApp;

/// `params` with what `id` would take by itself. One that is given stays as it is (one that can't be
/// read is refused by [`mailcraft_engine::agent::check`]).
pub(crate) fn named(app: &MailApp, id: &str, mut params: Value) -> Value {
    if params.is_null() {
        params = json!({});
    }
    // (`12.0` is 12 to the question: the window reads the same.)
    if id.starts_with("ui.")
        && let Some(fields) = params.as_object_mut()
    {
        for key in ["account", "event", "message"] {
            if let Some(n) = fields.get(key).and_then(p::whole) {
                fields.insert(key.into(), json!(n));
            }
        }
    }
    if let Some((key, taken)) = takes(app, id)
        && let Some(fields) = params.as_object_mut()
        && fields.get(key).is_none_or(Value::is_null)
    {
        fields.insert(key.into(), json!(taken));
    }
    params
}

/// The param that names it, and what the command takes without it, as the command finds it.
fn takes(app: &MailApp, id: &str) -> Option<(&'static str, Id)> {
    let s = &app.session;
    Some(match id {
        "ui.graphSwitch" | "ui.switchToGraph" => ("account", s.mailbox.accounts.iter().find(|a| a.on_imap_with_microsoft())?.id),
        "ui.connectMicrosoft" | "ui.checkCalendar" => ("account", *s.microsoft_calendar_accounts().first()?),
        "ui.connectFavorites" => ("account", app.favorites_account(&Value::Null).ok()?),
        // (None while Add Account is at its sign-in: the page is for that one, and the question says so.)
        "ui.adminConsent" | "ui.signInAgain" => ("account", app.approval_account()?),
        "ui.joinMeeting" => ("event", s.sel.event?),
        "ui.downloadPictures" | "ui.retryPictures" => ("message", s.reading()?),
        _ => return None,
    })
}

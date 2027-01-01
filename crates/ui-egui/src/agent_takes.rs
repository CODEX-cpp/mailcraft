// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a window's command takes when an agent's call names nothing: the first account that signs
//! in with Microsoft, the meeting selected, the message being read or its sender. It is put in the call before the
//! owner is asked, so that the question names it and the yes is for it, whatever is first or
//! selected by then.

use mailcraft_engine::p;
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
    let given = |key: &str| params.get(key).is_some_and(|v| !v.is_null());
    // (Whoever is trusted by name or by a message isn't the sender of the one being read.)
    if id == "ui.alwaysDownloadPictures" && ["sender", "domain", "message"].into_iter().any(given) {
        return params;
    }
    // (The window it closes, saves or sends, by what is in it; "all" says itself.)
    if matches!(id, "ui.eventWindow" | "ui.closeWindow")
        && let Some(fields) = params.as_object_mut()
    {
        fields.remove("title");
        if fields.get("all").and_then(Value::as_bool) != Some(true)
            && let Some(title) = crate::windows::window_title(app, id, &Value::Object(fields.clone()))
        {
            fields.insert("title".into(), json!(title));
        }
    }
    if let Some((key, taken)) = takes(app, id)
        && let Some(fields) = params.as_object_mut()
        && fields.get(key).is_none_or(Value::is_null)
    {
        fields.insert(key.into(), taken);
    }
    params
}

/// The param that names it, and what the command takes without it, as the command finds it.
fn takes(app: &MailApp, id: &str) -> Option<(&'static str, Value)> {
    let s = &app.session;
    let (key, taken) = match id {
        "ui.alwaysDownloadPictures" => return Some(("sender", json!(s.mailbox.message(s.reading()?)?.from.email))),
        "ui.graphSwitch" | "ui.switchToGraph" => ("account", s.mailbox.accounts.iter().find(|a| a.on_imap_with_microsoft())?.id),
        "ui.connectMicrosoft" | "ui.checkCalendar" => ("account", *s.microsoft_calendar_accounts().first()?),
        "ui.connectFavorites" => ("account", app.favorites_account(&Value::Null).ok()?),
        // (None while Add Account is at its sign-in: the page is for that one, and the question says so.)
        "ui.adminConsent" | "ui.signInAgain" => ("account", app.approval_account()?),
        "ui.joinMeeting" => ("event", s.sel.event?),
        "ui.downloadPictures" | "ui.retryPictures" => ("message", s.reading()?),
        _ => return None,
    };
    Some((key, json!(taken)))
}

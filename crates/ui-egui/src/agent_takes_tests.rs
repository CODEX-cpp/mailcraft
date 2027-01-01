// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A window's command that takes the first account, or what is selected, is asked about as such: the
//! question names it, and what an agent's call names is what the command gets.

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Verdict};
use mailcraft_model::{Id, OAuth, OAuthProvider};
use serde_json::{Value, json};

use crate::agent_takes::named;
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;

/// Two accounts that read over IMAP and sign in with Microsoft.
fn app() -> (MailApp, [Id; 2]) {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.session.driver.set_auto_sync(false);
    let mut add = |email: &str| {
        let params = json!({"email": email, "incoming": {"host": "outlook.office365.com"}});
        let id = a.execute("account.add", params).unwrap()["id"].as_u64().unwrap();
        a.session.mailbox.account_mut(id).unwrap().oauth = Some(OAuth { provider: OAuthProvider::Microsoft, ..Default::default() });
        id
    };
    let two = [add("first@example.org"), add("second@example.org")];
    (a, two)
}

fn question(a: &MailApp, id: &str, params: Value) -> String {
    match agent::check(&a.session, id, &named(a, id, params.clone()), &[]) {
        Verdict::Ask(_, what) => what,
        other => panic!("{id} {params}: {other:?}"),
    }
}

const ACCOUNTS: &[&str] =
    &["ui.graphSwitch", "ui.switchToGraph", "ui.connectMicrosoft", "ui.checkCalendar", "ui.connectFavorites", "ui.adminConsent", "ui.signInAgain"];

#[test]
fn a_command_that_takes_the_first_account_names_it() {
    let (a, [first, second]) = app();
    for id in ACCOUNTS {
        for params in [json!({}), Value::Null, json!({"account": null})] {
            assert_eq!(named(&a, id, params.clone())["account"], json!(first), "{id}");
            assert!(question(&a, id, params).contains("first@example.org"), "{id}");
        }
        // The one named, however its number is written, is the one the window gets.
        for given in [json!(second), json!(second as f64)] {
            let params = named(&a, id, json!({"account": given}));
            assert_eq!(params["account"].as_u64(), Some(second), "{id}");
            let what = question(&a, id, params);
            assert!(what.contains("second@example.org") && !what.contains("first@example.org"), "{id}: {what}");
        }
        // One that can't be read stays, and is refused.
        for given in [json!("7"), json!(0), json!(-1), json!(12.5)] {
            let params = named(&a, id, json!({"account": given}));
            assert_eq!(params["account"], given, "{id}");
            assert!(matches!(agent::check(&a.session, id, &params, &[]), Verdict::Refuse(_)), "{id} {given}");
        }
    }
}

#[test]
fn the_selected_meeting_and_the_message_being_read_are_named() {
    let (mut a, _) = app();
    let event = *a.session.mailbox.events.keys().next().unwrap();
    a.session.mailbox.event_mut(event).unwrap().title = "Budget".into();
    a.session.sel.event = Some(event);
    assert!(question(&a, "ui.joinMeeting", json!({})).contains("Budget"));
    let message = *a.session.mailbox.messages.keys().next().unwrap();
    a.execute("mail.select", json!({"id": message})).unwrap();
    a.session.mailbox.message_mut(message).unwrap().subject = "Pictures inside".into();
    for id in ["ui.downloadPictures", "ui.retryPictures"] {
        assert!(question(&a, id, json!({})).contains("Pictures inside"), "{id}");
    }
}

#[test]
fn a_question_with_no_account_to_take_leaves_no_gap() {
    let a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    let what = question(&a, "ui.switchToGraph", json!({}));
    assert!(what.contains("(none is there to switch)") && !what.contains("  "), "{what}");
}

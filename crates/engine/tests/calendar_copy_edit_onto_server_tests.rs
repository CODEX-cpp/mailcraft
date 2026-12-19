// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An agent's Copy Event and Edit Event that put an appointment on another account's server ask
//! the owner first, as Paste of the same appointment into the same calendar does: copied, or moved
//! off this computer, into a calendar a server keeps for another account than its own.
//!
//! Every case goes through the public [`mailcraft_engine::agent`] gate the window and the MCP
//! server use, and what would go up to a server is read from the request the next Send/Receive
//! would make ([`event_upload`]). Synthetic accounts on `.example` only; no network.

use mailcraft_engine::Session;
use mailcraft_engine::agent::{self, Class, Verdict};
use mailcraft_engine::cmd::remote::{apply_calendars, event_upload};
use mailcraft_engine::model::remote::{CalendarsDownload, RemoteCalendar};
use mailcraft_engine::model::{Event, Id, Origin, Rights};
use mailcraft_engine::time::{Date, DateTime};
use serde_json::{Value, json};

/// Two Microsoft accounts that keep calendars on their servers, and a calendar on this computer.
struct Fixture {
    s: Session,
    home: Id,
    work: Id,
    /// The home account's main calendar, and another of the same account.
    home_cal: Id,
    family_cal: Id,
    work_cal: Id,
    /// A calendar on this computer.
    local_cal: Id,
    /// The owner's private appointment in the home account's calendar, on its server.
    on_server: Id,
    /// The owner's private appointment in the calendar on this computer.
    local: Id,
}

fn at(year: i32, month: u8, day: u8, hour: u8) -> DateTime {
    DateTime::new(Date::new(year, month, day).unwrap(), hour, 0, 0).unwrap()
}

fn calendar_named(s: &Session, name: &str) -> Id {
    s.mailbox.calendars.iter().find(|c| c.name == name).map(|c| c.id).unwrap()
}

fn private_event(calendar: Id, origin: Origin) -> Event {
    Event {
        calendar,
        title: "Clinic visit".into(),
        description: "Results of the tests".into(),
        private: true,
        start: at(2027, 2, 1, 8),
        end: at(2027, 2, 1, 9),
        origin,
        ..Default::default()
    }
}

fn fixture() -> Fixture {
    let mut s = Session::empty();
    let mut accounts = Vec::new();
    for (email, calendars) in
        [("me@home.example", vec![("h-main", "Home", true), ("h-family", "Family", false)]), ("me@employer.example", vec![("w-main", "Work", true)])]
    {
        let account = s.run("account.add", &json!({"email": email, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
        let calendars = calendars
            .into_iter()
            .map(|(id, name, main)| RemoteCalendar { id: id.into(), name: name.into(), main, rights: Rights::Edit, ..Default::default() })
            .collect();
        apply_calendars(&mut s, &CalendarsDownload { account, email: email.into(), complete: true, calendars, refused: vec![] }).unwrap();
        accounts.push(account);
    }
    let (home_cal, family_cal, work_cal) = (calendar_named(&s, "Home"), calendar_named(&s, "Family"), calendar_named(&s, "Work"));
    let local_cal = s.run("calendar.addCalendar", &json!({"name": "Only here"})).unwrap()["id"].as_u64().unwrap();
    let home = accounts[0];
    let on_server = s.mailbox.add_event(private_event(home_cal, Origin { account: home, id: "h-ev-1".into(), ..Default::default() })).unwrap();
    let local = s.mailbox.add_event(private_event(local_cal, Origin::default())).unwrap();
    Fixture { s, home, work: accounts[1], home_cal, family_cal, work_cal, local_cal, on_server, local }
}

/// An agent with nothing allowed calls `id`, as the MCP server's host runs it
/// (`mailcraft_mcp::Headless`): the gate's verdict, then the command, run only when the verdict
/// is `Run` (a question the owner hasn't allowed is refused with its text), with what the agent
/// is allowed, so `Session::run` checks what it did.
fn as_agent(s: &mut Session, id: &str, params: &Value) -> (Verdict, Result<Value, String>) {
    let verdict = agent::check(s, id, params, &[]);
    if verdict != Verdict::Run {
        let refused = format!("not run: {verdict:?}");
        return (verdict, Err(refused));
    }
    s.agent = Some(Vec::new());
    let ran = s.run(id, params).map_err(|e| e.to_string());
    s.agent = None;
    (verdict, ran)
}

/// The titles going up to `account`'s server at the next Send/Receive.
fn uploads(s: &Session, account: Id) -> Vec<String> {
    event_upload(s, account).map(|up| up.ops.iter().filter_map(|op| op.fields.title.clone()).collect()).unwrap_or_default()
}

fn asks_send(verdict: &Verdict) -> bool {
    matches!(verdict, Verdict::Ask(Class::Send, _))
}

#[test]
fn copy_event_onto_another_accounts_server_asks_send_and_names_the_account() {
    let mut f = fixture();
    let params = json!({"id": f.on_server, "start": "2027-02-02T08:00", "calendar": f.work_cal});
    let paste =
        agent::check(&f.s, "calendar.paste", &json!({"items": [{"id": f.on_server}], "start": "2027-02-02T08:00", "calendar": f.work_cal}), &[]);
    assert!(asks_send(&paste), "{paste:?}");
    let (verdict, ran) = as_agent(&mut f.s, "calendar.copy", &params);
    let Verdict::Ask(Class::Send, question) = &verdict else { panic!("Copy Event onto another account's server ran unasked: {verdict:?}") };
    assert!(question.contains("me@employer.example"), "the question names the account: {question}");
    assert!(question.contains("Clinic visit"), "the question names the appointment: {question}");
    assert!(ran.is_err(), "an agent with nothing allowed is refused: {ran:?}");
    assert!(!uploads(&f.s, f.work).iter().any(|t| t == "Clinic visit"), "nothing goes up to the other account's server");
}

#[test]
fn copy_event_of_the_selected_appointment_asks_too() {
    let mut f = fixture();
    f.s.sel.event = Some(f.on_server);
    let verdict = agent::check(&f.s, "calendar.copy", &json!({"start": "2027-02-02T08:00", "calendar": f.work_cal}), &[]);
    assert!(asks_send(&verdict), "{verdict:?}");
}

#[test]
fn copy_of_an_appointment_on_this_computer_onto_a_server_asks_send() {
    let f = fixture();
    let verdict = agent::check(&f.s, "calendar.copy", &json!({"id": f.local, "start": "2027-02-02T08:00", "calendar": f.home_cal}), &[]);
    assert!(asks_send(&verdict), "{verdict:?}");
}

#[test]
fn edit_moving_an_appointment_off_this_computer_onto_a_server_asks_send() {
    let mut f = fixture();
    let params = json!({"id": f.local, "calendar": f.home_cal});
    let cut = agent::check(
        &f.s,
        "calendar.paste",
        &json!({"items": [{"id": f.local}], "start": "2027-02-01T08:00", "cut": true, "calendar": f.home_cal}),
        &[],
    );
    assert!(asks_send(&cut), "{cut:?}");
    let (verdict, ran) = as_agent(&mut f.s, "calendar.edit", &params);
    let Verdict::Ask(Class::Send, question) = &verdict else { panic!("Edit Event moved an appointment onto a server unasked: {verdict:?}") };
    assert!(question.contains("me@home.example"), "the question names the account: {question}");
    assert!(ran.is_err(), "an agent with nothing allowed is refused: {ran:?}");
    assert_eq!(f.s.mailbox.event(f.local).map(|e| e.calendar), Some(f.local_cal), "the appointment stays on this computer");
    assert!(!uploads(&f.s, f.home).iter().any(|t| t == "Clinic visit"), "nothing goes up to the server");
}

#[test]
fn edit_moving_a_server_appointment_into_another_accounts_calendar_asks_send() {
    let f = fixture();
    let verdict = agent::check(&f.s, "calendar.edit", &json!({"id": f.on_server, "calendar": f.work_cal}), &[]);
    assert!(asks_send(&verdict), "{verdict:?}");
}

#[test]
fn the_owner_still_copies_and_moves_onto_another_accounts_server() {
    let mut f = fixture();
    f.s.run("calendar.copy", &json!({"id": f.on_server, "start": "2027-02-02T08:00", "calendar": f.work_cal})).unwrap();
    assert!(uploads(&f.s, f.work).iter().any(|t| t == "Clinic visit"));
    f.s.run("calendar.edit", &json!({"id": f.local, "calendar": f.home_cal})).unwrap();
    assert_eq!(f.s.mailbox.event(f.local).map(|e| e.calendar), Some(f.home_cal));
}

#[test]
fn copies_and_edits_that_stay_with_the_account_still_run() {
    let mut f = fixture();
    // Into its own calendar, into another calendar of the same account, onto this computer.
    for calendar in [None, Some(f.family_cal), Some(f.local_cal)] {
        let mut params = json!({"id": f.on_server, "start": "2027-02-03T08:00"});
        if let Some(c) = calendar {
            params["calendar"] = json!(c);
        }
        let (verdict, ran) = as_agent(&mut f.s, "calendar.copy", &params);
        assert_eq!(verdict, Verdict::Run, "{params}");
        assert!(ran.is_ok(), "{params}: {ran:?}");
    }
    // A copy on this computer, kept on this computer.
    let (verdict, ran) = as_agent(&mut f.s, "calendar.copy", &json!({"id": f.local, "start": "2027-02-04T08:00"}));
    assert_eq!(verdict, Verdict::Run);
    assert!(ran.is_ok(), "{ran:?}");
    // An edit that changes the title only, and one into another calendar of the same account.
    let (verdict, ran) = as_agent(&mut f.s, "calendar.edit", &json!({"id": f.local, "title": "Clinic"}));
    assert_eq!(verdict, Verdict::Run);
    assert!(ran.is_ok(), "{ran:?}");
    let verdict = agent::check(&f.s, "calendar.edit", &json!({"id": f.on_server, "calendar": f.family_cal}), &[]);
    assert_eq!(verdict, Verdict::Run);
}

/// Copy Event asks exactly when a paste of the same appointment into the same calendar asks,
/// and Edit Event exactly when a cut paste does, for every appointment and destination.
#[test]
fn copy_and_edit_ask_whenever_paste_does() {
    let f = fixture();
    for event in [f.on_server, f.local] {
        for calendar in [f.home_cal, f.family_cal, f.work_cal, f.local_cal] {
            for cut in [false, true] {
                let paste = json!({"items": [{"id": event}], "start": "2027-02-05T08:00", "calendar": calendar, "cut": cut});
                let paste = asks_send(&agent::check(&f.s, "calendar.paste", &paste, &[]));
                let (id, params) = if cut {
                    ("calendar.edit", json!({"id": event, "calendar": calendar}))
                } else {
                    ("calendar.copy", json!({"id": event, "start": "2027-02-05T08:00", "calendar": calendar}))
                };
                let verdict = agent::check(&f.s, id, &params, &[]);
                assert_eq!(asks_send(&verdict), paste, "{id} {params}: {verdict:?}");
            }
        }
    }
}

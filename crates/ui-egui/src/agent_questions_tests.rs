// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The window's own questions beside an agent: each holds it while it is up, an agent brings up none of
//! them by name, what loses something answers only once it could be read, and the answer is for what
//! the question was about. The mailbox is the sample, the accounts made up.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui_kittest::kittest::Queryable as _;
use mailcraft_engine::agent::{Access, Class, access};
use mailcraft_model::GraphSwitch;
use serde_json::{Value, json};

use crate::MailApp;
use crate::agent_gate::{self, OPENS, QUIET_MS, WAIT_MS};
use crate::agent_held_tests::{agent, all, held, window};
use crate::control::{ControlRequest, handle};
use crate::dialogs::Dialog;
use crate::people_view::testing::{self, Window};

/// Press and let go at `pos`, at once: no time to read anything.
fn press(h: &mut Window, pos: egui::Pos2) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerMoved(pos));
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.step();
}

/// The button called `label` of what is in front (a message in the reading pane has a Discard too).
fn button(h: &Window, label: &str) -> egui::Pos2 {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).rect().center()
}

fn press_label(h: &mut Window, label: &str) {
    let pos = button(h, label);
    press(h, pos);
}

fn new_message(app: &mut MailApp, subject: &str) -> u64 {
    let id = app.execute("mail.new", json!({"to": "maya@lumen.example", "subject": subject})).unwrap()["compose"].as_u64().unwrap();
    app.execute("compose.set", json!({"compose": id, "body": "Half a thought"})).unwrap();
    id
}

fn in_drafts(app: &MailApp, subject: &str) -> bool {
    app.session.mailbox.messages.values().any(|m| m.draft && m.subject == subject)
}

/// A Microsoft account on IMAP, which the page that offers the switch is about.
fn on_imap(app: &mut MailApp) -> u64 {
    let account = json!({"email": "owner@contoso.example", "auth": "oauth2", "provider": "microsoft", "incoming": {"host": "outlook.office365.com"}, "outgoing": {"host": "smtp.office365.com", "port": 587, "security": "starttls"}});
    app.execute("account.add", account).unwrap()["id"].as_u64().unwrap()
}

/// An appointment's window with something typed in it.
fn changed_window(h: &mut Window) -> u64 {
    let w = h.state_mut().execute("ui.openWindow", json!({"new": "appointment", "title": "Lunch"})).unwrap()["window"].as_u64().unwrap();
    h.run_steps(4);
    let private = h.state().hit.rect("windowBar", crate::forms::kit::bar::hit_id(w, "private")).unwrap().center();
    testing::click(h, private, egui::PointerButton::Primary, 1);
    w
}

fn rule(app: &mut MailApp, name: &str) {
    let rule = json!({"name": name, "conditions": [{"type": "subjectContains", "value": "x"}], "actions": [{"type": "markRead"}]});
    app.execute("rules.add", rule).unwrap();
}

/// Each question of the window's own, brought up as the window brings it up, and the button of it that
/// loses something.
type Bring = fn(&mut Window);
const QUESTIONS: [(&str, Bring, &str); 7] = [
    (
        "Unsaved Message",
        |h| {
            new_message(h.state_mut(), "Asked about");
            h.state_mut().run("compose.close", json!({})).unwrap();
        },
        "Discard",
    ),
    (
        "the switch to Graph",
        |h| {
            let account = on_imap(h.state_mut());
            h.state_mut().set_dialog(Some(Dialog::GraphSwitch { account }));
        },
        "Switch",
    ),
    (
        "a switch that waits",
        |h| {
            let account = on_imap(h.state_mut());
            h.state_mut().session.mailbox.account_mut(account).unwrap().graph_switch = GraphSwitch::Switching;
            h.state_mut().set_dialog(Some(Dialog::GraphSwitch { account }));
        },
        "Switch without Them",
    ),
    (
        "the stop before an Encrypted send",
        |h| {
            let account = json!({"email": "ada@mail.example", "incoming": {"host": "imap.mail.example"}});
            let account = h.state_mut().execute("account.add", account).unwrap()["id"].clone();
            let id = new_message(h.state_mut(), "Asked about");
            h.state_mut().execute("compose.set", json!({"compose": id, "account": account})).unwrap();
            h.state_mut().execute("compose.encrypt", json!({"value": true})).unwrap();
            let stop = crate::encryption::before_send(h.state()).unwrap();
            h.state_mut().set_dialog(Some(Dialog::EncryptStop(Box::new(stop))));
        },
        "Send unencrypted",
    ),
    (
        "a window that closes",
        |h| {
            let w = changed_window(h);
            h.state_mut().execute("ui.eventWindow", json!({"window": w, "do": "close"})).unwrap();
        },
        "Don't Save",
    ),
    (
        "a form another dialog waits for",
        |h| {
            h.state_mut().execute("ui.dialog", json!({"name": "contact"})).unwrap();
            h.run_steps(3);
            testing::text(h, "Ada");
            h.state_mut().execute("ui.dialog", json!({"name": "goToDate"})).unwrap();
        },
        "Don't Save",
    ),
    (
        "Delete Rule",
        |h| {
            rule(h.state_mut(), "One");
            h.state_mut().execute("ui.dialog", json!({"name": "rules"})).unwrap();
            h.run_steps(6);
            press_label(h, "More for the rule One");
            h.run_steps(3);
            press_label(h, "Delete Rule");
        },
        "Delete",
    ),
];

fn up(h: &Window) -> bool {
    agent_gate::asks(h.state())
}

/// Whatever an agent was allowed, it only reads while one of them is up, and its click is no answer.
#[test]
fn each_question_of_the_window_holds_an_agent_until_it_is_over() {
    for (what, bring, loses) in QUESTIONS {
        let mut h = window();
        bring(&mut h);
        h.run_steps(45);
        assert!(up(&h), "{what}");
        let at = button(&h, loses);
        for (method, params) in [
            ("ui.click", json!({"x": at.x, "y": at.y})),
            ("ui.key", json!({"key": "Escape"})),
            ("compose.close", json!({})),
            ("compose.set", json!({"body": "Other words"})),
            ("ui.closeDialog", json!({})),
            ("ui.dialog", json!({"name": "about"})),
        ] {
            let said = all(h.state_mut(), method, params);
            assert!(held(&said), "{what}: {method}: {said}");
        }
        assert_eq!(all(h.state_mut(), "folder.list", json!({}))["ok"], true, "{what}");
        h.run_steps(5);
        assert!(up(&h), "{what}: nobody answered it");
        // The owner can always say no, and it is over for the agent too.
        let no = match loses {
            "Switch" => "Later",
            "Switch without Them" => "Keep Waiting",
            _ => "Cancel",
        };
        press_label(&mut h, no);
        assert!(!up(&h), "{what}");
        assert!(!agent_gate::held(h.state()), "{what}");
    }
}

/// The ones that aren't drawn here, by what the gate reads.
#[test]
fn the_first_close_to_the_tray_and_a_key_to_verify_hold_an_agent_too() {
    let mut h = window();
    h.state_mut().ui.close_to_tray = true;
    assert!(!crate::close_to_tray::confirm_hide(&h.ctx.clone(), h.state()));
    h.run_steps(2);
    assert!(up(&h));
    press_label(&mut h, "Cancel");
    h.run_steps(2);
    assert!(!up(&h));
    let verify = crate::security::VerifyDialog { address: "kit@lumen.example".into(), fingerprint: "AB".into(), verified: false };
    h.state_mut().set_dialog(Some(Dialog::Security(Box::new(crate::security::SecurityDialog::Verify(verify)))));
    assert!(up(&h));
}

/// The button that loses something answers once its question has been in front of the owner for half a
/// second, and that starts again when something was over it or its buttons moved.
#[test]
fn what_loses_something_waits_and_waits_again_when_covered_or_moved() {
    for (what, bring, loses) in QUESTIONS {
        for disturb in ["nothing", "cover", "move"] {
            let mut h = window();
            // (As a tip or a menu is over it, away from its buttons.)
            let over = Arc::new(AtomicBool::new(false));
            let there = over.clone();
            h.ctx.on_begin_pass(
                "over it",
                Arc::new(move |ui: &mut egui::Ui| {
                    if there.load(Ordering::SeqCst) {
                        let area = egui::Area::new(egui::Id::unique("over it")).order(egui::Order::Tooltip).fixed_pos(egui::pos2(5.0, 5.0));
                        area.show(&ui.ctx().clone(), |ui| ui.label("over it"));
                    }
                }),
            );
            // (So that no press brought it up.)
            h.state_mut().touch_control();
            bring(&mut h);
            h.run_steps(2);
            press_label(&mut h, loses);
            assert!(up(&h), "{what}: nobody can have read it yet");
            h.run_steps(20);
            match disturb {
                "cover" => {
                    over.store(true, Ordering::SeqCst);
                    h.run_steps(20);
                    over.store(false, Ordering::SeqCst);
                    h.step();
                }
                "move" => {
                    h.set_size(egui::vec2(1100.0, 760.0));
                    h.run_steps(20);
                }
                _ => {}
            }
            if disturb != "nothing" {
                press_label(&mut h, loses);
                assert!(up(&h), "{what}: {disturb}: the wait starts again");
            }
            h.run_steps(45);
            press_label(&mut h, loses);
            h.run_steps(3);
            assert!(!up(&h), "{what}: {disturb}: read, and answered");
        }
    }
}

/// An agent opens no question of the window's own by its name, nor a dialog nobody listed.
#[test]
fn an_agent_brings_up_no_question_of_the_windows_own() {
    let mut h = window();
    new_message(h.state_mut(), "The owner's");
    for name in ["discardDraft", "confirm", "graphSwitch", "encryptStop", "verifyKey", "checkNames", "no.such", ""] {
        assert!(!OPENS.contains(&name));
        let said = all(h.state_mut(), "ui.dialog", json!({"name": name}));
        assert!(said["ok"] == false && said["error"].as_str().unwrap().contains("nothing was done"), "{name}: {said}");
        assert!(h.state().dialog.is_none(), "{name}");
    }
    // Nor does one of those listed ask anything, an item that repeats included.
    let app = h.state_mut();
    let (series, start) = app.session.mailbox.events.values().find(|e| e.recurrence.is_some()).map(|e| (e.id, e.start.date)).unwrap();
    app.session.sel.event = Some(series);
    app.session.sel.event_day = Some(start);
    assert_eq!(all(h.state_mut(), "ui.dialog", json!({"name": "editEvent", "id": series}))["ok"], false);
    for name in OPENS {
        let _ = agent(h.state_mut(), "ui.dialog", json!({"name": name}), Class::ALL.to_vec());
        h.state_mut().asking.clear();
        assert!(!up(&h), "{name}");
        h.state_mut().set_dialog(None);
        h.state_mut().sync_panel = None;
        h.state_mut().secret_at = f64::NEG_INFINITY;
    }
    // Nor a window's, about changes in it that aren't saved.
    let w = changed_window(&mut h);
    let said = all(h.state_mut(), "ui.eventWindow", json!({"window": w, "do": "close"}));
    assert_eq!(said["ok"], false, "{said}");
    assert!(!up(&h));
    // A script still does.
    h.state_mut().execute("ui.dialog", json!({"name": "discardDraft"})).unwrap();
    assert!(up(&h));
}

/// The message in the reading pane is asked about; it goes by other hands while the question is up, and
/// another one is the current one. Discard is not for that one.
#[test]
fn discard_is_for_the_message_it_was_asked_about_alone() {
    let mut h = window();
    let app = h.state_mut();
    let theirs = new_message(app, "The owner's");
    app.execute("compose.set", json!({"body": "Written by the owner"})).unwrap();
    app.execute("compose.saveDraft", json!({})).unwrap();
    app.execute("ui.openWindow", json!({"compose": theirs})).unwrap();
    app.execute("compose.set", json!({"compose": theirs, "body": "Written by the owner, and more"})).unwrap();
    let pane = new_message(app, "In the pane");
    app.execute("compose.set", json!({"compose": pane, "body": "Set by an agent"})).unwrap();
    h.run_steps(4);
    h.state_mut().run("compose.close", json!({"compose": pane})).unwrap();
    h.run_steps(3);
    assert!(matches!(h.state().dialog, Some(Dialog::DiscardDraft { .. })));
    // No agent closes it meanwhile.
    let said = all(h.state_mut(), "compose.close", json!({"compose": pane}));
    assert!(held(&said), "{said}");
    // (The owner's own script may.)
    h.state_mut().execute("compose.close", json!({"compose": pane})).unwrap();
    h.run_steps(45);
    press_label(&mut h, "Discard");
    h.run_steps(3);
    let left = h.state().session.composing_by_id(theirs).expect("still being written");
    assert_eq!(left.body.plain(), "Written by the owner, and more");
    assert!(in_drafts(h.state(), "The owner's"), "and its draft is there");
    assert!(h.state().dialog.is_none(), "there is nothing left to ask about");
}

/// A message that was written in meanwhile is asked about anew, and that question waits to be read.
#[test]
fn discard_asks_anew_about_a_message_that_changed_meanwhile() {
    let mut h = window();
    let id = new_message(h.state_mut(), "Asked about");
    h.state_mut().run("compose.close", json!({})).unwrap();
    h.run_steps(45);
    h.state_mut().execute("compose.set", json!({"compose": id, "body": "Something new"})).unwrap();
    press_label(&mut h, "Discard");
    assert!(h.state().session.composing_by_id(id).is_some() && matches!(h.state().dialog, Some(Dialog::DiscardDraft { .. })));
    // (A double click isn't an answer to the new one.)
    press_label(&mut h, "Discard");
    assert!(h.state().session.composing_by_id(id).is_some());
    h.run_steps(45);
    press_label(&mut h, "Discard");
    h.run_steps(2);
    assert!(h.state().session.composing_by_id(id).is_none() && h.state().dialog.is_none());
}

/// Let `ms` go by for the questions.
fn later(h: &mut Window, ms: f64) {
    let now = crate::now_ms() + ms;
    agent_gate::tick(h.state_mut(), now);
}

/// A question an agent brought up and nobody answers goes as Cancel makes it go, and isn't brought up
/// again for a while; one of the owner's waits for as long as it takes.
#[test]
fn a_question_an_agent_brought_up_goes_by_itself() {
    // By a command it was allowed in advance.
    let mut h = window();
    let account = on_imap(h.state_mut());
    assert_eq!(access("ui.graphSwitch"), Some(Access::Owner(Class::Accounts)));
    assert_eq!(all(h.state_mut(), "ui.graphSwitch", json!({"account": account}))["ok"], true);
    h.run_steps(3);
    assert!(up(&h));
    later(&mut h, WAIT_MS - 5_000.0);
    assert!(up(&h));
    later(&mut h, WAIT_MS + 1.0);
    assert!(!up(&h));
    assert_eq!(h.state().session.mailbox.account(account).unwrap().graph_switch, GraphSwitch::NotAsked, "not answered");
    let said = all(h.state_mut(), "ui.graphSwitch", json!({"account": account}));
    assert!(said["error"].as_str().is_some_and(|e| e.contains("isn't asked about it again")), "{said}");
    // By its input.
    let mut h = window();
    let id = new_message(h.state_mut(), "The owner's");
    h.run_steps(3);
    let (req, _rx) = ControlRequest::new("ui.key", json!({"key": "Escape"}));
    let _ = handle(h.state_mut(), &egui::Context::default(), &req.from_agent(vec![Class::Input]));
    h.state_mut().raw_input_hook(&mut egui::RawInput::default());
    h.state_mut().run("compose.close", json!({})).unwrap();
    later(&mut h, 0.0);
    later(&mut h, WAIT_MS + 1.0);
    assert!(!up(&h) && h.state().session.composing_by_id(id).is_some(), "it stays as it was");
    assert_eq!(all(h.state_mut(), "ui.key", json!({"key": "Escape"}))["ok"], false, "no more of it for now");
    // The owner's.
    let mut h = window();
    new_message(h.state_mut(), "The owner's");
    h.state_mut().run("compose.close", json!({})).unwrap();
    later(&mut h, 0.0);
    later(&mut h, 100.0 * WAIT_MS);
    assert!(up(&h));
}

/// No answer is a no: the kind of thing isn't asked about again at once.
#[test]
fn a_question_nobody_answered_is_a_no() {
    let mut h = window();
    let ask = |h: &mut Window| agent(h.state_mut(), "sync.offline", json!({"value": true}), Vec::new());
    let rx = ask(&mut h).expect_err("asked");
    later(&mut h, WAIT_MS + 1.0);
    let said: Value = rx.try_recv().unwrap();
    assert!(said["error"].as_str().is_some_and(|e| e.contains("in time")), "{said}");
    let said = ask(&mut h).expect("answered at once");
    assert!(said["error"].as_str().is_some_and(|e| e.contains("isn't asked about it again")), "{said}");
    assert!(h.state().said_no[&Class::Settings].1 - crate::now_ms() <= WAIT_MS + QUIET_MS + 1.0);
}

/// What is being written is saved before an agent's question goes up, when it is due: the question keeps
/// no save waiting behind it, and the yes is for the message as it was saved.
#[test]
fn a_save_that_is_due_comes_before_an_agents_question() {
    let mut h = window();
    let app = h.state_mut();
    let start = app.session.now();
    new_message(app, "Being written");
    app.session.clock.now = Some(start);
    app.draft_autosave_tick(&egui::Context::default());
    app.session.clock.now = Some(start + 5 * 60);
    assert!(!in_drafts(app, "Being written"));
    let rx = agent(app, "compose.send", json!({}), Vec::new()).expect_err("asked");
    assert!(in_drafts(app, "Being written"));
    agent_gate::answer(app, true);
    assert_eq!(rx.try_recv().unwrap()["ok"], true, "the save is no change to what was asked about");
}

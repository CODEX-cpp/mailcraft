// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A question leaves nothing of its call out, and cuts nothing of it. Every command an agent can
//! be asked about is held to it, by the params its documentation names:
//! - a param its sentence doesn't say in words is shown as it came ([`said::rest`]);
//! - one it says in words ([`said::WORDS`]) has a row in [`ROWS`] that shows it does;
//! - a command that is asked about with no sentence of its own is in [`SHOWS_ITS_CALL`].
//!
//! So a command or a param added later fails here until it is listed.

use std::collections::BTreeSet;

use mailcraft_model::{Address, Contact, Event, FolderKind, Labeled, Message};
use serde_json::{Map, json};

use super::*;

/// A text no question has of itself, long enough to be cut by anything that cuts.
fn marker(n: usize) -> String {
    let mut text = "qzx".to_string();
    while text.len() < n {
        text.push_str("-abcdefg");
    }
    text
}

fn session() -> Session {
    Session::new(crate::sample::mailbox(1_791_993_600, 0))
}

fn account(s: &Session) -> Id {
    s.mailbox.accounts[0].id
}

fn folder(s: &Session) -> Id {
    s.mailbox.folder_of_kind(account(s), FolderKind::Archive).unwrap()
}

/// How a row's param is in the question.
enum Said {
    /// The given text is in the question, whole: the call with it as the param. A call with a
    /// text too long to show is refused.
    Whole(fn(&mut Session, &str) -> Value),
    /// The call, and words that say the param.
    As(fn(&mut Session) -> Value, &'static str),
    /// Not by this table: why, and what holds it.
    Elsewhere(&'static str),
}
use Said::{As, Elsewhere, Whole};

type Row = (&'static [&'static str], &'static [&'static str], Said);

/// The first account called `text`: what names it by its address says the whole of it.
fn called(s: &mut Session, text: &str) -> Id {
    let id = account(s);
    s.mailbox.account_mut(id).unwrap().email = format!("{text}@example.org");
    id
}

fn rule(s: &mut Session) -> Id {
    let params = json!({"name": "Invoices", "account": account(s), "server": false,
        "conditions": [{"type": "subjectContains", "value": "invoice"}], "actions": [{"type": "flag"}]});
    s.run("rules.add", &params).unwrap()["id"].as_u64().unwrap()
}

fn with_rule(s: &mut Session, key: &str, value: Value) -> Value {
    let id = rule(s);
    let mut params = json!({"id": id});
    params[key] = value;
    params
}

fn a_rule(s: &mut Session, key: &str, value: Value) -> Value {
    let mut params = json!({"name": "New", "account": account(s), "server": false,
        "conditions": [{"type": "subjectContains", "value": "invoice"}], "actions": [{"type": "flag"}]});
    params[key] = value;
    params
}

fn event(s: &mut Session) -> Id {
    let calendar = s.mailbox.calendars[0].id;
    let id = s.mailbox.add_event(Event { title: "Review".into(), calendar, ..Default::default() }).unwrap();
    s.sel.event = Some(id);
    id
}

fn contact(s: &mut Session, name: &str) -> Id {
    let emails = vec![Labeled { label: "work".into(), value: "pat@example.org".into() }];
    let id = s.mailbox.add_contact(Contact { display_name: name.into(), emails, ..Default::default() });
    s.sel.contact = Some(id);
    id
}

fn message(s: &mut Session, from: &str) -> Id {
    let (account, folder) = (account(s), s.mailbox.folder_of_kind(account(s), FolderKind::Inbox).unwrap());
    s.mailbox.add_message(Message { account, folder, from: Address::new("", from), ..Default::default() }).unwrap()
}

/// A meeting's call with `key` given, as the command that makes or changes one.
fn meeting(s: &mut Session, key: &str, value: Value) -> Value {
    event(s);
    contact(s, "Pat Example");
    let mut params = json!({"title": "Review", "start": "2026-11-02T10:00", "send": true});
    params[key] = value;
    params
}

const MEETINGS: &[&str] = &["calendar.new", "calendar.newMeeting", "people.meeting"];
const OUTLOOK: &[&str] =
    &["ui.allowSync", "ui.allowTasks", "ui.allowRules", "ui.allowAutomaticReplies", "ui.allowSharedSend", "ui.allowSharedCalendars"];

const ROWS: &[Row] = &[
    (&["keys.import"], &["address"], Whole(|_, t| json!({"address": t, "data": ""}))),
    (&["keys.import"], &["data"], Elsewhere("each address and key in it is named: a_question_about_public_keys_names_every_address")),
    (&["keys.remove"], &["address"], Whole(|_, t| json!({"address": t, "fingerprint": "ab"}))),
    (&["keys.remove"], &["fingerprint"], Whole(|_, t| json!({"address": "a@example.org", "fingerprint": t}))),
    (&["compose.sendLater"], &["at"], As(|_| json!({"at": 1_900_000_000i64}), "2030-03-17 17:46")),
    (&["mail.setSendTime"], &["at"], As(|_| json!({"id": 1, "at": 1_900_000_000i64}), "2030-03-17 17:46")),
    (&["compose.sign"], &["value"], Elsewhere("only turning it off is asked about, and the sentence is that")),
    (&["compose.close"], &["discard"], Elsewhere("what becomes of the message is the sentence: leaving_text")),
    (&["mail.react"], &["emoji"], As(|s| json!({"id": message(s, "a@example.org"), "emoji": "🎉"}), "🎉")),
    (
        &["mail.move", "mail.copy"],
        &["folder"],
        Whole(|s, t| {
            called(s, t);
            let folder = folder(s);
            json!({"ids": [], "folder": folder})
        }),
    ),
    (
        &["mail.categorize", "tasks.categorize", "people.categorize", "calendar.categorize"],
        &["category"],
        Whole(|_, t| json!({"ids": [], "category": t, "send": true})),
    ),
    (&["mail.unsubscribe"], &[], Elsewhere("nothing but the message")),
    (
        &["mail.removeImportedDuplicates"],
        &["folder"],
        Whole(|s, t| {
            let folder = folder(s);
            s.mailbox.folder_mut(folder).unwrap().name = t.into();
            json!({"folder": folder})
        }),
    ),
    (&["mail.removeImportedDuplicates"], &["preview"], Elsewhere("a preview only counts, and isn't asked about")),
    (&["ui.unsubscribe"], &["message"], Whole(|s, t| json!({"message": message(s, t)}))),
    (&["ui.unsubscribeMany"], &["mail"], Elsewhere("each address written to is named: every_send_names_everybody_it_writes_to")),
    (&["file.import"], &["folder", "data"], Elsewhere("nothing goes in an Outbox, and that is the sentence")),
    (&["file.new", "file.open"], &["discard"], Elsewhere("said with the message that it closes: describe")),
    (&["file.open"], &["name"], Whole(|_, t| json!({"name": t, "data": ""}))),
    (&["file.open"], &["data"], Elsewhere("each server it connects to is named: an_agent_must_show_the_eleventh_server_before_opening_a_mailbox")),
    (&["account.setAutomaticReplies"], &["account"], Whole(|s, t| json!({"account": called(s, t), "status": "disabled"}))),
    (&["account.setAutomaticReplies"], &["status"], As(|_| json!({"status": "disabled"}), "turn off")),
    (
        &["account.setAutomaticReplies"],
        &["start", "end"],
        As(|_| json!({"status": "scheduled", "start": "2026-11-02T10:00", "end": "2026-11-03T11:00"}), "from 2026-11-02T10:00 to 2026-11-03T11:00"),
    ),
    // (Put in while they are off too: they go out once they are on.)
    (&["account.setAutomaticReplies"], &["internal"], Whole(|_, t| json!({"status": "disabled", "internal": t}))),
    (&["account.setAutomaticReplies"], &["external"], Whole(|_, t| json!({"status": "alwaysEnabled", "external": t}))),
    (
        &["account.setAutomaticReplies"],
        &["audience"],
        As(|_| json!({"status": "disabled", "audience": "all"}), "everybody outside the organisation gets one too"),
    ),
    (&["account.add"], &["email"], Whole(|_, t| json!({"email": format!("{t}@example.org")}))),
    (&["account.add"], &["incoming"], Whole(|_, t| json!({"email": "a@example.org", "incoming": {"host": format!("{t}.example.org")}}))),
    (&["account.add"], &["outgoing"], Whole(|_, t| json!({"email": "a@example.org", "outgoing": {"host": format!("{t}.example.org")}}))),
    (&["account.add"], &["alwaysCc"], Whole(|_, t| json!({"email": "a@example.org", "alwaysCc": format!("{t}@example.org")}))),
    (&["account.edit"], &["incoming"], Whole(|s, t| json!({"id": account(s), "incoming": {"host": format!("{t}.example.org")}}))),
    (&["account.edit"], &["outgoing"], Whole(|s, t| json!({"id": account(s), "outgoing": {"host": format!("{t}.example.org")}}))),
    (&["account.edit"], &["alwaysCc"], Whole(|s, t| json!({"id": account(s), "alwaysCc": format!("{t}@example.org")}))),
    (&["account.edit"], &["outgoingWithoutSignIn"], Elsewhere("the_relay_tick: what of it changes is said")),
    (
        &["account.add", "account.edit"],
        &[
            "kind",
            "auth",
            "provider",
            "clientId",
            "issuer",
            "authorizeUrl",
            "tokenUrl",
            "revokeUrl",
            "scopes",
            "baseScopes",
            "clientAuth",
            "issuerInResponse",
            "asCustom",
            "ews",
            "zimbra",
            "jmap",
            "goa",
        ],
        Elsewhere("the account it makes, as the command reads it: sign_in_said, servers_text and their tests"),
    ),
    (&["account.addSharedMailbox"], &["address"], Whole(|_, t| json!({"address": t}))),
    (&["account.removeSharedMailbox"], &["address"], Whole(|_, t| json!({"address": t}))),
    (&["account.archive.hide", "account.archive.show"], &["account"], Whole(|s, t| json!({"account": called(s, t)}))),
    (
        &["account.setSenderAddresses"],
        &["addresses"],
        Whole(|s, t| json!({"id": account(s), "addresses": [{"email": "b@example.org", "displayName": t}]})),
    ),
    (&["account.graphSwitch", "ui.switchToGraph"], &["account"], Whole(|s, t| json!({"account": called(s, t), "answer": "switch"}))),
    (&["account.graphSwitch", "ui.switchToGraph"], &["answer"], As(|s| json!({"account": account(s), "answer": "later"}), "on IMAP for now")),
    (OUTLOOK, &["account"], Whole(|s, t| json!({"account": called(s, t)}))),
    (&["ui.eventWindow"], &["do"], Whole(|_, t| json!({"do": t}))),
    (&["ui.eventWindow"], &["attendees"], Whole(|_, t| json!({"do": "send", "attendees": [format!("{t}@example.org")]}))),
    (&["ui.dialog"], &["name"], Whole(|_, t| json!({"name": t, "unsaved": {"form": "task", "title": "Call"}}))),
    (MEETINGS, &["title"], Whole(|s, t| meeting(s, "title", json!(t)))),
    (MEETINGS, &["start"], As(|s| meeting(s, "start", json!("2026-11-05T09:30")), "2026-11-05T09:30")),
    (&["calendar.new", "calendar.newMeeting", "people.meeting", "calendar.edit"], &["attendees"], {
        Whole(|s, t| meeting(s, "attendees", json!(format!("{t}@example.org"))))
    }),
    (&["calendar.new", "calendar.newMeeting", "people.meeting", "calendar.edit"], &["optional"], {
        Whole(|s, t| meeting(s, "optional", json!(format!("{t}@example.org"))))
    }),
    (&["calendar.forward"], &["to"], Whole(|s, t| json!({"id": event(s), "to": format!("{t}@example.org"), "send": true}))),
    (
        &["calendar.respond", "calendar.propose"],
        &["message"],
        As(
            |s| {
                let id = message(s, "a@example.org");
                s.mailbox.message_mut(id).unwrap().subject = "Budget".into();
                json!({"message": id, "response": "decline", "send": true})
            },
            "the meeting request \u{201c}Budget\u{201d}",
        ),
    ),
    (&["calendar.respond", "calendar.propose"], &["response"], As(|s| json!({"id": event(s), "response": "decline", "send": true}), "(decline)")),
    (&["calendar.delete"], &["scope", "occurrence"], Elsewhere("which of the series goes is how it is named: item_text")),
    (&["calendar.delete"], &["decline"], Elsewhere("whom the answer goes to: a_decline_of_many_meetings_names_every_organizer")),
    (
        &["calendar.paste"],
        &["start", "cut"],
        As(|s| json!({"items": [{"id": event(s)}], "start": "2026-11-05T09:30", "cut": true}), "move \u{201c}Review\u{201d}"),
    ),
    (
        &["calendar.paste"],
        &["calendar"],
        Whole(|s, t| {
            let id = event(s);
            let calendar = s.mailbox.calendars[0].id;
            s.mailbox.calendars[0].name = t.into();
            json!({"items": [{"id": id}], "start": "2026-11-05T09:30", "cut": true, "calendar": calendar})
        }),
    ),
    (&["calendar.openShared"], &["address"], Whole(|_, t| json!({"address": t}))),
    (&["calendar.subscribe"], &["address"], As(|_| json!({"address": "https://cal.example.org/s3cret.ics"}), "the host cal.example.org")),
    (&["calendar.subscriptionSettings"], &["address"], Elsewhere("it may hold a secret, and is at the host the calendar already has")),
    (&["calendar.removeShared", "calendar.hideListedCopy"], &["address"], Whole(|_, t| json!({"address": t}))),
    (&["calendar.hideListedCopy"], &["hide"], As(|_| json!({"address": "a@example.org", "hide": false}), "show again")),
    (&["people.merge"], &["keep", "others"], Elsewhere("each contact is named: a_contacts_question_names_every_contact")),
    (&["people.moveToFolder"], &["folder"], As(|s| json!({"ids": [contact(s, "Pat")], "folder": 0}), "into On this computer")),
    (&["tasks.new"], &["account"], Elsewhere("whose To Do it goes to is the sentence: the tests of new_task_onto")),
    (&["category.set"], &["name"], Whole(|_, t| json!({"name": t, "color": "#102030"}))),
    (&["category.remove", "category.addToOutlook"], &["name"], Whole(|_, t| json!({"name": t}))),
    (&["category.rename"], &["from"], Whole(|_, t| json!({"from": t, "to": "New"}))),
    (&["category.rename"], &["to"], Whole(|_, t| json!({"from": "Old", "to": t}))),
    (
        &["category.set", "category.remove", "category.rename", "category.addToOutlook"],
        &["account"],
        Elsewhere("whose list it is, when it isn't this computer's own: the tests of the categories in Outlook"),
    ),
    (&["view.timeZone"], &["zone"], Whole(|_, t| json!({"zone": t}))),
    (&["view.timeZone"], &["second"], Whole(|_, t| json!({"zone": null, "second": t}))),
    (&["rules.add"], &["name"], Whole(|s, t| a_rule(s, "name", json!(t)))),
    (&["rules.add"], &["conditions"], Whole(|s, t| a_rule(s, "conditions", json!([{"type": "subjectContains", "value": t}])))),
    (&["rules.add"], &["exceptions"], Whole(|s, t| a_rule(s, "exceptions", json!([{"type": "subjectContains", "value": t}])))),
    (&["rules.add"], &["actions"], Whole(|s, t| a_rule(s, "actions", json!([{"type": "categorize", "value": t}])))),
    (&["rules.add"], &["alert"], As(|s| a_rule(s, "alert", json!(true)), "show a desktop alert")),
    (
        &["rules.add"],
        &["account"],
        Whole(|s, t| {
            called(s, t);
            a_rule(s, "stop", json!(false))
        }),
    ),
    (&["rules.edit"], &["name"], Whole(|s, t| with_rule(s, "name", json!(t)))),
    (&["rules.edit"], &["conditions"], Whole(|s, t| with_rule(s, "conditions", json!([{"type": "subjectContains", "value": t}])))),
    (&["rules.edit"], &["exceptions"], Whole(|s, t| with_rule(s, "exceptions", json!([{"type": "subjectContains", "value": t}])))),
    (&["rules.edit"], &["actions"], Whole(|s, t| with_rule(s, "actions", json!([{"type": "categorize", "value": t}])))),
    (&["rules.edit"], &["alert"], As(|s| with_rule(s, "alert", json!(true)), "show a desktop alert")),
    (&["rules.edit"], &["account"], Elsewhere("a rule stays its account's: another is refused")),
    (&["rules.add", "rules.edit", "rules.fromMessage"], &["server"], Elsewhere("where the rule is kept is part of each sentence: the rules' tests")),
    (
        &["rules.fromMessage"],
        &["folder"],
        Whole(|s, t| {
            let folder = folder(s);
            s.mailbox.folder_mut(folder).unwrap().name = t.into();
            json!({"id": message(s, "a@example.org"), "folder": folder, "server": false})
        }),
    ),
    (
        &["rules.run"],
        &["folder"],
        Whole(|s, t| {
            let folder = folder(s);
            s.mailbox.folder_mut(folder).unwrap().name = t.into();
            json!({"folder": folder})
        }),
    ),
    (&["rules.run"], &["everyAccount"], As(|_| json!({"everyAccount": true}), "the rules for every account")),
    (&["rules.move"], &["direction"], As(|s| with_rule(s, "direction", json!("down")), " down,")),
    (
        &["rules.keepOnServer"],
        &["account"],
        Whole(|s, t| {
            let account = called(s, t);
            with_rule(s, "account", json!(account))
        }),
    ),
    (&["rules.enable"], &["value"], As(|s| with_rule(s, "value", json!(false)), "switch off")),
    (&["junk.add", "junk.remove"], &["list"], As(|_| json!({"list": "blocked", "entry": "a@example.org"}), "Blocked Senders")),
    (&["junk.add", "junk.remove"], &["entry"], Whole(|_, t| json!({"list": "safe", "entry": format!("{t}@example.org")}))),
    (&["junk.add", "junk.remove"], &["account"], Whole(|s, t| json!({"list": "safe", "entry": "a@example.org", "account": called(s, t)}))),
];

/// The commands that are asked about with no sentence of their own: the question is the command
/// and every param of the call, as it came.
const SHOWS_ITS_CALL: &[&str] = &[];

/// Every command an agent can be asked about.
fn asked() -> BTreeSet<&'static str> {
    runnable().filter(|id| bind::object(id).is_some()).collect()
}

/// The params the documentation of a command names: the keys of the objects it begins with.
fn documented(text: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let (mut depth, mut quoted, mut word, mut start) = (0u32, false, String::new(), true);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                quoted = false;
                while chars.next_if(|c| *c == ' ').is_some() {}
                // (`"key": …` or `"key"?: …`, of the outer object.)
                if depth == 1 && start && matches!(chars.peek(), Some(':' | '?' | ',' | '}')) {
                    keys.insert(std::mem::take(&mut word));
                }
                start = false;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '"' => (quoted, word) = (true, String::new()),
            '{' | '[' | '(' => depth = depth.saturating_add(1),
            '}' | ']' | ')' => {
                depth = depth.saturating_sub(1);
                // (`{…} | {…}` names the params another way; what follows either is prose.)
                if depth == 0 && !chars.clone().collect::<String>().trim_start().starts_with('|') {
                    break;
                }
            }
            ',' if depth == 1 => start = true,
            _ => {}
        }
        if c == '{' && depth == 1 {
            start = true;
        }
    }
    keys
}

#[test]
fn a_documentations_params_are_read() {
    let keys = documented(r#"{"id"?: number, "kind": "a"|"b" ("x": no), "to": {"host": string}} | {"address": string} — "not": this"#);
    assert_eq!(keys.into_iter().collect::<Vec<_>>(), ["address", "id", "kind", "to"]);
}

/// Each param of each command that is asked about, those its documentation names and one it
/// doesn't, is shown whole unless the sentence says it in words.
#[test]
fn a_question_shows_every_param_its_sentence_doesnt_say() {
    let s = session();
    let mut seen = 0;
    for id in asked() {
        let mut keys = s.registry.get(id).map(|c| documented(c.params)).unwrap_or_default();
        keys.insert("somethingNew".into());
        for key in keys.iter().filter(|key| !said::in_words(id, key)) {
            for text in [marker(8), marker(MAX_QUESTION + 50)] {
                let mut params = Map::new();
                params.insert(key.clone(), json!(text));
                for (more, value) in [("send", json!(true)), ("list", json!("safe"))] {
                    params.entry(more).or_insert(value);
                }
                let params = Value::Object(params);
                let what = describe(&s, id, &params);
                assert!(what.contains(&text), "{id} doesn't show `{key}`: {what}");
                seen += 1;
            }
        }
    }
    assert!(seen > 400, "{seen}");
}

#[test]
fn a_question_says_every_param_its_sentence_says_in_words() {
    let words: BTreeSet<(&str, &str)> = said::WORDS.iter().flat_map(|(id, keys)| keys.iter().map(move |key| (*id, *key))).collect();
    let mut rows = BTreeSet::new();
    for (ids, keys, _) in ROWS {
        for pair in ids.iter().flat_map(|id| keys.iter().map(move |key| (*id, *key))) {
            if words.contains(&pair) {
                assert!(rows.insert(pair), "{pair:?} has two rows");
            }
        }
    }
    assert_eq!(words, rows, "a param said in words needs a row that shows how");
    let mut wrong = Vec::new();
    for (ids, keys, said) in ROWS {
        for id in *ids {
            match said {
                Elsewhere(why) => assert!(!why.is_empty()),
                As(call, words) => {
                    let mut s = session();
                    let params = call(&mut s);
                    let what = describe(&s, id, &params);
                    if !what.contains(words) {
                        wrong.push(format!("{id} {keys:?} doesn't say {words}: {what}"));
                    }
                }
                Whole(call) => {
                    for n in [8, 120, MAX_QUESTION + 50] {
                        let mut s = session();
                        let text = marker(n);
                        let params = call(&mut s, &text);
                        let what = describe(&s, id, &params);
                        // What the command itself refuses is done on no yes.
                        if !what.contains(&text) && (n == 8 || s.run(id, &params).is_ok()) {
                            wrong.push(format!("{id} {keys:?} ({n}) isn't said whole: {what}"));
                        }
                        if what.contains(&text) && n > MAX_QUESTION {
                            let verdict = check(&s, id, &params, &[]);
                            assert!(!matches!(verdict, Verdict::Ask(..)), "{id}: asked with what can't be read: {verdict:?}");
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_command_that_is_asked_about_has_a_sentence_or_shows_its_call() {
    let s = session();
    let listed: BTreeSet<&str> = SHOWS_ITS_CALL.iter().copied().collect();
    let shows = |id: &&&str| describe(&s, id, &json!({"somethingNew": 1})).contains("{\"somethingNew\":1}");
    let asked = asked();
    let found: BTreeSet<&str> = asked.iter().filter(shows).copied().collect();
    assert_eq!(found, listed, "a command that is asked about needs a sentence that says what it does, or to be listed here");
}

/// A list of addresses is read as the commands read it: what stands in quotes is a name.
#[test]
fn recipients_in_a_name_arent_taken_for_recipients() {
    let mut s = session();
    let to = "\"ann@example.org; bo@example.org, cy@example.org; team\" <eve@example.com>";
    s.run("mail.new", &json!({"to": to, "subject": "Notes"})).unwrap();
    let what = describe(&s, "compose.send", &json!({}));
    assert!(what.contains(" to eve@example.com,") && !what.contains("ann@example.org"), "{what}");
    let who = addresses(Some(&json!([to, "\"open", "fay@example.com"])));
    assert_eq!(who.first().map(String::as_str), Some("eve@example.com"));
    assert!(who.iter().any(|a| a == "fay@example.com"), "{who:?}");
}

/// What an agent sets on a message without being asked about is said when it is to be sent.
#[test]
fn a_send_says_where_replies_go_the_receipts_and_the_files() {
    let mut s = session();
    s.run("mail.new", &json!({"to": "maya@lumen.example", "subject": "Notes"})).unwrap();
    s.run("compose.set", &json!({"replyTo": "eve@elsewhere.example"})).unwrap();
    s.run("compose.readReceipt", &json!({"value": true})).unwrap();
    for n in 0..7 {
        s.run("compose.attach", &json!({"name": format!("{}{n}.txt", "a long name ".repeat(5)), "data": "aGk="})).unwrap();
    }
    for (id, params) in [("compose.send", json!({})), ("compose.sendLater", json!({"at": 1_900_000_000i64}))] {
        let what = describe(&s, id, &params);
        assert!(what.contains("replies going to eve@elsewhere.example") && what.contains("read receipt"), "{what}");
        assert!((0..7).all(|n| what.contains(&format!("a long name {n}.txt"))), "{what}");
    }
}

/// A sender address past what is kept is refused: cut, it would be another address than the one
/// the owner read.
#[test]
fn a_sender_address_is_kept_as_it_was_shown_or_refused() {
    let mut s = Session::empty();
    let id = s.run("account.add", &json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org"}})).unwrap()["id"].as_u64().unwrap();
    for spaces in [0, 981, 2_000] {
        let given = json!({"id": id, "addresses": [{"email": format!("{}billing@example.com", " ".repeat(spaces))}]});
        s.run("account.setSenderAddresses", &given).unwrap();
        assert_eq!(s.mailbox.account(id).unwrap().sender_addresses[0].email, "billing@example.com");
    }
    let long = json!({"id": id, "addresses": [{"email": format!("{}@example.com", "b".repeat(1_000))}]});
    assert!(s.run("account.setSenderAddresses", &long).is_err());
    assert!(s.run("account.edit", &json!({"id": id, "email": format!("{}@example.com", "b".repeat(250))})).is_err());
}

/// The replies that go out once they are turned on are said, and who gets one.
#[test]
fn automatic_replies_turned_on_say_who_gets_one() {
    use mailcraft_model::auto_replies::ExternalAudience;
    let mut s = Session::empty();
    let id = s.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft", "auth": "oauth2"})).unwrap()["id"].as_u64().unwrap();
    s.auto_replies.insert(id, crate::cmd::auto_replies::Known { audience: ExternalAudience::ContactsOnly, ..Default::default() });
    let params = json!({"account": id, "status": "alwaysEnabled"});
    let what = describe(&s, "account.setAutomaticReplies", &params);
    assert!(what.contains("only the people in its contacts get one") && what.contains("internal: the reply it has now"), "{what}");
}

/// A secret a call gives is said to be there, and not shown.
#[test]
fn a_password_isnt_written_in_a_question() {
    let s = session();
    let what = describe(&s, "account.add", &json!({"email": "a@example.org", "password": "hunter2"}));
    assert!(what.contains("a password (not shown)") && !what.contains("hunter2"), "{what}");
}

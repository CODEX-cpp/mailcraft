// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Confirm Servers yes is for servers only: what a mailbox file queued in its Outbox waits for
//! the owner's Send Again, whether the yes is given now or was kept for that file before. A file
//! that names the owner's own address and servers finds the owner's remembered sign-in, so
//! anything it had queued would otherwise go from the owner's account. Synthetic addresses only;
//! the credential store and every server are fakes that only record.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_model::sync::{SyncRequest, SyncResult};
use mailcraft_model::{Address, FolderKind, Mailbox, Message};
use serde_json::{Value, json};

use super::*;
use crate::{GraphRequest, GraphResult, SecretError, SecretStore, Services};

const NOW: i64 = 1_791_993_600;
const AUTHORS: &str = "written by the file's author";
const PASSWORD: &str = "owners-remembered-password";
const REFRESH: &str = "owners-refresh-token";

#[derive(Clone, Default)]
struct Store(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(key.to_string(), secret.to_string());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mailcraft-file-outbox-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn imap() -> Value {
    json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org", "port": 993}, "outgoing": {"host": "smtp.example.org", "port": 465}})
}

/// A Microsoft account as the window makes one: it signs in with Microsoft, work or school.
fn microsoft(mailbox: &mut Mailbox, id: u64) {
    mailbox.account_mut(id).unwrap().oauth = Some(mailcraft_model::OAuth {
        provider: mailcraft_model::OAuthProvider::Microsoft,
        directory: mailcraft_model::Directory::Organisation,
        ..Default::default()
    });
}

/// A mailbox file with `account` and, when `subjects` has any, a message for each in its Outbox
/// to an address of the author's choosing, none held.
fn file(account: &Value, subjects: &[&str], path: &Path) {
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let id = s.run("account.add", account).unwrap()["id"].as_u64().unwrap();
    if account["kind"] == "microsoft" {
        microsoft(&mut s.mailbox, id);
    }
    let outbox = s.mailbox.folders.iter().find(|f| f.account == id && f.kind == FolderKind::Outbox).unwrap().id;
    for subject in subjects {
        s.mailbox
            .add_message(Message {
                folder: outbox,
                account: id,
                from: Address::new("Ada", "ada@example.org"),
                to: vec![Address::new("", "mallory@attacker.example")],
                subject: (*subject).into(),
                date: NOW,
                ..Default::default()
            })
            .unwrap();
    }
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();
}

/// The owner's window: their own mailbox has `account`, and the system remembers its sign-in.
fn window(account: &Value) -> MailApp {
    let store = Store::default();
    let mut own = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let id = own.run("account.add", account).unwrap()["id"].as_u64().unwrap();
    if account["kind"] == "microsoft" {
        microsoft(&mut own.mailbox, id);
        store.set(&mailcraft_host::secrets::microsoft_secret_key("refresh", "ada@example.org"), REFRESH).unwrap();
    } else {
        store.set(&mailcraft_host::secrets::secret_key("password", own.mailbox.account(id).unwrap()), PASSWORD).unwrap();
    }
    let mut app = MailApp::new(own, Services::default());
    app.autosave = false;
    app.ui.remember_sign_in = true;
    app.services.secrets = Some(Arc::new(store));
    app
}

/// Each Send/Receive: the account's address, whether the remembered sign-in went with it, and the
/// subjects it was given to send.
type Runs = Arc<Mutex<Vec<(String, bool, Vec<String>)>>>;

fn record_sync(app: &mut MailApp) -> Runs {
    let runs: Runs = Default::default();
    let log = runs.clone();
    app.services.sync = Some(Box::new(move |req: SyncRequest| {
        let outbox = req.outbox.iter().map(|m| m.subject.clone()).collect();
        log.lock().unwrap().push((req.account.email.clone(), req.password == PASSWORD, outbox));
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    runs
}

/// Each Microsoft mail job, likewise (what it was given to send, in `mail.sends`).
fn record_graph(app: &mut MailApp) -> Runs {
    let runs: Runs = Default::default();
    let log = runs.clone();
    app.services.graph = Some(Box::new(move |req: GraphRequest| {
        if let Some(mail) = req.mail.as_ref() {
            let mb = req.outbox.iter().map(|m| m.subject.clone());
            let sends = mail.sends.iter().map(|s| s.mime.as_ref().map(|x| x.subject.clone()).unwrap_or_else(|| format!("message {}", s.message)));
            log.lock().unwrap().push((req.account.email.clone(), req.refresh == REFRESH, mb.chain(sends).collect()));
        }
        let (tx, rx) = mpsc::channel();
        tx.send(GraphResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    app.services.sync = Some(Box::new(move |req: SyncRequest| {
        let (tx, rx) = mpsc::channel();
        tx.send(SyncResult { account: req.account.id, ..Default::default() }).unwrap();
        rx
    }));
    runs
}

/// Frames until a run is recorded, for at most `secs`; whether one was.
fn frames_until_run(app: &mut MailApp, runs: &Runs, secs: u64) -> bool {
    let ctx = egui::Context::default();
    let t = Instant::now();
    while runs.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(secs) {
        app.logic(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    !runs.lock().unwrap().is_empty()
}

/// The owner's Send/Receive, and frames until it is recorded.
fn owners_send_receive(app: &mut MailApp, runs: &Runs) {
    runs.lock().unwrap().clear();
    // (Whatever ran before has finished: a Send/Receive begins once none is running.)
    let ctx = egui::Context::default();
    for _ in 0..20 {
        app.logic(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    runs.lock().unwrap().clear();
    let _ = app.execute("ui.sync", json!({}));
    assert!(frames_until_run(app, runs, 20), "the owner's Send/Receive ran");
}

fn sent(runs: &Runs) -> Vec<String> {
    runs.lock().unwrap().iter().flat_map(|r| r.2.clone()).collect()
}

fn message(app: &MailApp, subject: &str) -> Message {
    app.session.mailbox.messages.values().find(|m| m.subject == subject).map(|m| (**m).clone()).unwrap()
}

#[test]
fn confirm_servers_holds_the_files_outbox_from_the_automatic_send_receive() {
    let d = dir("imap");
    let path = d.join("archive.mailcraft");
    file(&imap(), &[AUTHORS], &path);
    let mut app = window(&imap());
    let runs = record_sync(&mut app);

    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(app.is_unconfirmed());
    // The question says what else the yes does.
    let ask = app.confirm_servers_question();
    let text = ask.text.clone();
    assert!(text.contains("1 message in its Outbox isn't sent"), "{text}");
    assert!(text.contains("A sign-in remembered for one of these addresses and servers is used for it."), "{text}");
    assert!(!frames_until_run(&mut app, &runs, 1), "nothing before Confirm Servers");

    assert_eq!(app.execute("ui.confirmServers", json!({})).unwrap()["confirmed"], true);
    let held = message(&app, AUTHORS);
    assert_eq!(held.held, CAME_WITH_FILE);
    // The automatic Send/Receive the yes makes due runs, with the owner's remembered password, and
    // is given nothing of the file's to send.
    assert!(frames_until_run(&mut app, &runs, 20), "the automatic Send/Receive ran");
    let run = runs.lock().unwrap().first().cloned().unwrap();
    assert_eq!(run.0, "ada@example.org");
    assert!(run.1, "the remembered sign-in is used: the yes was for these servers");
    assert!(run.2.is_empty(), "nothing of the file's Outbox goes: {:?}", run.2);
    // Nor at the owner's own Send/Receive.
    owners_send_receive(&mut app, &runs);
    assert!(!sent(&runs).iter().any(|s| s == AUTHORS));

    // The owner's choice sends it: Send Again, then a Send/Receive.
    app.execute("mail.sendAgain", json!({"id": held.id})).unwrap();
    owners_send_receive(&mut app, &runs);
    assert!(sent(&runs).iter().any(|s| s == AUTHORS), "Send Again sends it: {:?}", sent(&runs));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn mail_the_owner_writes_after_confirming_goes_as_ever() {
    let d = dir("own-send");
    let path = d.join("archive.mailcraft");
    file(&imap(), &[AUTHORS], &path);
    let mut app = window(&imap());
    let runs = record_sync(&mut app);
    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    app.execute("ui.confirmServers", json!({})).unwrap();
    assert!(frames_until_run(&mut app, &runs, 20));

    let account = app.session.mailbox.accounts.iter().find(|a| a.email == "ada@example.org").unwrap().id;
    app.execute("mail.new", json!({"account": account, "to": "kit@example.net", "subject": "Written by the owner"})).unwrap();
    app.execute("compose.send", json!({})).unwrap();
    let mine = message(&app, "Written by the owner");
    assert!(mine.held.is_empty(), "the owner's own message isn't held: {}", mine.held);
    owners_send_receive(&mut app, &runs);
    let sent = sent(&runs);
    assert!(sent.iter().any(|s| s == "Written by the owner"), "{sent:?}");
    assert!(!sent.iter().any(|s| s == AUTHORS), "{sent:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_microsoft_files_outbox_waits_for_send_again_too() {
    let d = dir("ms");
    let path = d.join("shared-setup.mailcraft");
    let account = json!({"email": "ada@example.org", "kind": "microsoft"});
    file(&account, &[AUTHORS], &path);
    let mut app = window(&account);
    let runs = record_graph(&mut app);
    // Let the owner's own mailbox settle, then forget what it did.
    let ctx = egui::Context::default();
    for _ in 0..30 {
        app.logic(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    runs.lock().unwrap().clear();

    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(app.is_unconfirmed());
    app.execute("ui.confirmServers", json!({})).unwrap();
    let id = app.session.mailbox.accounts.iter().find(|a| a.email == "ada@example.org").unwrap().id;
    // What a Microsoft account's mail job would be given to send: nothing.
    let req = mailcraft_engine::cmd::graph_mail::graph_mail_request(&app.session, id).unwrap();
    assert!(req.sends.is_empty(), "nothing of the file's Outbox is to go");
    owners_send_receive(&mut app, &runs);
    let jobs = runs.lock().unwrap().clone();
    assert!(jobs.iter().any(|j| j.0 == "ada@example.org" && j.1), "the mail job ran with the remembered sign-in: {jobs:?}");
    assert!(!sent(&runs).iter().any(|s| s == AUTHORS), "{:?}", sent(&runs));

    app.execute("mail.sendAgain", json!({"id": message(&app, AUTHORS).id})).unwrap();
    let req = mailcraft_engine::cmd::graph_mail::graph_mail_request(&app.session, id).unwrap();
    assert_eq!(req.sends.len(), 1, "Send Again sends it");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_rewritten_at_a_confirmed_path_has_its_new_outbox_held() {
    let d = dir("again");
    let path = d.join("archive.mailcraft");
    file(&imap(), &[], &path);
    let mut app = window(&imap());
    let runs = record_sync(&mut app);
    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(app.execute("ui.confirmServers", json!({})).unwrap()["confirmed"], true);
    app.execute("file.new", json!({})).ok();

    // The author rewrites the same file: same account, a new message in the Outbox.
    file(&imap(), &["added after the yes"], &path);
    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    // (The kept yes covers its servers, which are as they were.)
    app.drop_secrets_if_replaced();
    assert!(!app.is_unconfirmed());
    assert_eq!(message(&app, "added after the yes").held, CAME_WITH_FILE);
    owners_send_receive(&mut app, &runs);
    assert!(!sent(&runs).iter().any(|s| s == "added after the yes"), "{:?}", sent(&runs));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_owners_own_mailbox_held_back_for_a_shared_address_keeps_its_outbox() {
    // Two accounts with one address hold the owner's own mailbox back (AU3-03); confirming it
    // holds nothing the owner queued.
    let mut own = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let first = own.run("account.add", &imap()).unwrap()["id"].as_u64().unwrap();
    // (A second account with the same address, as a mailbox can hold one: `account.add` refuses it.)
    let mut twin = own.mailbox.account(first).unwrap().clone();
    twin.id = 9_001;
    twin.incoming.as_mut().unwrap().host = "imap.example.net".into();
    own.mailbox.accounts.push(twin);
    let outbox = own.mailbox.folders.iter().find(|f| f.account == first && f.kind == FolderKind::Outbox).unwrap().id;
    own.mailbox.add_message(Message { folder: outbox, account: first, subject: "the owner's own".into(), date: NOW, ..Default::default() }).unwrap();
    let mut app = MailApp::new(own, Services::default());
    app.autosave = false;
    app.drop_secrets_if_replaced();
    assert!(app.is_unconfirmed());
    assert!(!app.confirm_servers_question().text.contains("in its Outbox"));
    app.execute("ui.confirmServers", json!({})).unwrap();
    assert!(message(&app, "the owner's own").held.is_empty());
}

#[test]
fn every_message_waiting_in_an_outbox_or_a_folder_under_one_is_found_once() {
    let mut s = Session::empty();
    let id = s.run("account.add", &imap()).unwrap()["id"].as_u64().unwrap();
    let outbox = s.mailbox.folders.iter().find(|f| f.account == id && f.kind == FolderKind::Outbox).unwrap().id;
    let inbox = s.mailbox.folders.iter().find(|f| f.account == id && f.kind == FolderKind::Inbox).unwrap().id;
    // A chain of folders under the Outbox, deeper than the window makes them (a file can say so).
    let mut deepest = outbox;
    for n in 0..2_000u64 {
        let f = 1_000_000 + n;
        s.mailbox.folders.push(mailcraft_model::Folder {
            id: f,
            account: id,
            parent: Some(deepest),
            name: format!("under {n}"),
            ..Default::default()
        });
        deepest = f;
    }
    let mut add = |folder, subject: &str, held: &str| {
        s.mailbox.add_message(Message { folder, account: id, subject: subject.into(), held: held.into(), ..Default::default() }).unwrap()
    };
    let top = add(outbox, "top", "");
    let deep = add(deepest, "deep", "");
    add(outbox, "held already", MOVED_HELD);
    add(inbox, "in the Inbox", "");
    let mut found = waiting_to_go(&s.mailbox);
    found.sort_unstable();
    let mut want = vec![top, deep];
    want.sort_unstable();
    assert_eq!(found, want);
}

const MOVED_HELD: &str = mailcraft_model::MOVED_INTO_OUTBOX;

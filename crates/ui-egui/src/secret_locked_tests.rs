// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A credential store that can't be used while its entries are to go (#3186): a name leaves the
//! settings only when the store has shown its entry is gone, the owner is told, a try the owner
//! asks for deletes what was kept, nothing is deleted by itself (a sign-in remembered again would
//! go), and a prompt that was dismissed doesn't come back for every name.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_host::SecretError;
use serde_json::json;

use crate::dialogs::Dialog;
use crate::{MailApp, SecretStore, Services, StoreTrouble};

const NOW: i64 = 1_791_993_600;
/// Noted for a mailbox that isn't the open one, for a calendar, and for an account here.
const NOTED: [&str; 3] = ["calendar:7:cal.example", "password:avery@mail.example|imap=old", "password:kit@mail.example"];
const SECRET: &str = "invented-secret";

#[derive(Default)]
struct Inner {
    entries: BTreeMap<String, String>,
    /// Every question fails this way, and is a prompt dismissed (or a store not answering).
    broken: Option<StoreTrouble>,
    /// These entries fail with trouble of their own, as macOS has it.
    bad: Vec<&'static str>,
    /// Whether the store can say it is shut (macOS can't).
    tells: bool,
    /// This entry can't be deleted, nor read back, and the store has no trouble to tell.
    refuses: Option<&'static str>,
    trouble: Option<StoreTrouble>,
    /// The names asked about while the store was broken.
    prompts: Vec<String>,
    threads: Vec<ThreadId>,
    /// A delete off this thread, the window's, waits here: a prompt nobody has answered yet.
    prompt: Option<(ThreadId, Arc<Mutex<()>>)>,
}

/// A store in memory, as the system's own answers.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<Inner>>);

impl Store {
    fn asked<T>(&self, key: &str, answer: impl FnOnce(&mut Inner) -> T) -> Result<T, SecretError> {
        let mut inner = self.0.lock().unwrap();
        inner.threads.push(std::thread::current().id());
        if let Some(trouble) = inner.broken {
            inner.trouble = Some(trouble);
            inner.prompts.push(key.to_string());
            return Err(SecretError::Refused);
        }
        if inner.bad.contains(&key) {
            inner.trouble = Some(StoreTrouble::Unavailable);
            inner.prompts.push(key.to_string());
            return Err(SecretError::Refused);
        }
        Ok(answer(&mut inner))
    }
    fn breaks(&self, trouble: Option<StoreTrouble>) {
        self.0.lock().unwrap().broken = trouble;
    }
    fn names(&self) -> Vec<String> {
        self.0.lock().unwrap().entries.keys().cloned().collect()
    }
    fn prompted(&self) -> usize {
        let prompts = std::mem::take(&mut self.0.lock().unwrap().prompts);
        prompts.iter().collect::<std::collections::BTreeSet<_>>().len()
    }
}

impl SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.asked(key, |s| if s.refuses == Some(key) { None } else { s.entries.get(key).cloned() }).ok().flatten()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), SecretError> {
        self.asked(key, |s| s.entries.insert(key.into(), secret.into())).map(|_| ())
    }
    fn delete(&self, key: &str) {
        let _ = self.remove(key);
    }
    fn remove(&self, key: &str) -> Result<(), SecretError> {
        let prompt = self.0.lock().unwrap().prompt.clone();
        if let Some((window, answer)) = prompt
            && std::thread::current().id() != window
        {
            drop(answer.lock());
        }
        self.asked(key, |s| {
            if s.refuses == Some(key) {
                return Err(SecretError::Refused);
            }
            s.entries.remove(key);
            Ok(())
        })?
    }
    fn shut(&self) -> bool {
        let inner = self.0.lock().unwrap();
        inner.tells && inner.broken.is_some()
    }
    fn take_trouble(&self) -> Option<StoreTrouble> {
        self.0.lock().unwrap().trouble.take()
    }
}

/// A host whose files are all gone.
struct Host;

impl crate::data_removal::DataWipe for Host {
    fn erase(&self, _: Option<&std::path::Path>) -> crate::data_removal::WipeReport {
        Default::default()
    }
}

const FINGERPRINT: &str = "b218eb030c441424207aa6c010c35688f1ada5a2";

fn imported_key() -> crate::own_keys::ImportedKey {
    crate::own_keys::ImportedKey {
        format: mailcraft_model::digital_signature::SignatureFormat::OpenPgp,
        fingerprint: FINGERPRINT.into(),
        name: "Carol Example <carol@example.org>".into(),
        addresses: vec!["carol@example.org".into()],
        not_after: 0,
        store_key: format!("key:openpgp:{FINGERPRINT}"),
        can_sign: true,
    }
}

/// A window with [`NOTED`] remembered, over `store`, which holds them.
fn app(store: &Store) -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.ui.sign_ins_bound = true;
    a.ui.remember_sign_in = true;
    a.ui.remembered_keys = NOTED.map(String::from).to_vec();
    store.0.lock().unwrap().tells = true;
    store.0.lock().unwrap().entries = NOTED.iter().map(|k| (k.to_string(), SECRET.to_string())).collect();
    a.services.secrets = Some(Arc::new(store.clone()));
    a
}

/// The next start with `a`'s settings.
fn next_start(a: &MailApp, store: &Store) -> MailApp {
    let mut b = app(&Store::default());
    b.ui = serde_json::from_str(&serde_json::to_string(&a.ui).unwrap()).unwrap();
    b.services.secrets = Some(Arc::new(store.clone()));
    b
}

fn turn(a: &mut MailApp, on: bool) {
    a.execute("ui.rememberSignIn", json!({"value": on})).unwrap();
}

fn noted(a: &MailApp, key: &str) -> bool {
    a.ui.remembered_keys.iter().any(|k| k == key)
}

fn said(a: &MailApp) -> String {
    a.status_msg.as_ref().map(|(text, _)| text.clone()).unwrap_or_default()
}

#[test]
fn turning_remembering_off_with_the_store_locked_keeps_the_names_and_says_so() {
    for trouble in [StoreTrouble::Locked, StoreTrouble::Unavailable] {
        let store = Store::default();
        let mut a = app(&store);
        store.breaks(Some(trouble));
        turn(&mut a, false);
        assert!(NOTED.iter().all(|k| noted(&a, k)), "{trouble:?}: {:?}", a.ui.remembered_keys);
        assert!(said(&a).contains("may still be in the system's credential store"), "{trouble:?}: {}", said(&a));
        assert_eq!(store.prompted(), 1, "one prompt dismissed is one");
        // Not asked again by itself, and what was said isn't talked over by another line.
        let told = said(&a);
        for _ in 0..5 {
            a.secrets_tick();
            a.check_secret_store();
        }
        assert_eq!((store.prompted(), said(&a)), (0, told));
        let settings = serde_json::to_string(&a.ui).unwrap();
        assert!(!settings.contains(SECRET));
        let told = a.kept_notice();
        assert!(told.is_some(), "kept in sight in the options");

        // Unlocked, and turned off again: all of it goes, whichever mailbox it was for.
        store.breaks(None);
        turn(&mut a, false);
        assert!(store.names().is_empty() && a.ui.remembered_keys.is_empty(), "{:?}", a.ui.remembered_keys);
    }
}

/// A locked store that can't say so: the second dismissed prompt is the last.
#[test]
fn a_store_that_cant_say_it_is_shut_is_given_up_at_the_second_failure() {
    let store = Store::default();
    let mut a = app(&store);
    store.0.lock().unwrap().tells = false;
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    assert_eq!(store.prompted(), 2);
    assert!(NOTED.iter().all(|k| noted(&a, k)));
}

/// What stayed is said at the next start too, and nothing is deleted by itself: a sign-in the
/// owner has remembered again stays in the store.
#[test]
fn the_next_start_deletes_nothing_by_itself_and_a_sign_in_remembered_again_stays() {
    let store = Store::default();
    let mut a = app(&store);
    let account =
        a.execute("account.add", json!({"email": "kit@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    a.remember("password", account, "invented-old");
    let key = MailApp::secret_key("password", a.session.mailbox.account(account).unwrap());
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    let mut b = next_start(&a, &store);
    b.session.replace_mailbox(a.session.mailbox.clone(), None);
    store.breaks(None);
    store.0.lock().unwrap().threads.clear();
    let wait = |b: &mut MailApp| {
        for _ in 0..20 {
            b.secrets_tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut b);
    assert!(store.0.lock().unwrap().threads.is_empty(), "the store was asked by itself");
    assert!(b.kept_notice().is_some());
    turn(&mut b, true);
    assert!(b.kept_notice().is_none());
    wait(&mut b);
    b.remember("password", account, "invented-new");
    wait(&mut b);
    assert_eq!(store.get(&key).as_deref(), Some("invented-new"));
    assert!(noted(&b, &key) && NOTED.iter().all(|k| noted(&b, k)));
    // Off again, with the store working: all of it goes.
    turn(&mut b, false);
    assert!(store.names().is_empty() && b.ui.remembered_keys.is_empty() && b.kept_notice().is_none());
}

/// Entries that fail for their own sake hold nothing else back: one in the same try, more by the next.
#[test]
fn an_entry_that_always_fails_doesnt_keep_the_others() {
    let store = Store::default();
    let mut a = app(&store);
    store.0.lock().unwrap().bad = vec![NOTED[0]];
    turn(&mut a, false);
    assert_eq!(store.names(), [NOTED[0]]);
    assert_eq!(a.ui.remembered_keys, [NOTED[0]]);
    assert!(said(&a).starts_with("Some remembered sign-ins may still be"), "{}", said(&a));

    let store = Store::default();
    let mut a = app(&store);
    store.0.lock().unwrap().bad = vec![NOTED[0], NOTED[1]];
    turn(&mut a, false);
    assert_eq!(store.names(), NOTED, "given up at the second");
    turn(&mut a, false);
    assert_eq!(store.names(), [NOTED[0], NOTED[1]]);
}

/// Names tried and never noted (written by an old version, read by none) are kept and told of.
#[test]
fn an_entry_never_noted_is_kept_track_of_when_the_store_couldnt_say() {
    let store = Store::default();
    let mut a = app(&store);
    a.ui.remembered_keys.clear();
    let account =
        a.execute("account.add", json!({"email": "kit@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let key = MailApp::secret_key("password", a.session.mailbox.account(account).unwrap());
    store.set(&key, SECRET).unwrap();
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    assert!(noted(&a, &key) && a.kept_notice().is_some());
    // With another mailbox open, and the store working.
    a.session.replace_mailbox(mailcraft_model::Mailbox::with_local_account("", ""), None);
    store.breaks(None);
    turn(&mut a, false);
    assert!(store.get(&key).is_none() && a.ui.remembered_keys.is_empty());
}

/// What the store said of itself is over once it works.
#[test]
fn trouble_that_is_over_is_not_said_any_more() {
    let store = Store::default();
    let mut a = app(&store);
    a.secrets_trouble = Some(StoreTrouble::Locked);
    turn(&mut a, false);
    assert_eq!(a.secrets_trouble, None);

    a.execute("account.add", json!({"email": "kit@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap();
    a.secrets_trouble = Some(StoreTrouble::Locked);
    turn(&mut a, true);
    let started = Instant::now();
    while a.secrets_trouble.is_some() && started.elapsed() < Duration::from_secs(5) {
        a.secrets_tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(a.secrets_trouble, None);
}

#[test]
fn removing_all_data_deletes_what_was_kept_and_lists_what_a_locked_store_holds() {
    let store = Store::default();
    let mut a = app(&store);
    a.services.data_wipe = Some(Box::new(Host));
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    store.breaks(None);
    a.execute("ui.removeAllData", json!({})).unwrap();
    assert!(store.names().is_empty(), "{:?}", store.names());

    // Locked, by the call that waits and by hand: every noted name is listed, and no other.
    for by_hand in [false, true] {
        let store = Store::default();
        let mut a = app(&store);
        a.services.data_wipe = Some(Box::new(Host));
        a.ui.imported_keys = vec![imported_key()];
        store.breaks(Some(StoreTrouble::Locked));
        if by_hand {
            a.run("ui.removeAllData", json!({"confirmed": true})).unwrap();
            let started = Instant::now();
            while a.data_removal.is_some() && started.elapsed() < Duration::from_secs(10) {
                a.poll_data_removal();
                std::thread::sleep(Duration::from_millis(2));
            }
        } else {
            a.execute("ui.removeAllData", json!({})).unwrap();
        }
        let Some(Dialog::Report { lines, .. }) = &a.dialog else { panic!("no report") };
        let lines = lines.join("\n");
        assert!(NOTED.iter().all(|k| lines.contains(k)), "{lines}");
        assert_eq!(lines.matches("credential store: ").count(), NOTED.len() + 2, "{lines}");
        assert!(lines.contains("look for entries named MailCraft"), "{lines}");
        assert_eq!(store.prompted(), 1, "one prompt for the private key and the sign-ins together");
    }
}

/// An error about one entry alone: its name stays, though nothing comes back for it, and the
/// others go.
#[test]
fn an_entry_the_store_wont_delete_keeps_its_name_and_the_others_go() {
    let store = Store::default();
    let mut a = app(&store);
    store.0.lock().unwrap().refuses = Some(NOTED[1]);
    turn(&mut a, false);
    assert_eq!(a.ui.remembered_keys, [NOTED[1]]);
    assert_eq!(store.names(), [NOTED[1]]);
    assert!(said(&a).contains("may still be"), "{}", said(&a));
}

/// Trouble from before, with the store working by now, holds nothing back.
#[test]
fn a_working_store_loses_everything_at_once_and_is_left_alone_afterwards() {
    let store = Store::default();
    let mut a = app(&store);
    store.0.lock().unwrap().trouble = Some(StoreTrouble::Locked);
    turn(&mut a, false);
    assert!(store.names().is_empty() && a.ui.remembered_keys.is_empty());
    assert!(!said(&a).contains("still be"), "{}", said(&a));
    let mut b = next_start(&a, &store);
    store.0.lock().unwrap().threads.clear();
    for _ in 0..5 {
        b.secrets_tick();
    }
    std::thread::sleep(Duration::from_millis(20));
    assert!(store.0.lock().unwrap().threads.is_empty(), "asked with nothing noted");
}

#[test]
fn an_imported_private_key_a_locked_store_holds_stays_listed() {
    let store = Store::default();
    let mut a = app(&store);
    let (key, fingerprint) = (imported_key(), FINGERPRINT);
    store.set(&key.store_key, SECRET).unwrap();
    a.ui.imported_keys = vec![key.clone()];
    store.breaks(Some(StoreTrouble::Locked));
    let refused = a.run("ui.removePrivateKey", json!({"fingerprint": fingerprint, "confirmed": true})).unwrap_err();
    assert!(refused.contains("couldn't be removed"), "{refused}");
    assert_eq!(a.ui.imported_keys, std::slice::from_ref(&key));
    store.breaks(None);
    a.run("ui.removePrivateKey", json!({"fingerprint": fingerprint, "confirmed": true})).unwrap();
    assert!(a.ui.imported_keys.is_empty() && !store.names().iter().any(|k| k.starts_with("key:")));
}

/// An account's entry the store finds nothing of without showing it gone (KeePassXC, locked): the
/// name stays when the account is removed, as it does when remembering is turned off.
#[test]
fn removing_an_account_keeps_the_name_of_an_entry_not_shown_to_be_gone() {
    let store = Store::default();
    let mut a = app(&store);
    let account =
        a.execute("account.add", json!({"email": "kit@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    a.remember("password", account, SECRET);
    let key = MailApp::secret_key("password", a.session.mailbox.account(account).unwrap());
    store.0.lock().unwrap().refuses = Some(key.clone().leak());
    a.execute("account.remove", json!({"id": account})).unwrap();
    assert!(noted(&a, &key));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_button_beside_the_notice_removes_what_stayed() {
    use egui_kittest::kittest::Queryable as _;
    for theme in ["light", "dark"] {
        let store = Store::default();
        let mut a = app(&store);
        store.breaks(Some(StoreTrouble::Locked));
        turn(&mut a, false);
        a.session.driver.set_auto_sync(false);
        a.execute("ui.theme", json!({"value": theme})).unwrap();
        a.execute("ui.backstage", json!({"value": true, "page": "options"})).unwrap();
        let mut w = egui_kittest::Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size(egui::vec2(1280.0, 3000.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                |ui, a: &mut MailApp| {
                    a.logic(ui.ctx());
                    a.ui(ui);
                },
                a,
            );
        w.run_steps(4);
        if let Ok(dir) = std::env::var("MAILCRAFT_SHOTS_DIR") {
            w.render().unwrap().save(std::path::Path::new(&dir).join(format!("kept-sign-ins-{theme}.png"))).unwrap();
        }
        store.breaks(None);
        w.get_by_label("Remove Sign-ins").click();
        w.run_steps(4);
        assert!(store.names().is_empty() && w.state().ui.remembered_keys.is_empty());
        assert!(w.query_by_label("Remove Sign-ins").is_none());
    }
}

/// A sign-in the owner has remembered again is in the store after a prompt left from the start is
/// answered: nothing that began before may delete it.
#[test]
fn a_sign_in_remembered_again_outlives_a_prompt_from_before() {
    let store = Store::default();
    let mut a = app(&store);
    let account =
        a.execute("account.add", json!({"email": "kit@mail.example", "incoming": {"host": "imap.mail.example"}})).unwrap()["id"].as_u64().unwrap();
    let key = MailApp::secret_key("password", a.session.mailbox.account(account).unwrap());
    let mut b = next_start(&a, &store);
    b.session.replace_mailbox(a.session.mailbox.clone(), None);
    b.ui.remember_sign_in = false;
    b.ui.remembered_keys = vec![key.clone()];
    let answer = Arc::new(Mutex::new(()));
    store.0.lock().unwrap().prompt = Some((std::thread::current().id(), answer.clone()));
    let unanswered = answer.lock().unwrap();
    b.secrets_tick();
    std::thread::sleep(Duration::from_millis(50));
    turn(&mut b, true);
    b.remember("password", account, "invented-new");
    drop(unanswered);
    for _ in 0..20 {
        b.secrets_tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(store.get(&key).as_deref(), Some("invented-new"), "deleted by a try from before");
    assert!(noted(&b, &key));
}

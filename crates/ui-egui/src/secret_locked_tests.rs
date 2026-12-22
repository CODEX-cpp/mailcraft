// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A credential store that can't be used while its entries are to go (#3186): a name leaves the
//! settings only when the store has shown its entry is gone, the owner is told, a later try
//! deletes what was kept, and a prompt that was dismissed doesn't come back for every name.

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
    /// This entry can't be deleted, nor read back, and the store has no trouble to tell.
    refuses: Option<&'static str>,
    trouble: Option<StoreTrouble>,
    /// The names asked about while the store was broken.
    prompts: Vec<String>,
    threads: Vec<ThreadId>,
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
        self.asked(key, |s| {
            if s.refuses == Some(key) {
                return Err(SecretError::Refused);
            }
            s.entries.remove(key);
            Ok(())
        })?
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

/// A window with [`NOTED`] remembered, over `store`, which holds them.
fn app(store: &Store) -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a.ui.sign_ins_bound = true;
    a.ui.remember_sign_in = true;
    a.ui.remembered_keys = NOTED.map(String::from).to_vec();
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

fn said(a: &MailApp) -> String {
    a.status_msg.as_ref().map(|(text, _)| text.clone()).unwrap_or_default()
}

/// Frames until `done`, or for two seconds.
fn frames(a: &mut MailApp, done: impl Fn(&MailApp) -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        a.secrets_tick();
        if done(a) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

#[test]
fn turning_remembering_off_with_the_store_locked_keeps_the_names_and_says_so() {
    for trouble in [StoreTrouble::Locked, StoreTrouble::Unavailable] {
        let store = Store::default();
        let mut a = app(&store);
        store.breaks(Some(trouble));
        turn(&mut a, false);
        assert_eq!(a.ui.remembered_keys, NOTED, "{trouble:?}");
        assert!(said(&a).contains("may still be in it"), "{trouble:?}: {}", said(&a));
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

        // Unlocked, and turned off again: all of it goes, whichever mailbox it was for.
        store.breaks(None);
        turn(&mut a, false);
        assert!(store.names().is_empty() && a.ui.remembered_keys.is_empty(), "{:?}", a.ui.remembered_keys);
    }
}

#[test]
fn the_next_start_deletes_what_was_kept_off_the_windows_thread() {
    let store = Store::default();
    let mut a = app(&store);
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    let mut b = next_start(&a, &store);
    store.breaks(None);
    store.0.lock().unwrap().threads.clear();
    assert!(frames(&mut b, |b| b.ui.remembered_keys.is_empty()), "{:?}", b.ui.remembered_keys);
    assert!(store.names().is_empty());
    let window = std::thread::current().id();
    assert!(store.0.lock().unwrap().threads.iter().all(|t| *t != window), "the window waited on the store");
}

#[test]
fn a_next_start_with_the_store_still_locked_asks_once_and_says_so() {
    let store = Store::default();
    let mut a = app(&store);
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    let mut b = next_start(&a, &store);
    store.prompted();
    assert!(frames(&mut b, |b| said(b).contains("may still be in it")), "{}", said(&b));
    for _ in 0..5 {
        b.secrets_tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(store.prompted(), 1);
    assert_eq!(b.ui.remembered_keys, NOTED);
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
        assert_eq!(lines.matches("credential store: ").count(), NOTED.len() + 1, "{lines}");
        assert!(lines.contains("look for entries named MailCraft"), "{lines}");
        assert_eq!(store.prompted(), 1);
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
    assert!(said(&a).contains("1 remembered sign-in could not be removed"), "{}", said(&a));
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

/// Remembering turned on again before the retry's answers were taken in: no name goes on their word.
#[test]
fn a_retry_overtaken_by_turning_remembering_on_drops_no_name() {
    let store = Store::default();
    let mut a = app(&store);
    store.breaks(Some(StoreTrouble::Locked));
    turn(&mut a, false);
    let mut b = next_start(&a, &store);
    store.breaks(None);
    b.secrets_tick();
    turn(&mut b, true);
    for _ in 0..10 {
        b.secrets_tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(b.ui.remembered_keys, NOTED);
}

#[test]
fn an_imported_private_key_a_locked_store_holds_stays_listed() {
    let store = Store::default();
    let mut a = app(&store);
    let fingerprint = "b218eb030c441424207aa6c010c35688f1ada5a2".to_string();
    let key = crate::own_keys::ImportedKey {
        format: mailcraft_model::digital_signature::SignatureFormat::OpenPgp,
        fingerprint: fingerprint.clone(),
        name: "Carol Example <carol@example.org>".into(),
        addresses: vec!["carol@example.org".into()],
        not_after: 0,
        store_key: format!("key:openpgp:{fingerprint}"),
        can_sign: true,
    };
    store.set(&key.store_key, SECRET).unwrap();
    a.ui.imported_keys = vec![key.clone()];
    store.breaks(Some(StoreTrouble::Locked));
    let refused = a.run("ui.removePrivateKey", json!({"fingerprint": fingerprint, "confirmed": true})).unwrap_err();
    assert!(refused.contains("couldn't be removed"), "{refused}");
    assert_eq!(a.ui.imported_keys, std::slice::from_ref(&key));
    crate::security::forget_imported(&mut a);
    assert_eq!(a.ui.imported_keys, [key]);
    store.breaks(None);
    a.run("ui.removePrivateKey", json!({"fingerprint": fingerprint, "confirmed": true})).unwrap();
    assert!(a.ui.imported_keys.is_empty() && !store.names().iter().any(|k| k.starts_with("key:")));
}

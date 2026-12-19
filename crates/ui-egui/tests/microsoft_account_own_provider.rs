// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A mailbox file's Microsoft account that signs in with an own identity provider, at the owner's
//! own Microsoft address: once the owner confirms the file's servers and the credential store has
//! been read, removing that account hands nobody the owner's remembered Microsoft sign-in, and the
//! owner's remembered sign-in stays. Synthetic values only; every host is a recorder; nothing
//! leaves the process.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_model::{Mailbox, OAuth, OAuthProvider};
use mailcraft_ui_egui::{MailApp, SecretError, SecretStore, Services};
use serde_json::json;

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;
const OWNER_REFRESH: &str = "synthetic-owner-microsoft-refresh";
const AUTHOR_REVOKE: &str = "https://idp.author.example/revoke";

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

/// A folder of its own under the system's temporary one, removed when the test is over.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("mailcraft-ms-own-provider-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What removing the file's account (of `kind`) handed to be revoked, and whether the owner's
/// remembered Microsoft sign-in is still in the store afterwards.
fn remove_the_files_account(kind: &str) -> (Vec<(String, String)>, bool) {
    let dir = Temp::new(kind);
    // The file, as its author made it: an account at the owner's address whose sign-in is an own
    // identity provider's, with the author's revocation address.
    let mut s = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let add = if kind == "microsoft" {
        json!({"email": "ada@example.org", "kind": "microsoft"})
    } else {
        json!({"email": "ada@example.org", "incoming": {"host": "imap.example.org", "port": 993}, "outgoing": {"host": "smtp.example.org", "port": 465}})
    };
    let fid = s.run("account.add", &add).unwrap()["id"].as_u64().unwrap();
    let a = s.mailbox.accounts.iter_mut().find(|a| a.id == fid).unwrap();
    a.oauth = Some(OAuth { provider: OAuthProvider::Custom, client_id: "author-client".into(), revoke: AUTHOR_REVOKE.into(), ..OAuth::default() });
    let path = dir.0.join("from-someone.mailcraft");
    s.run("file.saveAs", &json!({"path": path.to_string_lossy()})).unwrap();

    // The owner's window: their own Microsoft account, its refresh token remembered.
    let store = Store::default();
    let mut own = Session::at(Mailbox::with_local_account("", ""), NOW, 0);
    let own_id = own.run("account.add", &json!({"email": "ada@example.org", "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let owner_key = mailcraft_host::secrets::secret_key("refresh", own.mailbox.account(own_id).unwrap());
    store.set(&owner_key, OWNER_REFRESH).unwrap();
    let mut app = MailApp::new(own, Services::default());
    app.autosave = false;
    app.session.driver.set_auto_sync(false);
    app.ui.remember_sign_in = true;
    app.services.secrets = Some(Arc::new(store.clone()));
    let revoked: Arc<Mutex<Vec<(String, String)>>> = Default::default();
    let log = revoked.clone();
    app.services.revoke_sign_in = Some(Box::new(move |oauth: OAuth, _secret: String, refresh: String| {
        log.lock().unwrap().push((oauth.revoke.clone(), refresh));
    }));

    // File > Open, the owner confirms the servers listed, the background read runs.
    app.execute("file.open", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(app.is_unconfirmed());
    assert_eq!(app.execute("ui.confirmServers", json!({})).unwrap()["confirmed"], true);
    let file_account = app.session.mailbox.accounts.iter().find(|a| a.email == "ada@example.org").unwrap().clone();
    if kind == "microsoft" {
        assert_eq!(file_account.kind, mailcraft_model::AccountKind::Microsoft);
        assert_eq!(file_account.oauth.as_ref().map(|o| o.provider), Some(OAuthProvider::Custom));
    }
    assert_ne!(mailcraft_host::secrets::secret_key("refresh", &file_account), owner_key);
    let ctx = egui::Context::default();
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1500) {
        app.logic(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    // The owner removes the account.
    app.execute("account.remove", json!({"id": file_account.id})).unwrap();
    let revoked = revoked.lock().unwrap().clone();
    (revoked, store.get(&owner_key).as_deref() == Some(OWNER_REFRESH))
}

#[test]
fn removing_a_files_microsoft_account_with_an_own_provider_hands_over_no_microsoft_sign_in() {
    let (revoked, kept) = remove_the_files_account("microsoft");
    assert!(revoked.iter().all(|(_, refresh)| refresh != OWNER_REFRESH), "the owner's Microsoft sign-in was handed to {revoked:?}");
    assert!(kept, "the owner's remembered Microsoft sign-in stays");
}

#[test]
fn removing_a_files_imap_account_with_the_same_settings_hands_over_nothing_either() {
    let (revoked, kept) = remove_the_files_account("imap");
    assert!(revoked.iter().all(|(_, refresh)| refresh != OWNER_REFRESH), "the owner's Microsoft sign-in was handed to {revoked:?}");
    assert!(kept, "the owner's remembered Microsoft sign-in stays");
}

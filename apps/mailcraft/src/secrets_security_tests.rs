// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The OS credential-store backend must wipe fragmented, interrupted refresh writes without
//! touching another account and without echoing credential material in errors. Fake store only.

use std::sync::Arc;

use keyring_core::{CredentialStore, Error, mock};
use mailcraft_host::SecretStore;

use super::os::{self, OsStore};

fn backend() -> (OsStore, Arc<CredentialStore>) {
    let mock: Arc<CredentialStore> = mock::Store::new().unwrap();
    let own = mock.clone();
    (OsStore::with(Box::new(move || Ok(own.clone()))), mock)
}

fn entry(mock: &Arc<CredentialStore>, name: &str) -> keyring_core::Entry {
    mock.build(os::SERVICE, name, None).unwrap()
}

#[test]
fn orphan_pieces_without_completion_marker_are_erased_on_account_cleanup() {
    let (store, mock) = backend();
    let first = "refresh:one@example.org";
    let other = "refresh:two@example.org";
    entry(&mock, &format!("{first}#0")).set_password("partial-token-0").unwrap();
    entry(&mock, &format!("{first}#1")).set_password("partial-token-1").unwrap();
    store.set(other, "other-account-valid-token").unwrap();
    assert!(store.get(first).is_none(), "an incomplete credential is never readable");

    store.delete(first);
    for part in ["0", "1", "n"] {
        assert!(matches!(entry(&mock, &format!("{first}#{part}")).get_password(), Err(Error::NoEntry)));
    }
    assert_eq!(store.get(other).as_deref(), Some("other-account-valid-token"));
}

#[test]
fn underestimated_marker_cannot_leave_an_orphan_part_after_removal() {
    let (store, mock) = backend();
    let first = "refresh:one@example.org";
    entry(&mock, &format!("{first}#n")).set_password("1").unwrap();
    entry(&mock, &format!("{first}#0")).set_password("first").unwrap();
    entry(&mock, &format!("{first}#1")).set_password("stray-secret-part").unwrap();
    store.delete(first);
    for part in ["0", "1", "n"] {
        assert!(matches!(entry(&mock, &format!("{first}#{part}")).get_password(), Err(Error::NoEntry)));
    }
}

#[test]
fn writing_an_empty_secret_deletes_the_old_secret_instead_of_leaving_a_bad_marker() {
    let (store, mock) = backend();
    let key = "refresh:one@example.org";
    store.set(key, "previously-remembered").unwrap();
    assert_eq!(store.get(key).as_deref(), Some("previously-remembered"));
    store.set(key, "").unwrap();
    assert!(store.get(key).is_none());
    for part in ["0", "n"] {
        assert!(matches!(entry(&mock, &format!("{key}#{part}")).get_password(), Err(Error::NoEntry)));
    }
}

#[test]
fn credential_backend_error_must_never_echo_a_private_token() {
    let secret = "audit-refresh-secret-in-platform-error".to_string();
    let attempted = secret.clone();
    let backend = OsStore::with(Box::new(move || Err(Error::PlatformFailure(Box::new(std::io::Error::other(attempted.clone()))))));
    let error = backend.set("refresh:one@example.org", &secret).unwrap_err();
    assert!(!format!("{error:?}").contains(&secret));
    let error = error.to_string();
    assert!(!error.contains(&secret));
    assert!(error.contains("credential store"));
}

/// A locked store is asked once for an entry that is to go, not once for each piece (each could
/// prompt the owner again), and the entry isn't said to be gone; unlocked, it goes (#3186).
#[test]
fn a_locked_store_is_asked_once_and_never_says_an_entry_is_gone() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let mock: Arc<CredentialStore> = mock::Store::new().unwrap();
    let (locked, asked) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicUsize::new(0)));
    let store = {
        let (mock, locked, asked) = (mock.clone(), locked.clone(), asked.clone());
        OsStore::with(Box::new(move || {
            asked.fetch_add(1, Ordering::SeqCst);
            if locked.load(Ordering::SeqCst) { Err(Error::NoStorageAccess(Box::new(std::io::Error::other("dismissed")))) } else { Ok(mock.clone()) }
        }))
    };
    let key = "password:one@example.org";
    entry(&mock, &format!("{key}#n")).set_password("1").unwrap();
    entry(&mock, &format!("{key}#0")).set_password("invented").unwrap();
    assert!(store.remove(key).is_err());
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(store.take_trouble(), Some(mailcraft_host::StoreTrouble::Locked));
    locked.store(false, Ordering::SeqCst);
    assert_eq!(store.remove(key), Ok(()));
    assert!(matches!(entry(&mock, &format!("{key}#0")).get_password(), Err(Error::NoEntry)));
    assert_eq!(store.remove(key), Ok(()), "nothing kept is gone too");
    assert_eq!(store.take_trouble(), None);
}

/// A service may leave what is locked out of a search and answer with success (KeePassXC): finding
/// nothing then doesn't show that an entry is gone, while deleting what was found does (#3186).
#[test]
fn nothing_found_while_the_store_is_shut_is_not_gone() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mock: Arc<CredentialStore> = mock::Store::new().unwrap();
    let shut = Arc::new(AtomicBool::new(true));
    let store = {
        let (mock, shut) = (mock.clone(), shut.clone());
        OsStore::with_shut(Box::new(move || Ok(mock.clone())), Box::new(move || shut.load(Ordering::SeqCst)))
    };
    let key = "password:one@example.org";
    assert!(store.shut() && store.remove(key).is_err());
    assert_eq!(store.take_trouble(), None, "no prompt was dismissed: the others are still tried");
    store.set(key, "invented").unwrap();
    assert_eq!(store.remove(key), Ok(()), "found and deleted, whatever else is locked");
    shut.store(false, Ordering::SeqCst);
    assert_eq!(store.remove(key), Ok(()));
}

#[test]
fn a_locked_or_missing_collection_or_one_that_cant_be_asked_is_never_open() {
    let ask = |collections: Vec<Result<bool, ()>>| os::any_locked(collections, |c| c);
    assert_eq!(ask(vec![Ok(false), Ok(false)]), Ok(false));
    assert_eq!(ask(vec![Ok(false), Ok(true)]), Ok(true));
    assert_eq!(ask(vec![Ok(false), Err(())]), Err(()));
    assert_eq!(ask(Vec::new()), Ok(true), "no database open");
    assert_eq!(ask(vec![Ok(false); 65]), Ok(true), "bounded");
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading the remembered sign-ins off the window's thread (#613).
//!
//! The system's credential store may be locked: asking it then puts its unlock prompt in front of
//! the owner, and the call waits until the prompt is answered (the macOS keychain, GNOME Keyring,
//! KWallet). On the window's own thread that is a window that can't be clicked, scrolled or
//! closed, and a Cancel brings the prompt straight back because the next check asks again.
//!
//! So the window never calls [`SecretStore::get`]. When the mailbox opens, one background thread
//! reads what is remembered for its accounts, and the answers are kept in memory
//! (`MailApp::secret_cache`: what was found; no entry is a miss, a refusal or an answer still to
//! come, which all mean "not ready to sync quietly"). The store is asked again only when the
//! owner acts: Send/Receive is held until it has answered ([`MailApp::hold_for_secrets`]), and a
//! secret written this session goes into the answers as it is written.
//!
//! The one-time moves of secrets filed under their old names, to the names bound to servers
//! (`ui.sign_ins_bound`) and to those that say the user too (`ui.sign_ins_unnamed`), are done by the same
//! thread, since they too read the store.

use std::sync::mpsc;

use serde_json::Value;

use super::{Id, MailApp, SecretStore, StoreTrouble};
use crate::unconfirmed::digest;

/// What one background read of the store brought back.
#[derive(Default)]
pub(crate) struct SecretRead {
    /// Each key asked for, with what was found under it (nothing when it isn't there or the
    /// store refused).
    pub(crate) answers: Vec<(String, Option<String>)>,
    /// The new names of secrets moved from their old names.
    pub(crate) moved: Vec<String>,
    /// The old names nothing is kept under any more.
    pub(crate) left: Vec<String>,
    /// The new names whose old ones have nothing left to move.
    pub(crate) settled: Vec<String>,
    /// Whether the move from the old names was part of it.
    pub(crate) migrated: bool,
    /// Why the store couldn't be used, when it said.
    pub(crate) trouble: Option<StoreTrouble>,
}

/// One key to read, and the old names to move a secret from first, the newest last.
struct Ask {
    key: String,
    old: Vec<String>,
}

/// The reading itself; runs on a thread of its own, and may wait on the store for a long time.
/// `forget`: keys under which nothing is to be kept, removed unread first.
fn read(store: &dyn SecretStore, asks: Vec<Ask>, forget: Vec<String>, migrated: bool) -> SecretRead {
    for key in forget {
        store.delete(&key);
    }
    let (mut answers, mut moved, mut left, mut settled) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    'asks: for Ask { key, old } in asks {
        let moves = !old.is_empty();
        for old in old {
            let Some(secret) = store.get(&old).filter(|s| !s.is_empty()) else { continue };
            match store.set(&key, &secret) {
                Ok(()) => {
                    moved.push(key.clone());
                    if store.remove(&old).is_ok() {
                        left.push(old);
                    }
                }
                Err(_) => {
                    // The store may echo the credential in its error. Keep the old entry and
                    // do not expose or adopt a partially written replacement.
                    log::warn!("couldn't move a remembered sign-in to the operating system's credential store");
                    continue 'asks;
                }
            }
        }
        // (A store that is shut, or in part, may hold what isn't found.)
        if moves && (moved.contains(&key) || store.state() == crate::StoreState::Open) {
            settled.push(key.clone());
        }
        let secret = store.get(&key).filter(|s| !s.is_empty());
        answers.push((key, secret));
    }
    SecretRead { answers, moved, left, settled, migrated, trouble: store.take_trouble() }
}

impl MailApp {
    /// Start reading the store for this mailbox's accounts, unless a read is under way.
    /// `migrate`: move secrets kept under their old names first.
    pub(crate) fn start_secret_read(&mut self, migrate: bool) {
        // (Nothing is read for a mailbox whose servers nobody has confirmed: one from a file, or
        // one where two accounts have the same address, AU3-03.)
        if self.secret_read.is_some() || self.unconfirmed {
            return;
        }
        let Some(store) = self.services.secrets.clone() else { return };
        let mut asks: Vec<Ask> = self
            .session
            .mailbox
            .accounts
            .iter()
            // (A JMAP account's secret is held in memory alone, M6: nothing is read for it, and no
            // password kept under an old name moves to it.)
            .filter(|a| a.kind != mailcraft_model::AccountKind::Jmap)
            .filter(|a| a.goa.is_none())
            .flat_map(|a| {
                // The outgoing server's own password is read only where the account has one
                // (#1089): an account without it never asks the store for a name it can't have.
                let kinds: &[&str] = if a.outgoing_own_sign_in { &["password", "refresh", "smtp"] } else { &["password", "refresh"] };
                kinds.iter().map(|kind| {
                    let kind = *kind;
                    let key = Self::secret_key(kind, a);
                    // (An IMAP account's from before the name said the user is that account's only if
                    // the account is as it was then.)
                    let nameless = mailcraft_host::secrets::nameless_secret_key(kind, a);
                    let as_then = self.ui.sign_ins_unnamed.as_ref().is_some_and(|names| names.contains(&digest(key.as_bytes())));
                    let (nameless, known) = (nameless.clone().filter(|_| as_then), nameless.is_none() || as_then);
                    Ask {
                        key,
                        // (An Exchange server account is newer than the old names: nothing moves to it;
                        // nor to either of two accounts with one address: the old name doesn't say
                        // whose it was, AU3-03.)
                        old: (migrate && known && kind != "smtp" && !self.address_shared(&a.email))
                            .then(|| mailcraft_host::secrets::legacy_secret_key_for(kind, a))
                            .flatten()
                            .into_iter()
                            .chain(nameless)
                            .collect(),
                    }
                })
            })
            .collect();
        // The client secret of an account that signs in with an own identity provider and has one.
        let clients = self
            .session
            .mailbox
            .accounts
            .iter()
            .filter(|a| a.goa.is_none())
            .filter(|a| a.oauth.as_ref().is_some_and(|o| o.has_secret && o.provider == mailcraft_model::OAuthProvider::Custom));
        asks.extend(clients.map(|a| Ask { key: Self::secret_key(mailcraft_host::secrets::OAUTH_CLIENT, a), old: Vec::new() }));
        // What an earlier version filed under a JMAP account's names (a password moved there from
        // its old name, before the filter above) is removed unread, so that none of it stays.
        let forget: Vec<String> = self
            .session
            .mailbox
            .accounts
            .iter()
            .filter(|a| a.kind == mailcraft_model::AccountKind::Jmap)
            .flat_map(|a| ["password", "refresh", "smtp"].map(|kind| Self::secret_key(kind, a)))
            .collect();
        // The addresses of the calendars subscribed to, which may hold a secret (#209): kept like a password.
        let subscribed = self
            .session
            .mailbox
            .calendars
            .iter()
            .filter_map(|c| c.subscription.as_ref().map(|sub| (c.id, sub)))
            .take(mailcraft_model::subscription::MAX_SUBSCRIBED);
        asks.extend(subscribed.map(|(id, sub)| Ask { key: sub.secret_name(id), old: Vec::new() }));
        let (send, receive) = mpsc::channel();
        let job = std::thread::Builder::new().name("secret-read".into()).spawn(move || {
            let _ = send.send(read(&*store, asks, forget, migrate));
        });
        match job {
            Ok(_) => self.secret_read = Some((self.session.openings(), receive)),
            Err(e) => log::warn!("couldn't start reading the credential store: {e}"),
        }
    }

    /// Once, when this version first sees the owner's mailbox: whose entries from before an IMAP
    /// account's name in the store said the user may be moved to the one that does. They were
    /// kept for the accounts as they are at that moment, as far as can be known; for one changed after
    /// that, or whose old name is another's too, nothing says whose the entry is, and the owner is asked.
    fn note_unnamed_sign_ins(&mut self) {
        use mailcraft_host::secrets::nameless_secret_key;
        if self.ui.sign_ins_unnamed.is_some() || self.opening.is_some() || self.services.secrets.is_none() || !self.opened_own_mailbox() {
            return;
        }
        let accounts = &self.session.mailbox.accounts;
        let old = |a: &mailcraft_model::Account| nameless_secret_key("password", a);
        let alone = |a: &&mailcraft_model::Account| old(a).is_some() && accounts.iter().filter(|b| old(b) == old(a)).count() == 1;
        let names = |a: &mailcraft_model::Account| ["password", "refresh"].map(|kind| digest(Self::secret_key(kind, a).as_bytes()));
        self.ui.sign_ins_unnamed = Some(accounts.iter().filter(alone).flat_map(names).collect());
    }

    /// Once a frame: take in what the read brought, and start the read for a mailbox that has
    /// not had one (and again when remembering is switched on).
    pub(crate) fn secrets_tick(&mut self) {
        self.note_unnamed_sign_ins();
        self.poll_dav_forgetting();
        self.poll_secret_read();
        if self.secret_read.is_some() || self.data_removed || self.unconfirmed || self.services.secrets.is_none() {
            return;
        }
        let (opening, remember) = (self.session.openings(), self.ui.remember_sign_in);
        // The mailbox the window started with: secrets kept the old way are filed under its servers.
        let migrate = opening == 0 && !self.ui.sign_ins_bound;
        if (remember || migrate) && self.secrets_asked != Some((opening, remember)) {
            self.secrets_asked = Some((opening, remember));
            self.start_secret_read(migrate);
        }
    }

    pub(crate) fn poll_secret_read(&mut self) {
        let Some((opening, receive)) = &self.secret_read else { return };
        let opening = *opening;
        let brought = match receive.try_recv() {
            Ok(read) => Some(read),
            Err(mpsc::TryRecvError::Empty) => return,
            // The thread ended without an answer (the store panicked): nothing was found.
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        self.secret_read = None;
        let forgotten = std::mem::take(&mut self.read_forgotten);
        // A mailbox took the place of the one it was started for: its accounts are not these.
        if opening == self.session.openings()
            && let Some(brought) = brought
        {
            // (A calendar and contacts server's password is read where it is used. One that a read
            // brings anyway, started before its settings changed, is let go if no account's
            // settings give that name, as a password of the servers' own, any more.)
            let dav_now = self.dav_own_secret_keys();
            let asked = !brought.answers.is_empty();
            for (key, secret) in brought.answers {
                let stale = key.starts_with(mailcraft_host::secrets::DAV_PASSWORD) && !dav_now.contains(&key);
                if let Some(secret) = secret.filter(|_| !stale) {
                    // Noted, as one written here is, so that Remove all data finds it whichever
                    // mailbox is open then (AU3-18).
                    // (Forgotten since: gone, or kept by the store and then noted alone.)
                    let overtaken = forgotten.get(&key);
                    if matches!(overtaken, None | Some(crate::Overtaken::Stayed)) {
                        self.index_secret_key(key.clone());
                    }
                    if overtaken.is_none() {
                        self.secret_cache.insert(key, secret.into());
                    }
                }
            }
            for key in brought.moved {
                self.index_secret_key(key);
            }
            self.ui.remembered_keys.retain(|key| !brought.left.contains(key));
            if let Some(names) = self.ui.sign_ins_unnamed.as_mut().filter(|names| !names.is_empty()) {
                let settled: Vec<String> = brought.settled.iter().map(|key| digest(key.as_bytes())).collect();
                names.retain(|name| !settled.contains(name));
            }
            if brought.migrated {
                self.ui.sign_ins_bound = true;
            }
            if let Some(trouble) = brought.trouble {
                self.note_secret_trouble(trouble);
            } else if asked {
                // (The store answers: what it said before is over.)
                self.secrets_trouble = None;
            }
        }
        // The Send/Receive the owner pressed while it was out goes on, with the answer in.
        for (mut p, asked_for) in std::mem::take(&mut self.sync_after_secrets) {
            let account = mailcraft_engine::p::u64(&p, "account").unwrap_or_default();
            if p.get("smtpPassword").is_some() && !self.still_asked_for(account, asked_for.as_deref()) {
                self.status(crate::of_the_mailbox::changed_since());
                continue;
            }
            if let Some(object) = p.as_object_mut() {
                object.insert("secretsAsked".into(), Value::Bool(true));
            }
            if let Err(e) = self.start_sync(&p) {
                self.status(e);
            }
        }
    }

    /// Whether the store could still say something about what the account needs to sign in that
    /// this session doesn't have: remembered sign-ins are on, and neither memory nor the answers
    /// so far hold its secret.
    pub(crate) fn store_may_know(&self, account: Id) -> bool {
        if !self.ui.remember_sign_in || self.services.secrets.is_none() {
            return false;
        }
        let account = self.session.mailbox.owner_of(account).map_or(account, |owner| owner.id);
        let Some(a) = self.session.mailbox.account(account) else { return false };
        // (A JMAP account's secret is never with the store; an Exchange server account's is, under
        // the name that holds its server's address and its user name, #252.)
        if a.kind == mailcraft_model::AccountKind::Jmap || a.goa.is_some() {
            return false;
        }
        if let Some(oauth) = &a.oauth {
            let kept = self.tokens.get(&account).or(self.graph_tokens.get(&account)).is_some_and(|t| !t.refresh.is_empty());
            // An own provider's client secret is asked for too: a refresh token alone can't be used.
            let client_missing = oauth.provider == mailcraft_model::OAuthProvider::Custom
                && oauth.has_secret
                && !self.client_secrets.contains_key(&account)
                && !self.secret_cache.contains_key(&Self::secret_key(mailcraft_host::secrets::OAUTH_CLIENT, a));
            client_missing || !kept && !self.secret_cache.contains_key(&Self::secret_key("refresh", a))
        } else {
            !self.passwords.contains_key(&account) && !self.secret_cache.contains_key(&Self::secret_key("password", a))
        }
    }

    /// Send/Receive started by the owner: when the store might know a sign-in nothing here has,
    /// ask it again (this is the owner's act: a locked store may ask to be unlocked) and hold the
    /// run until it has answered. Gives whether the run was held.
    pub(crate) fn hold_for_secrets(&mut self, p: &Value) -> bool {
        if p.get("secretsAsked").and_then(Value::as_bool).unwrap_or(false) || p.get("password").is_some() {
            return false;
        }
        let accounts = match mailcraft_engine::p::u64(p, "account") {
            Some(account) => vec![account],
            None => self.server_accounts(),
        };
        if !accounts.into_iter().any(|a| self.store_may_know(a)) {
            return false;
        }
        self.start_secret_read(false);
        // (Few: a button pressed again and again holds one run, not a queue of them.)
        if self.secret_read.is_none() || self.sync_after_secrets.len() >= 4 {
            return false;
        }
        let asked_for = mailcraft_engine::p::u64(p, "account").and_then(|a| self.session.mailbox.account(a)).cloned().map(Box::new);
        self.sync_after_secrets.push((p.clone(), asked_for));
        true
    }
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which sign-ins an Exchange server took since the program started, and so when a refusal is
//! worth one more try (#2325).
//!
//! Behind a load balancer one of several servers may answer 401 to a password that the others take.
//! Taken for a wrong password, that one answer has the window forget it and ask. So a refusal of a
//! sign-in this server took before is tried once more, on a new connection, before it counts.
//!
//! **Nobody is locked out by it.** Directories lock an account after a few refusals in a row, and a
//! sign-in that is taken sets their count back:
//! - A password that was never taken, or was refused since, is never tried again. A changed one is
//!   another password here, and starts with nothing.
//! - A password that really is refused now goes out once more than it did, in all: every run of every
//!   account with the same server, user name and password shares that one try. A run refused while
//!   another tries, or by an answer older than that try, sends nothing and forgets nothing: it
//!   ends as one that couldn't reach the server.
//! - The next try needs a sign-in taken after the last one, and after every refusal since: what the
//!   last try itself was answered will do, unless another run was refused meanwhile. A request
//!   whose answer comes little by little is taken when the answer begins. With Basic, a server may
//!   take a sign-in from memory without asking its directory, so there it is
//!   [`MOST_BASIC_TRIES`] in half an hour too, whatever was taken in between.
//! - It never goes where the sign-in wasn't taken: another server, another address of this one, or
//!   one that shows another certificate than the connection did that the sign-in was taken on.
//!
//! What is kept is a number made of the server, the user name and the password with a key of this run
//! of the program, in memory alone: neither the password nor the name can be read from it, and
//! nothing here can be printed.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often one password sent with Basic is tried once more in [`BASIC_WINDOW`]: with the refusal
/// that then counts, three refusals at most.
const MOST_BASIC_TRIES: usize = 2;
const BASIC_WINDOW: Duration = Duration::from_secs(30 * 60);

/// The most sign-ins kept, and addresses for each: far more than anybody has.
const MOST_KNOWN: usize = 256;
const MOST_ADDRESSES: usize = 16;

/// The sign-ins of this run of the program.
pub(crate) fn of_this_run() -> Arc<SignIns> {
    static KNOWN: LazyLock<Arc<SignIns>> = LazyLock::new(Arc::default);
    KNOWN.clone()
}

/// One request with a sign-in, as it goes out.
#[derive(Clone)]
pub(crate) struct Asked {
    /// The server, the user name and the password.
    sign_in: u64,
    /// The address on that server.
    address: String,
    /// What had happened when it went: what comes back says nothing of anything later.
    began: u64,
}

/// What a refusal is.
pub(crate) enum Refusal {
    /// The password was turned down.
    Counts,
    /// It says nothing: another run is trying, or has tried since this one asked.
    Unclear,
    /// To be tried once more, by whoever holds this.
    TryOnce(Trial),
}

#[derive(Default)]
struct Known {
    /// Taken since it was last tried once more or refused.
    good: bool,
    /// Where it was taken, and the certificate shown there.
    addresses: Vec<(String, Vec<u8>)>,
    /// It is being tried once more.
    trying: bool,
    /// When the last such try was over without a refusal, and when the last refusal came that no
    /// try followed.
    tried: u64,
    refused: u64,
    /// The tries with Basic in the last half hour.
    basic: Vec<Instant>,
}

#[derive(Default)]
struct Kept {
    /// Goes up with everything that is over.
    now: u64,
    known: HashMap<u64, Known>,
}

impl Kept {
    fn next(&mut self) -> u64 {
        self.now = self.now.saturating_add(1);
        self.now
    }
}

#[derive(Default)]
pub(crate) struct SignIns {
    key: RandomState,
    kept: Mutex<Kept>,
}

impl SignIns {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A request to `url` with `authorization` (the Basic credential: the user name and the password,
    /// however the server is signed in to) is about to go.
    pub(crate) fn asking(&self, url: &str, authorization: &str) -> Asked {
        // (No request goes to an address that isn't one.)
        let (server, address) = mailcraft_net::https::server_and_path(url).unwrap_or_else(|| (url.to_owned(), String::new()));
        Asked { sign_in: self.key.hash_one((server, authorization)), address: address.to_ascii_lowercase(), began: self.kept().now }
    }

    /// Whether the sign-in of `asked` is being tried once more just now.
    #[cfg(test)]
    pub(crate) fn is_trying(&self, asked: &Asked) -> bool {
        self.kept().known.get(&asked.sign_in).is_some_and(|known| known.trying)
    }

    /// The server took the sign-in of `asked`, showing `certificate`.
    pub(crate) fn taken(&self, asked: &Asked, certificate: &[u8]) {
        let mut kept = self.kept();
        if !kept.known.contains_key(&asked.sign_in) && kept.known.len() >= MOST_KNOWN {
            return;
        }
        let known = kept.known.entry(asked.sign_in).or_default();
        // (Older than the last refusal or try: it says nothing of the password since.)
        if known.trying || asked.began < known.refused.max(known.tried) {
            return;
        }
        known.good = true;
        if let Some((_, shown)) = known.addresses.iter_mut().find(|(address, _)| *address == asked.address) {
            if shown != certificate {
                *shown = certificate.to_vec();
            }
        } else if known.addresses.len() < MOST_ADDRESSES {
            known.addresses.push((asked.address.clone(), certificate.to_vec()));
        }
    }

    /// The server, showing `certificate` (none: unknown), refused the sign-in of `asked`, sent with
    /// Basic or not. `at` is the time.
    pub(crate) fn refused(self: &Arc<Self>, asked: &Asked, certificate: Option<&[u8]>, basic: bool, at: Instant) -> Refusal {
        let mut kept = self.kept();
        let now = kept.now.saturating_add(1);
        let Some(known) = kept.known.get_mut(&asked.sign_in) else { return Refusal::Counts };
        // (An address it was never taken at says nothing of the others.)
        let Some((_, shown)) = known.addresses.iter().find(|(address, _)| *address == asked.address) else { return Refusal::Counts };
        let same = certificate == Some(shown.as_slice());
        if known.trying || asked.began < known.tried {
            // (One more refusal at the directory all the same: no other try before the sign-in is
            // taken again.)
            known.good = false;
            known.refused = now;
            kept.now = now;
            return Refusal::Unclear;
        }
        known.basic.retain(|tried| at.saturating_duration_since(*tried) < BASIC_WINDOW);
        if !known.good || !same || (basic && known.basic.len() >= MOST_BASIC_TRIES) {
            known.good = false;
            known.refused = now;
            kept.now = now;
            return Refusal::Counts;
        }
        known.good = false;
        known.trying = true;
        if basic {
            known.basic.push(at);
        }
        let certificate = shown.clone();
        let began = kept.now;
        drop(kept);
        Refusal::TryOnce(Trial { known: self.clone(), sign_in: asked.sign_in, certificate, began, became: Became::Nothing })
    }
}

/// What became of the one more try.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Became {
    /// No answer, or one that says nothing of the password.
    Nothing,
    Taken,
    Refused,
}

/// The one more try of a sign-in. It is over when this is dropped, whatever became of it, and what
/// did is noted in the same step: nobody else's answer comes between.
pub(crate) struct Trial {
    known: Arc<SignIns>,
    sign_in: u64,
    /// The certificate the server showed when it took the sign-in.
    certificate: Vec<u8>,
    /// What had happened when it began.
    began: u64,
    became: Became,
}

impl Trial {
    /// Whether `certificate` is the one the server showed when it took the sign-in.
    pub(crate) fn same_server(&self, certificate: Option<&[u8]>) -> bool {
        certificate == Some(self.certificate.as_slice())
    }

    /// The server refused it again: the password was turned down.
    pub(crate) fn refused(mut self) {
        self.became = Became::Refused;
    }

    /// The server took it: the next refusal is worth a try again, unless there was one meanwhile.
    pub(crate) fn taken(mut self) {
        self.became = Became::Taken;
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let mut kept = self.known.kept();
        let now = kept.next();
        if let Some(known) = kept.known.get_mut(&self.sign_in) {
            known.trying = false;
            if self.became == Became::Refused {
                known.refused = now;
            } else {
                known.tried = now;
                known.good = self.became == Became::Taken && known.refused <= self.began;
            }
        }
    }
}

#[cfg(test)]
#[path = "ews_known_sign_in_tests.rs"]
mod tests;

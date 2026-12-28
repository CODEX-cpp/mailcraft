// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The messages of one chunk of a mailbox's map ([`Chunk`]), which can be put away: packed small
//! in memory while nobody reads them, and unpacked by themselves when somebody does (#2883).
//!
//! Mail is mostly read once and kept for years, and each message's record takes a kilobyte or
//! more spread over a dozen pieces of memory. A thousand of them together, written as the mailbox
//! file writes them and compressed, take about a tenth, and are back in a few milliseconds.
//!
//! **Nothing may be lost by it.** What the file's form leaves out (where content is on disk) is
//! packed beside it, and what was packed is unpacked and compared with the messages before they
//! are let go of: one that doesn't come back the same stays in memory as it is, as does one that
//! holds a file's bytes. An unpacked message is the same state of it as before ([`Mail::stamp`]),
//! so nothing worked out from it is out of date.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::ops::Deref;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use serde::{Deserialize, Serialize};

use crate::mail_handle::Life;
use crate::{ContentRef, Id, KeptBody, Mail, Message, Stamp};

/// The messages of a chunk by id.
pub type Held = BTreeMap<Id, Mail>;

/// Fewest messages worth packing: a chunk with less in it stays as it is.
const FEWEST: usize = 64;

/// How many looks in a row must find a chunk unread before it is put away: with one, it could
/// have been read a moment before.
const IDLE: u8 = 2;

/// The messages of one chunk of consecutive ids ([`crate::Messages::chunks`]), read as a map.
pub struct Chunk {
    /// What the copies of the chunk share, packed or not ([`ChunkStamp`]).
    life: Arc<()>,
    /// Its messages, unless it was put away.
    held: Held,
    away: Option<Arc<Away>>,
    /// What was put away, once somebody read it again.
    unpacked: OnceLock<Held>,
    /// How many times [`Chunk::look`] found it unread since somebody last read it, up to [`IDLE`].
    unread: AtomicU8,
}

/// The messages of a chunk, packed.
struct Away {
    packed: Box<[u8]>,
    /// How long it is unpacked.
    len: usize,
    lives: Vec<(Id, Arc<Life>)>,
    about: About,
    /// The messages that can't be packed.
    loose: Held,
}

/// Something a message may have that is asked of all mail over and over, though few have it: a
/// chunk put away knows whether any of its messages does ([`crate::Messages::with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trait {
    /// A reminder.
    FollowUp = 1,
    /// A snooze, waiting or come back.
    Snooze = 2,
    /// It is being sent.
    Sending = 4,
    /// It is being moved to another account.
    MovingOut = 8,
    /// Its server no longer has it, or it came back from there.
    Gone = 16,
    /// It is a draft, or is kept on a server as one.
    Draft = 32,
    /// It is to be fetched again.
    Refetch = 64,
    /// Rules wait for it, or its content was found out of date.
    Waiting = 128,
}

impl Trait {
    /// Whether `m` has it.
    pub fn of(self, m: &Message) -> bool {
        match self {
            Trait::FollowUp => m.follow_up.is_some(),
            Trait::Snooze => m.snooze.is_some(),
            Trait::Sending => m.sending,
            Trait::MovingOut => m.moving_out.is_some(),
            Trait::Gone => m.returned > 0 || m.server.as_ref().is_some_and(|s| s.gone),
            Trait::Draft => m.draft || m.server_draft.is_some(),
            Trait::Refetch => m.refetch,
            Trait::Waiting => m.stale || m.rules_waiting.is_some(),
        }
    }

    const ALL: [Trait; 8] =
        [Trait::FollowUp, Trait::Snooze, Trait::Sending, Trait::MovingOut, Trait::Gone, Trait::Draft, Trait::Refetch, Trait::Waiting];
}

/// What is known of a chunk's messages without unpacking them.
#[derive(Default)]
struct About {
    traits: u8,
    /// In order.
    folders: Box<[Id]>,
    accounts: Box<[Id]>,
}

impl About {
    fn of(held: &Held) -> About {
        let sorted = |of: fn(&Message) -> Id| held.values().map(|m| of(m)).collect::<std::collections::BTreeSet<Id>>().into_iter().collect();
        About {
            traits: Trait::ALL.into_iter().filter(|t| held.values().any(|m| t.of(m))).fold(0, |all, t| all | t as u8),
            folders: sorted(|m| m.folder),
            accounts: sorted(|m| m.account),
        }
    }
}

/// One state of a chunk, without holding it: every way of changing a chunk gives it another.
#[derive(Clone, Debug, Default)]
pub struct ChunkStamp(Weak<()>);

impl ChunkStamp {
    pub fn is(&self, chunk: &Chunk) -> bool {
        std::ptr::eq(self.0.as_ptr(), Arc::as_ptr(&chunk.life))
    }
}

/// What a message keeps outside memory, which its written form leaves out.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Outside {
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<Body>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<Option<Name>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    original: Option<Name>,
    #[serde(skip_serializing_if = "Option::is_none")]
    block: Option<Name>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    alert: bool,
}

type Name = ([u8; 32], u64);

#[derive(Default, Serialize, Deserialize)]
struct Body {
    names: [Option<Name>; 3],
    failed: bool,
    text_hash: u64,
}

fn name(r: ContentRef) -> Name {
    (r.sha256, r.len)
}

fn content((sha256, len): Name) -> ContentRef {
    ContentRef { sha256, len }
}

impl Outside {
    fn of(m: &Message) -> Outside {
        let files =
            if m.attachments.iter().any(|a| a.kept.is_some()) { m.attachments.iter().map(|a| a.kept.map(name)).collect() } else { Vec::new() };
        Outside {
            body: m.kept.as_deref().map(|k| Body {
                names: [k.text, k.html, k.hidden].map(|r| r.map(name)),
                failed: k.failed,
                text_hash: k.text_hash,
            }),
            files,
            original: m.original.as_ref().and_then(|o| o.kept).map(name),
            block: m.header_block.kept.map(name),
            alert: m.rule_alert,
        }
    }

    fn put(self, m: &mut Message) {
        m.kept = self.body.map(|b| {
            let [text, html, hidden] = b.names.map(|n| n.map(content));
            Box::new(KeptBody { text, html, hidden, failed: b.failed, text_hash: b.text_hash })
        });
        for (a, kept) in m.attachments.iter_mut().zip(self.files) {
            a.kept = kept.map(content);
        }
        if let (Some(o), Some(kept)) = (m.original.as_mut(), self.original) {
            o.kept = Some(content(kept));
        }
        m.header_block.kept = self.block.map(content);
        m.rule_alert = self.alert;
    }
}

/// Whether `m` holds nothing that packing would make a second copy of, or lose sight of: the
/// bytes of a file, or the place the host hands an Encrypted message back in.
fn packs(m: &Message) -> bool {
    m.attachments.iter().all(|a| a.data.is_empty()) && !m.original_bytes().is_some() && !m.sending && m.encrypt_with.is_none() && !m.sealed_draft
}

impl Away {
    fn of(held: &Held) -> Option<Away> {
        let (go, stay): (Vec<_>, Vec<_>) = held.iter().partition(|(_, m)| packs(m));
        if go.len() < FEWEST {
            return None;
        }
        let written: Vec<(&Message, Outside)> = go.iter().map(|(_, m)| (m.as_ref(), Outside::of(m))).collect();
        let json = serde_json::to_vec(&written).ok()?;
        let mut packer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(3));
        packer.write_all(&json).ok()?;
        let mut away = Away {
            packed: packer.finish().ok()?.into_boxed_slice(),
            len: json.len(),
            about: About::of(held),
            lives: go.iter().map(|(id, m)| (**id, m.life())).collect(),
            loose: stay.into_iter().map(|(id, m)| (*id, m.clone())).collect(),
        };
        let back = away.unpack()?;
        let odd: Vec<Id> = go.iter().filter(|(id, m)| back.get(*id).is_none_or(|b| b.as_ref() != m.as_ref())).map(|(id, _)| **id).collect();
        if odd.is_empty() {
            return Some(away);
        }
        if odd.len() > go.len() / 8 {
            return None;
        }
        // Those that don't come back the same are kept beside, over what the packed ones say.
        away.loose.extend(odd.iter().filter_map(|id| held.get(id).map(|m| (*id, m.clone()))));
        Some(away)
    }

    /// Its messages again. (The very bytes that were unpacked and compared when it was put away:
    /// there is no reason left for it to fail.)
    fn back(&self) -> Held {
        self.unpack().unwrap_or_default()
    }

    fn unpack(&self) -> Option<Held> {
        let mut json = Vec::with_capacity(self.len);
        flate2::read::DeflateDecoder::new(&*self.packed).take(self.len as u64).read_to_end(&mut json).ok()?;
        let messages: Vec<(Message, Outside)> = serde_json::from_slice(&json).ok()?;
        if messages.len() != self.lives.len() {
            return None;
        }
        let back = messages.into_iter().zip(&self.lives).map(|((mut m, outside), (id, life))| {
            outside.put(&mut m);
            m.fit();
            (*id, Mail::again(life.clone(), m))
        });
        let mut held: Held = back.collect();
        held.extend(self.loose.iter().map(|(id, m)| (*id, m.clone())));
        Some(held)
    }
}

impl Chunk {
    pub(crate) fn new(held: Held) -> Chunk {
        Chunk { life: Arc::default(), held, away: None, unpacked: OnceLock::new(), unread: AtomicU8::new(0) }
    }

    /// To know this state of the chunk again, put away meanwhile or not.
    pub fn stamp(&self) -> ChunkStamp {
        ChunkStamp(Arc::downgrade(&self.life))
    }

    /// Whether the two are the same state of the same chunk.
    pub fn same(a: &Chunk, b: &Chunk) -> bool {
        Arc::ptr_eq(&a.life, &b.life)
    }

    /// Its messages, to change: another state of the chunk, in memory whole.
    pub(crate) fn make_mut(this: &mut Arc<Chunk>) -> &mut Held {
        let own = Arc::make_mut(this);
        own.life = Arc::default();
        *own.unread.get_mut() = 0;
        if let Some(away) = own.away.take() {
            own.held = own.unpacked.take().unwrap_or_else(|| away.back());
        }
        &mut own.held
    }

    /// Whether its messages are packed, and not in memory besides.
    pub fn is_away(&self) -> bool {
        self.away.is_some() && self.unpacked.get().is_none()
    }

    /// Whether one of its messages may have `what`, asked without unpacking it.
    pub fn may_have(&self, what: Trait) -> bool {
        self.away.as_ref().is_none_or(|a| a.about.traits & what as u8 != 0)
    }

    /// Whether one of its messages may be in `folder`, asked without unpacking it.
    pub fn may_be_in(&self, folder: Id) -> bool {
        self.away.as_ref().is_none_or(|a| a.about.folders.binary_search(&folder).is_ok())
    }

    /// Whether one of its messages may be of `account`, asked without unpacking it.
    pub fn may_be_of(&self, account: Id) -> bool {
        self.away.as_ref().is_none_or(|a| a.about.accounts.binary_search(&account).is_ok())
    }

    /// Its ids in order, asked without unpacking it.
    pub fn ids(&self) -> Vec<Id> {
        match &self.away {
            Some(away) if self.is_away() => {
                let mut ids: Vec<Id> = away.lives.iter().map(|(id, _)| *id).chain(away.loose.keys().copied()).collect();
                ids.sort_unstable();
                ids.dedup();
                ids
            }
            _ => self.keys().copied().collect(),
        }
    }

    /// Whether it is put away with every message in the state `of` has the stamp of, asked without
    /// unpacking it.
    pub fn is_away_as<'a>(&self, of: impl Fn(Id) -> Option<&'a Stamp>) -> bool {
        self.is_away()
            && self.away.as_ref().is_some_and(|a| {
                a.lives.iter().filter(|(id, _)| !a.loose.contains_key(id)).all(|(id, life)| of(*id).is_some_and(|s| s.is_of(life)))
                    && a.loose.iter().all(|(id, m)| of(*id).is_some_and(|s| s.is(m)))
            })
    }

    /// Unpacks it, for one about to read it: on another thread than the one that waits.
    pub fn wake(&self) {
        let _ = self.len();
    }

    /// Whether message `id` is in it, asked without unpacking it.
    pub fn has(&self, id: Id) -> bool {
        match &self.away {
            Some(away) => away.lives.binary_search_by_key(&id, |(id, _)| *id).is_ok() || away.loose.contains_key(&id),
            None => self.held.contains_key(&id),
        }
    }

    /// Notes whether it was read since the last look.
    pub(crate) fn look(&self) {
        let _ = self.unread.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < IDLE).then(|| n.saturating_add(1)));
    }

    /// The same chunk with its messages packed, when nobody read it between the last two looks,
    /// and they can be.
    pub(crate) fn put_away(&self) -> Option<Chunk> {
        if self.unread.load(Ordering::Relaxed) < IDLE || self.is_away() {
            return None;
        }
        let away = match &self.away {
            Some(away) => away.clone(),
            None => Arc::new(Away::of(&self.held)?),
        };
        Some(Chunk { life: self.life.clone(), held: Held::new(), away: Some(away), unpacked: OnceLock::new(), unread: AtomicU8::new(IDLE) })
    }

    /// The bytes it takes packed (0: it isn't).
    pub fn packed_len(&self) -> usize {
        self.away.as_ref().map_or(0, |a| a.packed.len())
    }
}

impl Deref for Chunk {
    type Target = Held;

    fn deref(&self) -> &Held {
        // (Written only when it says otherwise: many threads read a chunk at once.)
        if self.unread.load(Ordering::Relaxed) != 0 {
            self.unread.store(0, Ordering::Relaxed);
        }
        match &self.away {
            Some(away) => self.unpacked.get_or_init(|| away.back()),
            None => &self.held,
        }
    }
}

/// A copy to change: in memory whole, and not yet another state ([`Chunk::make_mut`]).
impl Clone for Chunk {
    fn clone(&self) -> Chunk {
        // (One put away is unpacked for the copy alone: whoever holds it still doesn't read it.)
        let held = match &self.away {
            Some(away) if self.is_away() => away.back(),
            _ => Held::clone(self),
        };
        Chunk { life: self.life.clone(), ..Chunk::new(held) }
    }
}

impl PartialEq for Chunk {
    fn eq(&self, other: &Chunk) -> bool {
        Chunk::same(self, other) || **self == **other
    }
}

impl Eq for Chunk {}

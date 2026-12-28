// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message as a mailbox holds it ([`Mail`]): shared between the copies of the mailbox, and
//! known again by its [`Stamp`].
//!
//! What was worked out from a message (its record in the mailbox file, its words, its place in a
//! conversation) used to know it again by where it was in memory, through a `Weak`. That kept its
//! room set aside however long it was gone, and a message put away and taken out again would have
//! looked like another. A stamp stands for one state of one message while the program runs: the
//! only way to change a message, [`Mail::make_mut`], gives it a new one.

use std::ops::Deref;
use std::sync::{Arc, OnceLock, Weak};

use crate::{ContentRef, Message};

/// The content a message keeps outside the mailbox file, by name: what must stay on disk while
/// anything holds the message, in memory or put away.
#[derive(Debug, Default)]
pub struct Named {
    /// Its body, files and original.
    pub content: Box<[ContentRef]>,
    /// Its header lines, when they aren't in memory.
    pub block: Option<ContentRef>,
    /// Its server has it, to be fetched again from there.
    pub on_server: bool,
}

impl Named {
    fn of(m: &Message) -> Named {
        let body = m.kept.as_deref().map(|k| [k.text, k.html, k.hidden]).into_iter().flatten().flatten();
        let files = m.attachments.iter().filter_map(|a| a.kept);
        let original = m.original.as_ref().and_then(|o| o.kept);
        Named {
            content: body.chain(files).chain(original).collect(),
            block: m.header_block.kept.filter(|_| m.header_block.data.is_empty()),
            on_server: m.server.as_ref().is_some_and(|s| !s.id.is_empty()) && m.moving_out.is_none(),
        }
    }
}

/// What every copy of one state of a message shares, whether it is in memory or put away.
#[derive(Default)]
pub(crate) struct Life {
    named: OnceLock<Box<Named>>,
}

/// One state of one message, while this program runs, without holding it. Never written to a
/// file. (A `Weak`: while it is there the allocation can't be used again, so no other state is
/// ever taken for this one.)
#[derive(Clone, Default)]
pub struct Stamp(Weak<Life>);

impl Stamp {
    /// Whether anything still holds the message as it was.
    pub fn alive(&self) -> bool {
        self.0.strong_count() > 0
    }

    /// Whether this is the stamp of `mail` as it is now.
    pub fn is(&self, mail: &Mail) -> bool {
        self.is_of(&mail.life)
    }

    pub(crate) fn is_of(&self, life: &Arc<Life>) -> bool {
        std::ptr::eq(self.0.as_ptr(), Arc::as_ptr(life))
    }

    /// `read` done with what the message names, while anything holds it and it is known
    /// ([`Mail::stamp_named`]).
    pub fn with_named<R>(&self, read: impl FnOnce(&Named) -> R) -> Option<R> {
        self.0.upgrade().and_then(|life| life.named.get().map(|named| read(named)))
    }
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Stamp) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Stamp {}

impl std::fmt::Debug for Stamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stamp({:p})", self.0.as_ptr())
    }
}

/// A message, shared: a copy is the same state of it and has the same stamp.
#[derive(Clone)]
pub struct Mail {
    life: Arc<Life>,
    message: Arc<Message>,
}

impl Mail {
    pub fn new(message: Message) -> Mail {
        Mail { life: Arc::default(), message: Arc::new(message) }
    }

    /// To know this state of the message again.
    pub fn stamp(&self) -> Stamp {
        Stamp(Arc::downgrade(&self.life))
    }

    /// [`Mail::stamp`], for one who will ask what content the message names
    /// ([`Stamp::with_named`]).
    pub fn stamp_named(&self) -> Stamp {
        self.life.named.get_or_init(|| Box::new(Named::of(&self.message)));
        self.stamp()
    }

    /// Whether the two are the same state of the same message. Two that aren't may still say the
    /// same (one changed and changed back): a caller that cares compares them.
    pub fn same(a: &Mail, b: &Mail) -> bool {
        Arc::ptr_eq(&a.life, &b.life)
    }

    /// The message, to change: this one's own from then on, and another state of it.
    pub fn make_mut(this: &mut Mail) -> &mut Message {
        this.life = Arc::default();
        Arc::make_mut(&mut this.message)
    }

    /// The message itself, copied when something else holds it too.
    pub fn into_message(this: Mail) -> Message {
        Arc::unwrap_or_clone(this.message)
    }

    /// What the copies of this state share, to give it back to the message taken out again.
    pub(crate) fn life(&self) -> Arc<Life> {
        self.life.clone()
    }

    /// The message as it was when `life` was taken from it.
    pub(crate) fn again(life: Arc<Life>, message: Message) -> Mail {
        Mail { life, message: Arc::new(message) }
    }

    /// Whether something else holds this state of the message.
    pub fn shared(this: &Mail) -> bool {
        Arc::strong_count(&this.life) > 1
    }
}

impl Deref for Mail {
    type Target = Message;

    fn deref(&self) -> &Message {
        &self.message
    }
}

impl AsRef<Message> for Mail {
    fn as_ref(&self) -> &Message {
        &self.message
    }
}

impl From<Message> for Mail {
    fn from(message: Message) -> Mail {
        Mail::new(message)
    }
}

impl PartialEq for Mail {
    fn eq(&self, other: &Mail) -> bool {
        Mail::same(self, other) || self.message == other.message
    }
}

impl Eq for Mail {}

impl Default for Mail {
    fn default() -> Mail {
        Mail::new(Message::default())
    }
}

impl serde::Serialize for Mail {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.message.serialize(serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Mail {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Mail, D::Error> {
        Message::deserialize(deserializer).map(Mail::new)
    }
}

impl std::fmt::Debug for Mail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}

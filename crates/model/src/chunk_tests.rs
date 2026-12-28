// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mail put away comes back as it was, and nobody who follows it can tell (`chunk.rs`).

use std::sync::Arc;

use crate::chunk_follower::ChunkFollower;
use crate::{Attachment, ContentRef, Id, KeptBody, Mail, Message, Messages};

fn name(n: u64) -> ContentRef {
    ContentRef { sha256: [n as u8; 32], len: n }
}

fn message(id: Id) -> Message {
    let mut m = Message {
        id,
        account: 1,
        folder: id % 5,
        subject: format!("Subject {id}"),
        date: id as i64,
        read: id.is_multiple_of(2),
        ..Message::default()
    };
    m.from.email = format!("someone{}@example.com", id % 9).into();
    m.kept =
        (id.is_multiple_of(3)).then(|| Box::new(KeptBody { text: Some(name(id)), html: Some(name(id + 1)), text_hash: id, ..Default::default() }));
    m.header_block.kept = (id.is_multiple_of(2)).then(|| name(id + 2));
    m.rule_alert = id.is_multiple_of(11);
    if id.is_multiple_of(7) {
        m.attachments =
            vec![Attachment::new("a.txt", "text/plain", Vec::new()), Attachment { kept: Some(name(id)), ..Attachment::new("b", "x/y", Vec::new()) }];
    }
    if id == 20 {
        // Its bytes are in memory: it stays there.
        m.attachments = vec![Attachment::new("c.txt", "text/plain", b"held".to_vec())];
    }
    m
}

fn mailbox(n: u64) -> Messages {
    (1..=n).map(|id| (id, Mail::new(message(id)))).collect()
}

/// Everything nobody reads is put away, after two looks.
fn away(messages: &mut Messages) -> crate::messages::PutAway {
    messages.look();
    messages.look();
    messages.put_away(usize::MAX)
}

fn all_away(messages: &Messages) -> bool {
    messages.chunks().values().all(|c| c.is_away())
}

#[test]
fn mail_put_away_comes_back_as_it_was() {
    let mut messages = mailbox(3000);
    let stamps: Vec<_> = messages.values().map(Mail::stamp_named).collect();
    assert!(!away(&mut messages).is_empty() && all_away(&messages));
    // Known without being unpacked.
    assert!(messages.len() == 3000 && messages.contains_key(&77) && !messages.contains_key(&3001) && all_away(&messages));
    assert!(stamps.iter().all(|s| s.alive() && s.with_named(|_| ()).is_some()));
    for (m, stamp) in messages.values().zip(&stamps) {
        let was = message(m.id);
        assert_eq!(**m, was);
        assert_eq!((m.kept.is_some(), m.header_block.kept, m.rule_alert), (was.kept.is_some(), was.header_block.kept, was.rule_alert));
        assert_eq!(
            m.attachments.iter().map(|a| (a.kept, a.data.len())).collect::<Vec<_>>(),
            was.attachments.iter().map(|a| (a.kept, a.data.len())).collect::<Vec<_>>()
        );
        assert!(stamp.is(m), "it is the same state of the message");
    }
}

#[test]
fn what_was_read_since_stays_in_memory() {
    let mut messages = mailbox(3000);
    let _ = away(&mut messages);
    assert_eq!(messages.get(&5).unwrap().subject, "Subject 5");
    messages.look();
    assert!(messages.put_away(usize::MAX).is_empty(), "read a moment ago");
    assert_eq!(messages.chunks().values().filter(|c| !c.is_away()).count(), 1);
    messages.look();
    assert!(!messages.put_away(usize::MAX).is_empty() && all_away(&messages));
}

#[test]
fn a_follower_sees_no_change_in_mail_put_away() {
    let mut messages = mailbox(3000);
    let mut follower = ChunkFollower::default();
    for c in follower.step(&messages).changed {
        follower.keep(c.chunk, c.chunk.len());
    }
    let _ = away(&mut messages);
    assert!(follower.step(&messages).changed.is_empty());
    assert!(all_away(&messages), "following unpacks nothing");
    Mail::make_mut(messages.get_mut(&2000).unwrap()).read = true;
    assert_eq!(follower.step(&messages).changed.len(), 1);
}

#[test]
fn a_change_after_it_was_put_away_is_the_only_one() {
    let before = mailbox(3000);
    let mut messages = before.clone();
    let packed = away(&mut messages);
    assert!(messages.changes(&before).is_empty() && all_away(&messages));
    Mail::make_mut(messages.get_mut(&1500).unwrap()).subject = "Changed".into();
    messages.remove(&1501);
    let changed: Vec<Id> = messages.changes(&before).iter().map(|(id, ..)| *id).collect();
    assert_eq!(changed, [1500, 1501]);
    assert_eq!(before.get(&1500).unwrap().subject, "Subject 1500");
    // The copy kept to undo to is put away too, where it shares what was.
    let mut copy = before.clone();
    copy.follow(&packed);
    assert!(all_away(&copy));
    assert!(copy == before);
}

#[test]
fn a_changed_message_put_away_again_keeps_its_change() {
    let mut messages = mailbox(1500);
    let _ = away(&mut messages);
    Mail::make_mut(messages.get_mut(&9).unwrap()).categories.push("Red".into());
    let _ = away(&mut messages);
    assert!(all_away(&messages));
    assert_eq!(*messages.get(&9).unwrap().categories, ["Red".to_string()]);
    let whole: Vec<(Id, Mail)> = messages.into_iter().collect();
    assert_eq!(whole.len(), 1500);
    assert!(whole.iter().any(|(id, m)| *id == 9 && m.categories.len() == 1));
}

#[test]
fn a_mailbox_put_away_is_written_as_it_was() {
    let mut messages = mailbox(1500);
    let written = serde_json::to_string(&messages).unwrap();
    let _ = away(&mut messages);
    assert_eq!(serde_json::to_string(&messages).unwrap(), written);
}

#[test]
fn a_file_in_memory_is_not_copied() {
    let mut messages = mailbox(1500);
    let held = messages.get(&20).unwrap().attachments[0].data.clone();
    let _ = away(&mut messages);
    assert!(Arc::ptr_eq(&held, &messages.get(&20).unwrap().attachments[0].data));
}

#[test]
fn it_takes_far_less_packed() {
    let mut messages = mailbox(1024);
    let _ = away(&mut messages);
    let packed: usize = messages.chunks().values().map(|c| c.packed_len()).sum();
    assert!(packed > 0 && packed < 1024 * 60, "{packed} bytes");
}

#[test]
fn what_is_asked_of_all_mail_passes_over_what_is_put_away() {
    use crate::messages::Trait;
    let mut messages = mailbox(5000);
    {
        let m = Mail::make_mut(messages.get_mut(&3000).unwrap());
        m.sending = true;
        (m.folder, m.account) = (77, 9);
    }
    let _ = away(&mut messages);
    let asleep = |m: &Messages| m.chunks().values().filter(|c| c.is_away()).count();
    let all = asleep(&messages);
    assert_eq!(all, messages.chunks().len());
    assert_eq!((messages.with(Trait::Snooze).count(), messages.last_id(), messages.ids().count()), (0, Some(5000), 5000));
    assert_eq!(asleep(&messages), all, "nothing was unpacked");
    assert_eq!(messages.with(Trait::Sending).map(|m| m.id).collect::<Vec<_>>(), [3000]);
    assert_eq!(messages.in_folder(77).map(|m| m.id).collect::<Vec<_>>(), [3000]);
    assert_eq!(messages.of_account(9).map(|m| m.id).collect::<Vec<_>>(), [3000]);
    assert_eq!(asleep(&messages), all - 1, "only the chunk that has it was");
    messages.wake(None);
    assert!(messages.values().map(|m| m.id).eq(1..=5000));
}

#[test]
fn copies_that_differ_little_share_what_is_packed_and_what_is_read_of_it() {
    let mut now = mailbox(3000);
    let mut steps = Vec::new();
    for id in 1..=20 {
        steps.push(now.clone());
        Mail::make_mut(now.get_mut(&id).unwrap()).read ^= true;
    }
    let before: Vec<Messages> = steps.clone();
    let first = now.chunks().keys().next().copied().unwrap();
    let idle = |m: &Messages| {
        m.look();
        m.look();
    };
    idle(&now);
    steps.iter().for_each(idle);
    let packed = now.put_away(usize::MAX);
    steps.iter_mut().for_each(|s| s.follow(&packed));
    assert!(steps.iter().all(|s| s.chunks().values().all(|c| c.is_away())), "each step is put away beside the mailbox");
    // Read again, all read one copy of what none of them changed.
    let shared = now.get(&500).unwrap();
    assert!(steps.iter().all(|s| std::ptr::eq(s.get(&500).unwrap().as_ref(), shared.as_ref())));
    assert!(steps.iter().zip(&before).all(|(a, b)| a == b), "each step is as it was");
    // One message taken away and one changed since: the same pack, with those beside it.
    now.remove(&40);
    Mail::make_mut(now.get_mut(&41).unwrap()).read ^= true;
    let was: Vec<(Id, Mail)> = now.iter().map(|(id, m)| (*id, m.clone())).collect();
    idle(&now);
    assert!(!now.put_away(usize::MAX).is_empty());
    assert!(now.chunks()[&first].is_away());
    assert!(!now.contains_key(&40) && now.contains_key(&41) && now.ids().eq(was.iter().map(|(id, _)| *id)));
    assert!(now.iter().map(|(id, m)| (*id, m.clone())).eq(was));
}

#[test]
fn mail_read_over_and_over_is_put_away_all_the_same() {
    let mut messages = mailbox(1000);
    for _ in 0..crate::chunk::LONGEST {
        assert!(messages.put_away(usize::MAX).is_empty());
        messages.look();
        assert_eq!(messages.values().count(), 1000);
    }
    assert!(!messages.put_away(usize::MAX).is_empty());
    assert!(messages.chunks().values().all(|c| c.is_away()));
}

#[test]
fn questions_asked_again_and_again_dont_keep_mail_from_being_put_away() {
    use crate::messages::Trait;
    let mut messages = mailbox(3000);
    let ask = |messages: &Messages| {
        assert_eq!(messages.in_folder(9_999).count() + messages.of_account(9_999).count() + messages.with(Trait::Sending).count(), 0);
    };
    for _ in 0..2 {
        ask(&messages);
        messages.look();
        ask(&messages);
    }
    assert!(!messages.put_away(usize::MAX).is_empty() && all_away(&messages));
    ask(&messages);
    assert!(all_away(&messages), "asked without being unpacked");
}

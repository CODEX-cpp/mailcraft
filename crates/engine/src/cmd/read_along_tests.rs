// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! In conversation view, a reply opened reads the earlier messages it carries under its text, and no
//! message whose text isn't in it.

use mailcraft_model::{Attachment, FolderKind, Id, Mailbox, Message, Snooze};
use serde_json::{Value, json};

use crate::Session;

const FIRST: &str =
    "Hello Avery, the quote for the new shelves is ready. They can come on Tuesday the 14th, before noon, if that suits you. Kind regards, Xenia";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn read(s: &Session, id: Id) -> bool {
    s.mailbox.message(id).unwrap().read
}

fn mail(folder: Id, n: u32, text: &str, answers: &[u32]) -> Message {
    let name = |n: &u32| format!("shelves.{n}@example.org");
    let mut m = Message {
        folder,
        subject: if answers.is_empty() { "Shelves".into() } else { "RE: Shelves".into() },
        message_id: name(&n),
        references: answers.iter().map(name).collect(),
        in_reply_to: answers.last().map(name).unwrap_or_default(),
        date: i64::from(n) * 1_000,
        received: i64::from(n) * 1_000,
        ..Default::default()
    };
    m.body.text = text.into();
    m.from = mailcraft_model::Address { name: "Xenia".into(), email: "xenia@example.org".into() };
    m
}

/// How Outlook quotes: a header, then the whole message.
fn outlook(own: &str, quoted: &str) -> String {
    format!("{own}\r\n\r\nFrom: Xenia <xenia@example.org>\r\nSent: Thursday, 1 January 1970 00:16\r\nTo: Avery\r\nSubject: Shelves\r\n\r\n{quoted}")
}

/// A conversation in the Inbox, in conversation view, all unread: what `change` makes of it.
fn session(change: impl FnOnce(Id) -> Vec<Message>) -> (Session, Vec<Id>) {
    let mut mb = Mailbox::with_local_account("Avery", "avery@example.org");
    let inbox = mb.folder_of_kind(mb.accounts[0].id, FolderKind::Inbox).unwrap();
    let ids = change(inbox).into_iter().map(|m| mb.add_message(m).unwrap()).collect();
    let mut s = Session::new(mb);
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    run(&mut s, "view.conversations", json!({"value": true}));
    (s, ids)
}

fn two(change: impl FnOnce(&mut Message, &mut Message)) -> (Session, Id, Id) {
    let (s, ids) = session(|inbox| {
        let (mut x, mut y) = (mail(inbox, 1, FIRST, &[]), mail(inbox, 2, &outlook("Tuesday is fine.", FIRST), &[1]));
        change(&mut x, &mut y);
        vec![x, y]
    });
    (s, ids[0], ids[1])
}

/// Whether opening the second of [`two`] reads the first.
fn reads_the_first(change: impl FnOnce(&mut Message, &mut Message)) -> bool {
    let (mut s, x, y) = two(change);
    run(&mut s, "mail.select", json!({"id": y}));
    assert!(read(&s, y));
    read(&s, x)
}

#[test]
fn a_reply_opened_reads_the_message_it_carries() {
    let (mut s, x, y) = two(|_, _| {});
    let before = s.rows();
    assert_eq!((before.len(), before[0].unread), (1, 2));
    let counted = |s: &mut Session| (s.rows()[0].unread, s.folder_counts().unread(s.view.folder));
    assert_eq!(counted(&mut s), (2, 2));
    run(&mut s, "mail.select", json!({"id": y}));
    assert!(read(&s, x) && read(&s, y) && s.dirty);
    assert_eq!(counted(&mut s), (0, 0), "the row and the folder say so");
    assert_eq!(s.sel.messages, [y]);
    assert!(!s.can_undo(), "no step, as for the message itself");
}

#[test]
fn whatever_program_quoted_it() {
    let rows = |text: &str| text.split(". ").map(|l| format!("> {l}.\r\n")).collect::<String>();
    assert!(reads_the_first(|_, y| y.body.text = format!("Fine.\r\n\r\nOn Thu, 1 Jan 1970 at 00:16 Xenia wrote:\r\n{}", rows(FIRST))));
    let html = FIRST.replace("shelves", "<b>shelves</b>").replace(". ", ".<br>");
    assert!(reads_the_first(|_, y| y.body.html =
        Some(format!("<div>Fine.</div><div>On Thu, 1 Jan 1970 at 00:16 Xenia wrote:</div><blockquote><p>{html}</p></blockquote>"))));
    // Thunderbird leaves the signature out and writes the year with two figures; a program that
    // leaves a picture out writes its name.
    assert!(reads_the_first(|x, y| {
        x.body.text = format!("{FIRST}\r\n-- \r\nXenia Shelves Ltd, 12 Long Road");
        y.body.text = format!("On 1/1/70 00:16, Xenia wrote:\r\n{}\r\nFine.", rows(FIRST));
    }));
    for left_out in ["[Our logo]", "[image: logo.png]", "[cid:image001.png@01DB]"] {
        assert!(reads_the_first(|_, y| y.body.text = outlook("Fine.", &FIRST.replace("Kind", &format!("{left_out} Kind")))), "{left_out}");
    }
    // A link its server rewrote doesn't make it another message.
    let long = format!("{FIRST} {}", "Each shelf takes forty kilos and is fixed with four screws. ".repeat(6));
    assert!(reads_the_first(|x, y| {
        x.body.text = format!("{long} See https://shelves.example/a");
        y.body.text = outlook("Fine.", &format!("{long} See https://links.example/?url=shelves&data=05"));
    }));
}

/// X writes, Y and Z each answer X: opening Z's answer shows X's text and not Y's.
#[test]
fn an_answer_beside_it_and_one_that_is_newer_stay_unread() {
    let own = "I would rather have them on Thursday, as on Tuesday nobody is at the office.";
    let (mut s, ids) = session(|inbox| {
        vec![
            mail(inbox, 1, FIRST, &[]),
            mail(inbox, 2, &outlook(own, FIRST), &[1]),
            mail(inbox, 3, &outlook("Tuesday is fine.", FIRST), &[1]),
            mail(inbox, 4, FIRST, &[1]),
        ]
    });
    run(&mut s, "mail.select", json!({"id": ids[2]}));
    assert_eq!(ids.iter().map(|id| read(&s, *id)).collect::<Vec<_>>(), [true, false, true, false]);
}

/// The whole chain is under the last answer: all of it is read.
#[test]
fn a_chain_is_read_whole() {
    let second = outlook("Tuesday suits us, thank you. Please ring at the side door when you come.", FIRST);
    let third = outlook("We will ring there. The two of us come with a white van.", &second);
    let (mut s, ids) = session(|inbox| vec![mail(inbox, 1, FIRST, &[]), mail(inbox, 2, &second, &[1]), mail(inbox, 3, &third, &[1, 2])]);
    run(&mut s, "mail.select", json!({"id": ids[2]}));
    assert!(ids.iter().all(|id| read(&s, *id)));
}

#[test]
fn what_isnt_all_there_to_read_stays_unread() {
    assert!(reads_the_first(|_, _| {}));
    assert!(!reads_the_first(|_, y| y.body.text = "Tuesday is fine.".into()), "nothing quoted");
    assert!(!reads_the_first(|_, y| y.body.text = outlook("Fine.", &FIRST[..70])), "cut short");
    assert!(!reads_the_first(|x, _| x.unfetched = true), "only its beginning is here");
    assert!(!reads_the_first(|x, _| x.incomplete = true));
    assert!(!reads_the_first(|x, _| x.not_downloaded = 9_000_000));
    assert!(!reads_the_first(|x, _| x.parts_sealed = true));
    assert!(!reads_the_first(|x, _| x.parts_cut = true));
    assert!(!reads_the_first(|x, _| x.stale = true));
    assert!(!reads_the_first(|_, y| y.incomplete = true));
    assert!(!reads_the_first(|x, _| x.draft = true));
    assert!(!reads_the_first(|x, _| x.body.text.clear()), "nothing to tell it by");
    assert!(!reads_the_first(|x, _| x.snooze = Some(Snooze::default())), "it comes back by itself");
}

/// The same words in the answer's own text are no quote, and mail alike but for one word (an alert,
/// a correction) is another message.
#[test]
fn only_its_own_words_quoted_whole_tell_it() {
    let few = |own: &'static str, quoted: &'static str| {
        move |x: &mut Message, y: &mut Message| {
            x.body.text = "Ok, thanks".into();
            y.body.text = if quoted.is_empty() { own.into() } else { outlook(own, quoted) };
        }
    };
    assert!(reads_the_first(few("Good.", "Ok, thanks")));
    assert!(!reads_the_first(few("Ok, thanks, see you there.", "")));
    assert!(!reads_the_first(few("Hi Xenia, ok thanks, see you at 3.", "")), "a greeting is no quote");
    assert!(!reads_the_first(|_, y| y.body.text = outlook("Fine.", &FIRST.replace("Tuesday", "Thursday"))));
    assert!(!reads_the_first(|_, y| y.body.text = FIRST.into()), "the same text sent again, not quoted");
    assert!(!reads_the_first(|x, _| x.message_id = "other@example.org".into()), "it answers another");
}

/// Its files and pictures aren't in the answer, and it is read all the same; an invitation waits for
/// its own answer, and a message that is only a file has nothing to be told by.
#[test]
fn files_are_no_hindrance_but_an_invitation_is() {
    let pdf = || Attachment::new("quote.pdf", "application/pdf", vec![1; 9]);
    let picture = || {
        let mut a = Attachment::new("image001.png", "image/png", b"\x89PNG\r\n\x1a\n1234".to_vec());
        (a.inline, a.content_id) = (true, "image001@example.org".into());
        a
    };
    assert!(reads_the_first(|x, _| x.attachments = vec![pdf()]));
    assert!(reads_the_first(|x, _| {
        x.body.html = Some(format!("<p>{FIRST}</p><img src=\"cid:image001@example.org\">"));
        x.attachments = vec![picture(), pdf()];
    }));
    let invitation = || Attachment::new("invite.ics", "text/calendar", b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".to_vec());
    assert!(!reads_the_first(|x, _| x.attachments = vec![invitation()]));
    assert!(!reads_the_first(|x, _| {
        x.body.text.clear();
        x.attachments = vec![pdf()];
    }));
}

/// Marked unread on purpose, while the answer waits its seconds or before it is opened: it stays.
#[test]
fn one_marked_unread_stays_unread() {
    let (mut s, x, y) = two(|_, _| {});
    run(&mut s, "file.options", json!({"readDelay": 5}));
    run(&mut s, "mail.select", json!({"id": y}));
    run(&mut s, "mail.markUnread", json!({"ids": [x]}));
    run(&mut s, "mail.markShownRead", json!({}));
    assert!(!read(&s, x) && read(&s, y));
    // Opened itself, it is read as any other.
    run(&mut s, "file.options", json!({"readDelay": 0}));
    run(&mut s, "mail.select", json!({"id": x}));
    assert!(read(&s, x));
}

/// Where only the headers come first (Microsoft 365, Exchange, IMAP), the earlier message is read
/// once both texts are here, and only while the answer is still the one shown.
#[test]
fn it_waits_for_the_texts_to_come() {
    for late in [0, 1] {
        for moved_on in [false, true] {
            let (mut s, x, y) = two(|x, y| if late == 0 { x.unfetched = true } else { y.unfetched = true });
            run(&mut s, "mail.select", json!({"id": y}));
            assert!(read(&s, y) && !read(&s, x));
            run(&mut s, "view.conversations", json!({"value": true}));
            assert!(!read(&s, x), "not here yet");
            if moved_on {
                run(&mut s, "mail.select", json!({"ids": []}));
            }
            s.mailbox.message_mut(if late == 0 { x } else { y }).unwrap().unfetched = false;
            // (As the window takes in what it fetched: outside a command.)
            let _ = crate::sync_driver::fetch::apply_fetch(&mut s, Default::default());
            assert_eq!(read(&s, x), !moved_on, "{late}");
        }
    }
}

#[test]
fn only_as_file_options_and_the_view_say() {
    for (command, params) in [
        ("view.conversations", json!({"value": false})),
        ("view.sort", json!({"by": "from"})),
        ("file.options", json!({"markReadOnOpen": false})),
        ("view.readingPane", json!({"value": "off"})),
    ] {
        let (mut s, x, y) = two(|_, _| {});
        run(&mut s, command, params);
        run(&mut s, "mail.select", json!({"id": y}));
        assert!(!read(&s, x), "{command}");
    }
    // In a window of its own it is read with the pane off too.
    let (mut s, x, y) = two(|_, _| {});
    run(&mut s, "view.readingPane", json!({"value": "off"}));
    run(&mut s, "mail.select", json!({"id": y, "open": true}));
    assert!(read(&s, x) && read(&s, y));
}

#[test]
fn it_waits_with_the_message_shown() {
    let (mut s, x, y) = two(|_, _| {});
    run(&mut s, "file.options", json!({"readDelay": 5}));
    run(&mut s, "mail.select", json!({"id": y}));
    assert!(!read(&s, x) && !read(&s, y));
    assert_eq!(s.read_waiting().map(|(id, _)| id), Some(y));
    assert_eq!(run(&mut s, "mail.markShownRead", json!({})), json!({"marked": true}));
    assert!(read(&s, x) && read(&s, y));
}

/// The ids of another mailbox are others.
#[test]
fn another_mailbox_starts_afresh() {
    let (mut s, x, y) = two(|_, _| {});
    run(&mut s, "mail.markUnread", json!({"ids": [x]}));
    assert!(s.kept_unread.contains(&x));
    let (other, ..) = two(|_, _| {});
    s.replace_mailbox(other.mailbox.clone(), None);
    assert!(s.kept_unread.is_empty() && s.read_along.is_none());
    run(&mut s, "folder.select", json!({"kind": "inbox"}));
    run(&mut s, "mail.select", json!({"id": y}));
    assert!(read(&s, x));
}

/// A command that fails leaves the wait for a text as it was.
#[test]
fn a_command_that_fails_keeps_the_wait() {
    let (mut s, x, y) = two(|x, _| x.unfetched = true);
    run(&mut s, "mail.select", json!({"id": y}));
    let waits = Some((y, vec![x]));
    assert_eq!(s.read_along, waits);
    assert!(s.run("mail.select", &json!({"id": 99_999})).is_err());
    assert_eq!(s.read_along, waits);
}

/// Found where it is last, and in one pass: a text made to be slow (the same word over and over)
/// takes no time to speak of.
#[test]
fn a_text_is_found_in_one_pass() {
    use super::read_along::found_last;
    assert_eq!(found_last("a b a b a c a b a", "a b a"), Some(6));
    assert_eq!(found_last("a a b a a a b", "a a b"), Some(4));
    assert_eq!(found_last("a b", "a b c"), None);
    assert_eq!(found_last("a b", ""), None);
    let (all, part) = ("a ".repeat(400_000), format!("{}b", "a ".repeat(200_000)));
    let start = std::time::Instant::now();
    assert_eq!(found_last(&all, &part), None);
    assert!(start.elapsed().as_secs() < 20, "word by word it would be 80 billion");
}

/// An answer read already marks nothing when it is looked at again.
#[test]
fn an_answer_already_read_leaves_it() {
    let (mut s, x, y) = two(|_, y| y.read = true);
    run(&mut s, "mail.select", json!({"id": y}));
    assert!(!read(&s, x) && !s.dirty);
}

/// The message a removal goes to is read, and what it carries: Undo brings back the one removed and
/// leaves them read (#2004).
#[test]
fn undoing_a_removal_leaves_them_read() {
    for delay in [0, 5] {
        let (mut s, ids) = session(|inbox| {
            let other = Message {
                subject: "Lunch".into(),
                message_id: "lunch@example.org".into(),
                references: vec![],
                in_reply_to: String::new(),
                ..mail(inbox, 3, "Lunch?", &[])
            };
            vec![mail(inbox, 1, FIRST, &[]), mail(inbox, 2, &outlook("Tuesday is fine.", FIRST), &[1]), other]
        });
        run(&mut s, "file.options", json!({"readDelay": delay, "afterRemoval": "below"}));
        run(&mut s, "mail.select", json!({"id": ids[2]}));
        run(&mut s, "mail.delete", json!({}));
        assert_eq!(s.sel.messages, [ids[1]]);
        if delay > 0 {
            run(&mut s, "mail.markShownRead", json!({}));
        }
        assert!(read(&s, ids[0]) && read(&s, ids[1]), "{delay}");
        run(&mut s, "edit.undo", json!({}));
        assert!(read(&s, ids[0]) && read(&s, ids[1]), "{delay}: Undo leaves them read");
    }
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A long message the owner sent to themselves counts once in its conversation (#3690) also while
//! its two texts are on disk, where line ends that differ give each a name of its own.

use mailcraft_model::FolderKind;

use super::*;

/// A mailbox saved at `path` with a message from the owner to themselves, in Sent Items as it was
/// written and in the Inbox as it arrived: `arrived` of its text and HTML. Both ids.
fn saved(path: &Path, arrived: impl Fn(&str) -> String) -> [Id; 2] {
    let mut mb = Mailbox::with_local_account("Avery Quinn", "avery@example.org");
    let account = mb.accounts[0].id;
    let me = Address::new("Avery Quinn", "avery@example.org");
    let text = "Milk, bread, a light bulb for the hall.\n".repeat(60);
    let html = format!("<p>{}</p>", text.replace('\n', "<br>\n"));
    assert!(text.len() > INLINE_MAX);
    let ids = [(FolderKind::Sent, text.clone(), html.clone()), (FolderKind::Inbox, arrived(&text), arrived(&html))].map(|(kind, text, html)| {
        let m = Message {
            folder: mb.folder_of_kind(account, kind).unwrap(),
            subject: "Shopping".into(),
            message_id: "q@example.org".into(),
            from: me.clone(),
            to: vec![me.clone()],
            date: 1_000,
            received: 1_000,
            body: mailcraft_model::Body { text, html: Some(html) },
            ..Default::default()
        };
        mb.add_message(m).unwrap()
    });
    save(path, &mb).unwrap();
    clear_cache();
    ids
}

/// What the reading pane and the list (by conversation, in the Inbox) count of it.
fn counted(s: &mut Session, here: Id) -> (Vec<Id>, usize) {
    s.run("view.conversations", &json!({"value": true})).unwrap();
    s.run("folder.select", &json!({"kind": "inbox"})).unwrap();
    (s.conversation(here).to_vec(), s.rows()[0].size())
}

#[test]
fn a_long_message_sent_to_oneself_counts_once_before_its_text_is_read_and_after() {
    let tmp = Temp::new("self-sent");
    let path = tmp.file();
    let [went, here] = saved(&path, |text| format!("{}\r\n", text.trim_end().replace('\n', "\r\n")));
    let mut s = session_without_bodies(&path);
    assert!([went, here].iter().all(|id| s.mailbox.message(*id).unwrap().body_is_kept()));
    assert_eq!(counted(&mut s, here), (vec![here], 1));
    assert!(s.mailbox.message(here).unwrap().body_is_kept(), "nothing was brought into memory for it");
    for loaded in [here, went] {
        s.load_for_display(loaded).unwrap();
        assert_eq!(counted(&mut s, here), (vec![here], 1));
    }
}

/// One that says something else is shown with what the owner sent, and so is one whose text can't be read.
#[test]
fn a_long_message_that_says_something_else_hides_nothing_while_its_text_is_on_disk() {
    let tmp = Temp::new("self-sent-forged");
    let path = tmp.file();
    let [went, here] = saved(&path, |text| text.replacen("Milk", "Wine", 1));
    assert_eq!(counted(&mut session_without_bodies(&path), here), (vec![went, here], 2));
    let [went, here] = saved(&path, |text| text.replace('\n', "\r\n"));
    let mut s = session_without_bodies(&path);
    s.content_source = Some(Arc::new(Unreadable));
    assert_eq!(counted(&mut s, here), (vec![went, here], 2));
}

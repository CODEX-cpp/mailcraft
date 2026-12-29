// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's changes to a contacts server's contacts while the folder of its cards can't be used:
//! what waits goes on waiting, and nothing new is begun that couldn't go up.

use super::*;

#[test]
fn a_change_waits_while_the_folder_of_cards_is_not_one_of_its_own() {
    let mut d = desk("linked");
    d.set("title", "Analyst");
    let (documents, elsewhere) = (crate::store::dav_dir(d.s.path.as_deref().unwrap()), d.dir.join("elsewhere"));
    crate::dav_raw::settle();
    std::fs::rename(&documents, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &documents).unwrap();
    for _ in 0..3 {
        assert!(d.send(Wire::Fine).is_empty());
    }
    assert!(d.said.is_empty(), "{:?}", d.said);
    assert_eq!((d.here().title.as_str(), d.note().unsure.is_none()), ("Analyst", true), "it waits, never sent");
    // Another is refused before anything of it is here.
    let id = d.ada();
    d.s.mailbox.contact_changes.clear();
    let before = d.s.mailbox.clone();
    let refused = d.s.run("people.edit", &json!({"id": id, "notes": "X"})).unwrap_err().to_string();
    assert!(refused.contains("Put a folder back in its place") && d.s.mailbox == before, "{refused}");
}

#[test]
fn a_change_that_waited_goes_up_once_the_folder_of_cards_is_back() {
    let mut d = desk("linked-back");
    d.set("title", "Analyst");
    let (documents, elsewhere) = (crate::store::dav_dir(d.s.path.as_deref().unwrap()), d.dir.join("elsewhere"));
    crate::dav_raw::settle();
    std::fs::rename(&documents, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &documents).unwrap();
    assert!(d.send(Wire::Fine).is_empty());
    std::fs::remove_file(&documents).unwrap();
    std::fs::rename(&elsewhere, &documents).unwrap();
    d.settle();
    assert!(d.server.one().contains("TITLE:Analyst") && d.server.one().contains(ODD));
}

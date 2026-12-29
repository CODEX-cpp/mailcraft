// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The owner's changes to a calendar server's events while the folder of its documents can't be used:
//! what waits goes on waiting, and nothing new is begun that couldn't go up.

use super::*;

#[test]
fn a_change_waits_while_the_folder_of_documents_is_not_one_of_its_own() {
    let (mut s, id, e, dir) = theirs_kept("linked");
    let file = s.path.clone().unwrap();
    s.run("calendar.edit", &json!({"id": e, "title": "Meins"})).unwrap();
    let (documents, elsewhere) = (crate::store::dav_dir(&file), dir.join("elsewhere"));
    crate::dav_raw::settle();
    std::fs::rename(&documents, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &documents).unwrap();
    assert!(updates(&mut s, id).is_empty(), "nothing is read from there");
    let said = apply(&mut s, id, None, vec![read(vec![], false, true, "t2")]);
    assert_eq!((said["kept"].clone(), s.mailbox.event_changes.len()), (json!([]), 1), "not given up");
    assert_eq!(titles(&s), ["Meins"]);
    // A read that brings the server's documents still brings its events; what is said of the folder is
    // what is said of any whose documents can't be let go of.
    apply(
        &mut s,
        id,
        Some(listing()),
        vec![read(vec![change("a.ics", "\"7\"", &event("a", 22, "Vom Server")), change("b.ics", "\"1\"", &event("b", 3, "B"))], true, true, "t3")],
    );
    assert_eq!((titles(&s), s.mailbox.event_changes.len()), (vec!["B".to_string(), "Meins".into()], 1));
    crate::dav_raw::settle();
    let said = s.take_refused_documents();
    assert!(said.named.len() == 1 && said.named[0].said.contains(".dav"), "{said:?}");
    // One more change is refused before anything of it is here, and so is a deletion.
    let b = s.mailbox.events.values().find(|e| e.title == "B").unwrap().id;
    for (command, params) in [("calendar.edit", json!({"id": b, "title": "C"})), ("calendar.delete", json!({"id": b}))] {
        let refused = s.run(command, &params).unwrap_err().to_string();
        assert!(refused.contains("isn't kept on this computer"), "{refused}");
    }
    assert_eq!((titles(&s), s.mailbox.event_changes.len()), (vec!["B".to_string(), "Meins".into()], 1));
    // With the folder back, the change goes up.
    std::fs::remove_file(&documents).unwrap();
    std::fs::rename(&elsewhere, &documents).unwrap();
    let up = updates(&mut s, id);
    assert!(up.len() == 1 && up[0].body.contains("SUMMARY:Meins") && up[0].body.contains("X-APPLE-TRAVEL-ADVISORY-BEHAVIOR"), "{up:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Every place where MailCraft removes a file or a folder is listed here, with why it can only be one of
//! its own: a new one fails this test until it says so. In a mailbox's folders a file goes through
//! `store::remove_within`, which looks at every step on the way to it
//! (`crates/engine/src/store_linked_tests.rs` runs each of those ways).
//!
//! It counts calls written out (`fs::remove_file(…)`) and no more: it doesn't see a file renamed over
//! another (`fs::rename`), one written over, or a function that removes handed on by its name.

use std::path::{Path, PathBuf};

/// The file, how many calls that remove something it has outside its tests, and what they are.
const REMOVING: &[(&str, usize, &str)] = &[
    (
        "crates/engine/src/store.rs",
        9,
        "remove_within itself; and by name: temporaries just made, what stands where a folder is made, folders emptied",
    ),
    ("crates/engine/src/dav_raw.rs", 5, "the temporary just written; the whole folder of an account let go of or brought, itself looked at"),
    ("crates/engine/src/store_convert.rs", 12, "the other form's files after a look at each folder; by name beside the mailbox"),
    ("crates/engine/src/store_before.rs", 2, "copies beside the mailbox named after a version of MailCraft"),
    ("crates/engine/src/store_stream.rs", 2, "the temporary just written"),
    ("crates/engine/src/words.rs", 3, "the word index, by name"),
    ("crates/engine/src/mark.rs", 1, "the file it just made"),
    ("crates/mobile/src/keep.rs", 2, "the app's own folder, given by the phone's system"),
    ("crates/net/src/update_download.rs", 6, "the download, by name; older ones by name in the folder itself"),
    ("crates/ui-egui/src/drag_out.rs", 4, "folders named as drag outs are, in the temporary folder"),
    ("apps/mailcraft/src/control_server.rs", 2, "the key file, by name"),
    ("apps/mailcraft/src/desktop_icons.rs", 2, "the temporary just written"),
    ("apps/mailcraft/src/install.rs", 1, "the probe it just made"),
    ("apps/mailcraft/src/opened_files.rs", 2, "the folder of opened attachments, looked at first"),
    ("apps/mailcraft/src/picture_cache.rs", 8, "the cache's own folder, looked at first"),
    ("apps/mailcraft/src/self_update.rs", 19, "the update's folders and files, by name"),
    ("apps/mailcraft/src/single_instance.rs", 3, "the file that tells of this window, by name"),
    ("apps/mailcraft/src/wipe.rs", 7, "all of MailCraft's data, each root looked at first"),
    // Tests, in files of their own that aren't called so.
    ("apps/mailcraft/src/ews_mail_flow.rs", 1, "a test"),
    ("apps/mailcraft/src/favorites_organisation_flow.rs", 1, "a test"),
    ("apps/mailcraft/src/graph_mail_flow.rs", 1, "a test"),
    ("apps/mailcraft/src/unconfirmed_flow.rs", 1, "a test"),
    ("apps/mailcraft/src/update_flow.rs", 3, "a test"),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().to_string());
        if path.is_dir() {
            if name != "tests" {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "tests.rs" {
            out.push(path);
        }
    }
}

/// The calls in `text` that remove something, up to its inline tests (which are its last part).
fn removing(text: &str) -> usize {
    let inline = |lines: &[&str]| {
        lines.first() == Some(&"#[cfg(test)]")
            && lines.iter().skip(1).find(|l| !l.starts_with("#[")).is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'))
    };
    let lines: Vec<&str> = text.lines().collect();
    let end = (0..lines.len()).find(|n| inline(&lines[*n..])).unwrap_or(lines.len());
    let calls =
        |l: &&str| ["remove_file", "remove_dir", "remove_dir_all"].iter().map(|call| l.matches(&format!("fs::{call}(")).count()).sum::<usize>();
    lines[..end].iter().filter(|l| !l.trim_start().starts_with("//")).map(calls).sum()
}

#[test]
fn every_place_that_removes_something_is_listed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let mut files = Vec::new();
    for top in ["crates", "apps"] {
        for e in std::fs::read_dir(root.join(top)).unwrap().flatten() {
            sources(&e.path().join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "the sources were found");
    let mut found: Vec<(String, usize)> = files
        .iter()
        .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"), removing(&std::fs::read_to_string(f).unwrap())))
        .filter(|(_, n)| *n > 0)
        .collect();
    let mut listed: Vec<(String, usize)> = REMOVING.iter().map(|(f, n, _)| (f.to_string(), *n)).collect();
    found.sort();
    listed.sort();
    let new: Vec<_> = found.iter().filter(|f| !listed.contains(f)).collect();
    let old: Vec<_> = listed.iter().filter(|f| !found.contains(f)).collect();
    assert!(
        new.is_empty() && old.is_empty(),
        "removals by file now: {new:?}; listed: {old:?}. In a mailbox's folders use store::remove_within; else say here why it can only be MailCraft's own"
    );
}

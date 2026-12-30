// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Every place where MailCraft removes a file or a folder is listed here, with why it can only be one of
//! its own: a new one fails this test until it says so. In a mailbox's folders a file goes through
//! `store::remove_within`, which looks at every step on the way to it
//! (`crates/engine/src/store_linked_tests.rs` runs each of those ways).
//!
//! So is every place that opens or writes a file by its name itself: a file beside a mailbox, or in its
//! folders, that is written into where it is goes through `store::open_own`, which opens a plain file and
//! never a link (`crates/engine/src/store_linked_files_tests.rs`); a new one is made by
//! `store::create_private` or `store::write_atomic`.
//!
//! It counts calls written out (`fs::remove_file(…)`, `OpenOptions::new(…)`) and no more: it doesn't see a
//! file renamed over another (`fs::rename`, which takes a link's place and never follows it), or a function
//! handed on by its name.

use std::path::{Path, PathBuf};

/// The file, how many calls that remove something it has outside its tests, and what they are.
const REMOVING: &[(&str, usize, &str)] = &[
    (
        "crates/engine/src/store.rs",
        10,
        "remove_within itself; and by name: temporaries just made, what stands where a folder is made, folders emptied, documents just copied",
    ),
    (
        "crates/engine/src/dav_raw.rs",
        7,
        "the temporary just written; what was brought half way, by name; the whole folder of an account let go of or brought, itself looked at",
    ),
    ("crates/engine/src/store_convert.rs", 11, "the other form's files after a look at each folder; by name beside the mailbox"),
    ("crates/engine/src/store_before.rs", 2, "copies beside the mailbox named after a version of MailCraft"),
    ("crates/engine/src/store_stream.rs", 2, "the temporary just written"),
    ("crates/engine/src/words.rs", 3, "the word index, by name"),
    ("crates/engine/src/mailbox_lock.rs", 2, "a link in the lock file's place, itself"),
    ("crates/engine/src/mark.rs", 1, "the file it just made"),
    ("crates/mobile/src/keep.rs", 2, "the app's own folder, given by the phone's system"),
    ("crates/net/src/update_download.rs", 8, "the download, by name; older ones by name in the folder itself"),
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

/// What opens or writes a file by its name, following a link.
const OPENS: &[&str] =
    &["OpenOptions::new(", "OpenOptions::default(", "File::options(", "File::create(", "File::create_new(", "fs::write(", "fs::copy("];

/// The file, how many calls of [`OPENS`] it has outside its tests, and why each needs no `store::open_own`.
const OPENING: &[(&str, usize, &str)] = &[
    ("crates/engine/src/store.rs", 2, "open_own itself, and create_private (a new file, never through a link)"),
    ("crates/engine/src/import_pst.rs", 1, "the import's report beside the mailbox, a new file only"),
    ("crates/engine/src/io.rs", 1, "reads a file named from outside"),
    ("crates/engine/src/mark.rs", 3, "a file saved where the owner said, or a new one; the mark on it"),
    ("crates/net/src/update_download.rs", 1, "the download, in the folder of updates in MailCraft's own data"),
    ("apps/mailcraft/src/control_server.rs", 1, "the key file, a new file only"),
    ("apps/mailcraft/src/desktop_icons.rs", 1, "the desktop's icons, a new file only"),
    ("apps/mailcraft/src/install.rs", 1, "a probe where the program is, a new file only"),
    ("apps/mailcraft/src/opened_files.rs", 1, "an opened attachment in the temporary folder, a new file only"),
    ("apps/mailcraft/src/recent_attachments.rs", 1, "reads a shortcut of Windows'"),
    ("apps/mailcraft/src/self_update.rs", 7, "the program itself and its updates, where it is installed or in folders made for them"),
    // A test, in a file of its own that isn't called so.
    ("apps/mailcraft/src/favorites_organisation_flow.rs", 1, "a test"),
];

/// What puts a file in a name's place, gives a file another name, or changes who may read it. None of them
/// follows a link at that name (but `set_permissions`); what counts is where the name itself comes from: the
/// mailbox file's is `store::standing`'s, never one resolved anew.
const PLACES: &[&str] = &["AtomicFile::create(", "write_atomic(", "fs::hard_link(", "fs::set_permissions("];

/// The file, how many calls of [`PLACES`] it has outside its tests, and where each gets its name.
const PLACING: &[(&str, usize, &str)] = &[
    ("crates/engine/src/store.rs", 8, "the mailbox file, by store::standing; a copy where the owner said; content by its hash; a name nothing has"),
    ("crates/engine/src/store_convert.rs", 2, "the mailbox file, by store::standing; what is noted beside it"),
    ("crates/engine/src/store_before.rs", 1, "a copy beside the mailbox file, at a name nothing has"),
    ("crates/engine/src/words.rs", 1, "the word index beside the mailbox file"),
    ("crates/ui-egui/src/report_problem.rs", 1, "a report where the owner said"),
    ("apps/mailcraft/src/main.rs", 1, "the settings, in MailCraft's own data"),
    ("apps/mailcraft/src/opened_files.rs", 3, "opened attachments in the temporary folder, looked at first"),
    ("apps/mailcraft/src/self_update.rs", 3, "the program's new version, just written"),
    ("apps/mailcraft/src/wipe.rs", 1, "what is to be removed and was refused"),
];

/// What writes a whole mailbox. Each is one of the ways that `every_way_a_mailbox_is_written_lands_in_its_place`
/// (`crates/engine/src/store_linked_files_tests.rs`) walks, over a plain mailbox, an encrypted one and one
/// whose folder was exchanged.
const WRITES: &[&str] = &[
    "store::save(",
    "store::save_within(",
    "store::save_elsewhere(",
    "store::save_new(",
    "store::save_copy(",
    "store::save_single(",
    "store::save_single_with(",
    "file::keep_unsaved(",
    ".submit(path",
    "save_locked(",
];

/// The file, how many calls of [`WRITES`] it has outside its tests, and which way each is, as the table names it.
const WRITING: &[(&str, usize, &str)] = &[
    ("crates/engine/src/store.rs", 3, "save; save_within; and what both call, itself"),
    ("crates/engine/src/cmd/file.rs", 6, "before another; elsewhere (2); unsaved; file.save; save as"),
    ("crates/engine/src/cmd/graph_switch.rs", 1, "backup"),
    ("crates/mobile/src/keep.rs", 1, "save"),
    ("crates/ui-egui/src/sending.rs", 1, "saver"),
    ("crates/ui-egui/src/lib.rs", 6, "saver (5); unsaved"),
    ("apps/mailcraft/src/main.rs", 1, "backup"),
    ("apps/mailcraft/src/graph_mail_flow.rs", 1, "save, in a test"),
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

/// The calls in `text` that remove something.
const REMOVES: &[&str] = &["fs::remove_file(", "fs::remove_dir(", "fs::remove_dir_all("];

/// How many of `calls` are in `text`, up to its inline tests (which are its last part).
fn count(text: &str, calls: &[&str]) -> usize {
    let inline = |lines: &[&str]| {
        lines.first() == Some(&"#[cfg(test)]")
            && lines.iter().skip(1).find(|l| !l.starts_with("#[")).is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'))
    };
    let lines: Vec<&str> = text.lines().collect();
    let end = (0..lines.len()).find(|n| inline(&lines[*n..])).unwrap_or(lines.len());
    // (`AtomicFile::create` makes a new file; a function's own name where it is made is no call.)
    let in_line = |l: &&str| {
        let l = if calls == OPENS { l.replace("AtomicFile::create(", "") } else { l.replace("fn write_atomic(", "") };
        calls.iter().map(|call| l.matches(call).count()).sum::<usize>()
    };
    lines[..end].iter().filter(|l| !l.trim_start().starts_with("//")).map(in_line).sum()
}

#[test]
fn every_place_that_removes_something_is_listed() {
    all_listed(REMOVES, REMOVING, "In a mailbox's folders use store::remove_within");
}

#[test]
fn every_place_that_opens_a_file_to_write_is_listed() {
    all_listed(OPENS, OPENING, "Beside a mailbox and in its folders use store::open_own, or store::create_private for a new file");
}

#[test]
fn every_place_that_puts_a_file_in_a_names_place_is_listed() {
    all_listed(PLACES, PLACING, "The mailbox file's own name is store::standing's");
}

#[test]
fn every_way_a_mailbox_is_written_is_in_the_table() {
    all_listed(WRITES, WRITING, "Add the way to the table");
}

fn all_listed(calls: &[&str], list: &[(&str, usize, &str)], instead: &str) {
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
        .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"), count(&std::fs::read_to_string(f).unwrap(), calls)))
        .filter(|(_, n)| *n > 0)
        .collect();
    let mut listed: Vec<(String, usize)> = list.iter().map(|(f, n, _)| (f.to_string(), *n)).collect();
    found.sort();
    listed.sort();
    let new: Vec<_> = found.iter().filter(|f| !listed.contains(f)).collect();
    let old: Vec<_> = listed.iter().filter(|f| !found.contains(f)).collect();
    assert!(new.is_empty() && old.is_empty(), "by file now: {new:?}; listed: {old:?}. {instead}; else say here why it can only be MailCraft's own");
}

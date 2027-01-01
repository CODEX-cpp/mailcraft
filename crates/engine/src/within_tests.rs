// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Files opened inside one folder stay inside it, whatever takes a folder's place after the path was
//! looked at.

use std::io::{ErrorKind, Read as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::mark::write_new_within;
use crate::within::Folder;

/// Takes the test's folder away at its end.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `files/sub/deep` with a file in it, and `outside/deep` beside `files` with one of the same name.
fn place() -> (Gone, PathBuf, Folder) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("mailcraft-within-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let base = dir.canonicalize().unwrap();
    for (folder, text) in [("files/sub/deep", "inside"), ("outside/deep", "outside")] {
        std::fs::create_dir_all(base.join(folder)).unwrap();
        std::fs::write(base.join(folder).join("note.txt"), text).unwrap();
    }
    let folder = Folder::open(&base.join("files")).unwrap();
    (Gone(base.clone()), base, folder)
}

fn text(folder: &Folder, real: &std::path::Path) -> std::io::Result<String> {
    let mut text = String::new();
    folder.read(real)?.read_to_string(&mut text).map(|_| text)
}

#[test]
fn files_in_the_folder_are_read_and_written_new() {
    let (_dir, _, folder) = place();
    let deep = folder.path().join("sub").join("deep");
    assert_eq!(text(&folder, &deep.join("note.txt")).unwrap(), "inside");
    write_new_within(&folder, &deep.join("new.eml"), b"new").unwrap();
    assert_eq!(std::fs::read(deep.join("new.eml")).unwrap(), b"new");
    write_new_within(&folder, &folder.path().join("top.eml"), b"top").unwrap();
    let again = write_new_within(&folder, &deep.join("new.eml"), b"over").unwrap_err();
    assert_eq!(again.kind(), ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(deep.join("new.eml")).unwrap(), b"new");
    assert!(folder.read(&deep).is_err(), "a folder is no file");
}

#[test]
fn a_path_that_is_not_in_the_folder_names_nothing() {
    let (_dir, base, folder) = place();
    let up = folder.path().join("sub").join("..").join("..").join("outside").join("x.eml");
    for path in [base.join("outside/x.eml"), up, folder.path().to_path_buf(), PathBuf::from("x.eml"), PathBuf::new()] {
        assert!(write_new_within(&folder, &path, b"x").is_err(), "{}", path.display());
        assert!(folder.read(&path).is_err(), "{}", path.display());
    }
    assert!(!base.join("outside/x.eml").exists());
}

/// Each folder on the way, and the folder itself, replaced by a link once the path is known.
#[cfg(unix)]
#[test]
fn a_link_put_in_a_folders_place_is_not_followed() {
    use std::os::unix::fs::symlink;
    for (swapped, to) in [("files/sub", "outside"), ("files/sub/deep", "outside/deep")] {
        let (_dir, base, folder) = place();
        let deep = folder.path().join("sub").join("deep");
        std::fs::rename(base.join(swapped), base.join("old")).unwrap();
        symlink(base.join(to), base.join(swapped)).unwrap();
        assert!(deep.join("note.txt").exists(), "the path leads outside now");
        assert!(text(&folder, &deep.join("note.txt")).is_err(), "{swapped}");
        assert!(write_new_within(&folder, &deep.join("new.eml"), b"x").is_err(), "{swapped}");
        assert!(!base.join("outside/deep/new.eml").exists(), "{swapped}");
    }
    // The folder itself: it is the one that was named, wherever its name leads.
    let (_dir, base, folder) = place();
    let sub = folder.path().join("sub");
    std::fs::rename(base.join("files"), base.join("old")).unwrap();
    std::fs::create_dir(base.join("outside/sub")).unwrap();
    symlink(base.join("outside"), base.join("files")).unwrap();
    write_new_within(&folder, &sub.join("new.eml"), b"x").unwrap();
    assert!(!base.join("outside/sub/new.eml").exists());
    assert!(base.join("old/sub/new.eml").exists());
    // A link, or a pipe, where the file was.
    let (_dir, base, folder) = place();
    let note = folder.path().join("sub").join("deep").join("note.txt");
    std::fs::remove_file(&note).unwrap();
    symlink(base.join("outside/deep/note.txt"), &note).unwrap();
    assert!(text(&folder, &note).is_err());
    assert_eq!(write_new_within(&folder, &note, b"x").unwrap_err().kind(), ErrorKind::AlreadyExists);
}

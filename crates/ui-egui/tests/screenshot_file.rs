// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A screenshot asked for without a `path` is the owner's alone: never at a fixed name in the
//! shared temp folder, never readable by others, never written through a link left there.

use mailcraft_ui_egui::control::{save_screenshot, write_private_screenshot};

fn image() -> egui::ColorImage {
    egui::ColorImage::new([3, 2], vec![egui::Color32::from_rgb(10, 20, 30); 6])
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn a_screenshot_without_a_path_is_a_private_png_in_a_folder_of_its_own() {
    let v = save_screenshot(&image(), None);
    assert_eq!(v["ok"], serde_json::json!(true), "{v}");
    assert_eq!((v["result"]["width"].as_u64(), v["result"]["height"].as_u64()), (Some(3), Some(2)));
    let path = std::path::PathBuf::from(v["result"]["path"].as_str().unwrap());
    let temp = std::env::temp_dir();
    // Not the old fixed name, and not straight in the shared folder.
    assert_ne!(path, temp.join("mailcraft-screenshot.png"));
    let dir = path.parent().unwrap().to_path_buf();
    assert_eq!(dir.parent(), Some(temp.as_path()));
    assert!(dir.file_name().unwrap().to_str().unwrap().starts_with("mailcraft-screenshot-"));
    // The owner still gets a readable PNG at the path the answer gives.
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(PNG));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |p: &std::path::Path| std::fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&dir), 0o700);
        assert!(std::fs::symlink_metadata(&dir).unwrap().file_type().is_dir());
    }
    // A second one never reuses the first's place.
    let w = save_screenshot(&image(), None);
    let second = std::path::PathBuf::from(w["result"]["path"].as_str().unwrap());
    assert_ne!(second.parent(), path.parent());
    for p in [&path, &second] {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_dir(p.parent().unwrap());
    }
}

#[cfg(unix)]
#[test]
fn a_link_left_at_the_old_name_is_never_written_through() {
    let temp = tempfile::tempdir().unwrap();
    let owner = tempfile::tempdir().unwrap();
    let target = owner.path().join("owner-file.txt");
    std::fs::write(&target, b"owner data").unwrap();
    let planted = temp.path().join("mailcraft-screenshot.png");
    std::os::unix::fs::symlink(&target, &planted).unwrap();

    let path = write_private_screenshot(temp.path(), PNG).unwrap();
    assert_ne!(path, planted);
    assert_eq!(std::fs::read(&target).unwrap(), b"owner data");
    assert!(std::fs::symlink_metadata(&planted).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    assert_eq!(path.parent().and_then(|d| d.parent()), Some(temp.path()));
}

#[cfg(unix)]
#[test]
fn the_screenshot_is_private_whatever_the_umask_lets_others_read() {
    use std::os::unix::fs::PermissionsExt as _;
    // A shared folder everyone writes to, as `/tmp` is.
    let temp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o1777)).unwrap();
    let path = write_private_screenshot(temp.path(), PNG).unwrap();
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode();
    assert_eq!(mode(&path) & 0o077, 0, "nobody else reads the picture");
    assert_eq!(mode(path.parent().unwrap()) & 0o077, 0, "nobody else opens its folder");
}

#[test]
fn a_temp_folder_that_cant_be_written_is_an_error_not_a_crash() {
    let missing = tempfile::tempdir().unwrap().path().join("gone");
    let e = write_private_screenshot(&missing, PNG).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_screenshot_given_a_path_still_goes_there() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot.png");
    let v = save_screenshot(&image(), path.to_str());
    assert_eq!(v["ok"], serde_json::json!(true), "{v}");
    assert_eq!(v["result"]["path"].as_str(), path.to_str());
    assert!(std::fs::read(&path).unwrap().starts_with(PNG));
}

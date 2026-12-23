// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Messages dragged out of the window are written as `.eml` files once the pointer is outside it.

use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use mailcraft_engine::Session;

use crate::mail_view::MessageDrag;
use crate::own_temp::TempPlace;
use crate::{MailApp, Services};

const NOW: i64 = 1_791_993_600;

/// Every drag out takes away what the run's earlier ones left, so the tests that write one take turns.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn app() -> MailApp {
    let mut a = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    a.autosave = false;
    a
}

/// A temporary folder of the test's own, in place of the system's.
fn temp() -> (tempfile::TempDir, TempPlace) {
    let dir = tempfile::tempdir().expect("a folder");
    let place = TempPlace::at(dir.path());
    (dir, place)
}

/// One frame of an 800 × 600 window with `events`.
fn frame(ctx: &egui::Context, events: Vec<Event>, then: impl FnOnce(&egui::Context)) {
    let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))), events, ..Default::default() };
    let mut then = Some(then);
    ctx.run_ui(raw, |ui| {
        if let Some(then) = then.take() {
            then(ui.ctx());
        }
    })
    .drop_without_applying_deltas();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// The window with a press inside it and a message being dragged, the pointer then at `to`.
fn dragging(a: &MailApp, ctx: &egui::Context, to: Pos2) {
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    frame(ctx, vec![Event::PointerMoved(pos2(100.0, 100.0)), button(pos2(100.0, 100.0), true)], |ctx| {
        egui::DragAndDrop::set_payload(ctx, MessageDrag(vec![id]));
    });
    frame(ctx, vec![Event::PointerMoved(to)], |_| {});
}

#[test]
fn while_the_pointer_is_inside_the_window_nothing_is_written() {
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    dragging(&a, &ctx, pos2(300.0, 300.0));
    frame(&ctx, vec![], |ctx| assert!(a.take_drag_out_in(&place, ctx).is_none()));
    assert!(egui::DragAndDrop::has_payload_of_type::<MessageDrag>(&ctx), "the drag inside the window goes on");
}

#[test]
fn a_pointer_that_grazes_the_edge_keeps_the_drag_inside_the_window() {
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    dragging(&a, &ctx, pos2(810.0, 300.0));
    frame(&ctx, vec![], |ctx| assert!(a.take_drag_out_in(&place, ctx).is_none()));
    assert!(egui::DragAndDrop::has_payload_of_type::<MessageDrag>(&ctx), "a move to a folder goes on");
}

#[test]
fn a_pointer_the_window_no_longer_knows_keeps_the_drag_inside_it() {
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    dragging(&a, &ctx, pos2(790.0, 300.0));
    frame(&ctx, vec![Event::PointerGone], |ctx| assert!(a.take_drag_out_in(&place, ctx).is_none()));
    assert!(egui::DragAndDrop::has_payload_of_type::<MessageDrag>(&ctx), "a move to a folder goes on");
}

#[test]
fn the_folder_is_new_the_owners_alone_and_its_files_are_known_as_ours() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (dir, place) = temp();
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    // What the folder was called before, there already: another user's, in a folder everyone
    // writes to, waiting for mail to be written in it.
    let guessed = dir.path().join(format!("mailcraft-drag-{}", std::process::id()));
    std::fs::create_dir(&guessed).expect("guessed folder");
    // Another running copy's folder, made a moment ago: a sweep leaves it alone.
    let other = place.folder("mailcraft-drag-").expect("other folder").keep();
    let out = dragged_out(&mut a, &place, &ctx, vec![id]).expect("written");
    assert_eq!(out.folder.parent(), Some(dir.path()));
    assert_ne!(out.folder, guessed);
    assert_eq!(std::fs::read_dir(&guessed).expect("still there").count(), 0, "nothing is written in it");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::symlink_metadata(&out.folder).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert!(super::drag_out::is_ours(&out.files[0]));
    assert!(!super::drag_out::is_ours(&other.join("0").join("a.eml")));
    assert!(!super::drag_out::is_ours(&guessed.join("0").join("a.eml")));
    assert!(other.exists(), "another copy's drag is not swept away");
    let (first, file) = (out.folder.clone(), out.files[0].clone());
    out.remove().unwrap();
    assert!(super::drag_out::is_ours(&file), "let go back over the window once its folder is gone");
    // The next drag has a folder of its own.
    let out = dragged_out(&mut a, &place, &ctx, vec![id]).expect("written");
    assert_ne!(out.folder, first);
    out.remove().unwrap();
}

#[test]
fn what_the_system_held_on_to_goes_with_the_next_drag() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    let held = dragged_out(&mut a, &place, &ctx, vec![id]).expect("written").folder;
    assert!(held.exists(), "never taken away");
    let out = dragged_out(&mut a, &place, &ctx, vec![id]).expect("written");
    assert!(!held.exists());
    assert!(out.files[0].exists());
    out.remove().unwrap();
}

#[test]
fn a_drag_out_whose_folder_cannot_be_made_writes_nothing_and_says_so() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (dir, _) = temp();
    let place = TempPlace::at(&dir.path().join("gone"));
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    assert!(dragged_out(&mut a, &place, &ctx, vec![id]).is_none());
    assert!(a.status_msg.as_ref().is_some_and(|(said, _)| said.contains("couldn't be dragged out")), "not dropped in silence");
}

/// The names a sweep takes for drag-out folders: today's, the process number of earlier versions
/// and the one name of the first builds; to the letter.
#[test]
fn only_a_drag_out_folders_own_names_are_swept() {
    let known = super::drag_out::is_drag_folder;
    for name in ["mailcraft-drag", "mailcraft-drag-7", "mailcraft-drag-4294967295", "mailcraft-drag-0123456789abCDEF"] {
        assert!(known(name), "{name}");
    }
    for name in ["mailcraft-drag-", "mailcraft-drag-and-drop", "mailcraft-dragon", "mailcraft-drag-12a", "mailcraft-drag-42949672951", "drag-12"] {
        assert!(!known(name), "{name}");
    }
}

#[test]
fn a_pointer_that_leaves_the_window_with_the_button_down_takes_the_message_as_an_eml() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    dragging(&a, &ctx, pos2(2000.0, 300.0));
    let mut taken = None;
    frame(&ctx, vec![], |ctx| taken = a.take_drag_out_in(&place, ctx));
    let out = taken.expect("written");
    assert_eq!(out.files.len(), 1);
    let file = &out.files[0];
    assert_eq!(file.extension().and_then(|e| e.to_str()), Some("eml"));
    let bytes = std::fs::read(file).expect("the file is there");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("Subject:") && text.contains("From:"), "it is a message: {text:.200}");
    assert!(!egui::DragAndDrop::has_payload_of_type::<MessageDrag>(&ctx), "the drag inside the window is over");
    let folder = out.folder.clone();
    out.remove().unwrap();
    assert!(!folder.exists(), "the folder goes with the drag");
}

#[test]
fn more_messages_than_the_most_are_left_out_and_the_status_bar_says_so() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    frame(&ctx, vec![Event::PointerMoved(pos2(100.0, 100.0)), button(pos2(100.0, 100.0), true)], |ctx| {
        egui::DragAndDrop::set_payload(ctx, MessageDrag(vec![id; 21]));
    });
    frame(&ctx, vec![Event::PointerMoved(pos2(2000.0, 300.0))], |_| {});
    let mut taken = None;
    frame(&ctx, vec![], |ctx| taken = a.take_drag_out_in(&place, ctx));
    let out = taken.expect("the first twenty are written");
    assert_eq!(out.files.len(), 20);
    assert!(a.status_msg.as_ref().is_some_and(|(said, _)| said.contains("couldn't be dragged out")), "the 21st is not dropped in silence");
    out.remove().unwrap();
}

/// The sample message dragged out, made one of an Exchange account that keeps no bytes it came as:
/// the kind Save Message As asks the server's copy of.
fn exchange_message(a: &mut MailApp) -> mailcraft_model::Id {
    let id = a.session.mailbox.messages.values().find(|m| !m.draft && !m.subject.trim().is_empty()).map(|m| m.id).expect("sample mail");
    let account = a.session.mailbox.message(id).expect("message").account;
    a.session.mailbox.account_mut(account).expect("account").kind = mailcraft_model::AccountKind::Exchange;
    let m = std::sync::Arc::make_mut(a.session.mailbox.messages.get_mut(&id).expect("message"));
    m.server = Some(mailcraft_model::sync::ServerMessage { id: "A1".into(), ..Default::default() });
    id
}

/// Drags `ids` out of the window and takes what is written.
fn dragged_out(a: &mut MailApp, place: &TempPlace, ctx: &egui::Context, ids: Vec<mailcraft_model::Id>) -> Option<super::drag_out::Outgoing> {
    frame(ctx, vec![Event::PointerMoved(pos2(100.0, 100.0)), button(pos2(100.0, 100.0), true)], |ctx| {
        egui::DragAndDrop::set_payload(ctx, MessageDrag(ids));
    });
    frame(ctx, vec![Event::PointerMoved(pos2(2000.0, 300.0))], |_| {});
    let mut taken = None;
    frame(ctx, vec![], |ctx| taken = a.take_drag_out_in(place, ctx));
    taken
}

#[test]
fn a_message_of_an_exchange_account_is_written_rebuilt_at_once_and_nothing_is_said() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    let id = exchange_message(&mut a);
    let m = a.session.mailbox.message(id).expect("message");
    assert!(mailcraft_engine::sync_driver::as_received::to_ask(&a.session, m), "one Save Message As asks the server for");
    let out = dragged_out(&mut a, &place, &ctx, vec![id]).expect("written");
    assert_eq!(out.files.len(), 1);
    let text = String::from_utf8_lossy(&std::fs::read(&out.files[0]).expect("the file is there")).into_owned();
    assert!(text.contains("Subject:") && text.contains("From:"), "it is a message: {text:.200}");
    assert!(a.status_msg.is_none(), "nothing was left out");
    out.remove().unwrap();
}

#[test]
fn a_message_that_cannot_be_written_is_left_out_and_the_status_bar_says_so() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    let id = exchange_message(&mut a);
    // Only its headers are here, as a listing brings it: it can't be saved as a message.
    std::sync::Arc::make_mut(a.session.mailbox.messages.get_mut(&id).expect("message")).unfetched = true;
    assert!(dragged_out(&mut a, &place, &ctx, vec![id]).is_none(), "nothing could be written");
    assert!(a.status_msg.as_ref().is_some_and(|(said, _)| said.contains("couldn't be dragged out")), "not dropped in silence");
}

#[test]
fn nothing_is_written_when_no_message_is_dragged() {
    let (mut a, ctx) = (app(), egui::Context::default());
    let (_dir, place) = temp();
    frame(&ctx, vec![Event::PointerMoved(pos2(100.0, 100.0)), button(pos2(100.0, 100.0), true)], |_| {});
    frame(&ctx, vec![Event::PointerMoved(pos2(2000.0, 300.0))], |_| {});
    frame(&ctx, vec![], |ctx| assert!(a.take_drag_out_in(&place, ctx).is_none()));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_taken_away_is_a_failure_said_and_one_gone_already_is_none() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("held");
    let file = folder.join("0").join("a.eml");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"Subject: a\r\n\r\n").unwrap();
    // (Its files can't be taken out of it, as when the system still holds one.)
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    let held = super::drag_out::Outgoing { folder: folder.clone(), files: vec![file] }.remove();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(held.is_err(), "the failure is told, not dropped");
    super::drag_out::Outgoing { folder: folder.clone(), files: Vec::new() }.remove().unwrap();
    assert!(!folder.exists());
    super::drag_out::Outgoing { folder, files: Vec::new() }.remove().unwrap();
}

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The groups of the message list (`Today`, `Yesterday`, `Last Week`) collapse to their heading:
//! their rows are not shown, and the arrows step over them.

use mailcraft_time::{Date, DateTime};
use serde_json::{Value, json};

use crate::list::hidden_rows;
use crate::{Session, sample};

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    Session::at(sample::mailbox(now, 0), now, 0)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

/// Where each group of the list starts, and the list's length.
fn starts(s: &mut Session) -> (Vec<usize>, usize) {
    let rows = s.rows();
    (rows.iter().enumerate().filter(|(_, r)| r.group.is_some()).map(|(i, _)| i).collect(), rows.len())
}

#[test]
fn a_collapsed_group_hides_its_rows_and_opens_again() {
    let mut s = session();
    let (starts, len) = starts(&mut s);
    assert!(starts.len() >= 3, "the sample has groups: {starts:?}");
    let rows = s.rows();
    assert!(hidden_rows(&s, &rows).iter().all(|h| !h), "nothing is collapsed to begin with");
    let group = rows[starts[1]].group.clone().unwrap();

    let out = run(&mut s, "mail.toggleGroup", json!({"group": group}));
    assert_eq!(out["collapsed"], true);
    let rows = s.rows();
    let end = starts.get(2).copied().unwrap_or(len);
    let hidden = hidden_rows(&s, &rows);
    let expected: Vec<bool> = (0..len).map(|i| (starts[1]..end).contains(&i)).collect();
    assert_eq!(hidden, expected, "the rows of that group, its first one too, and no others");

    let out = run(&mut s, "mail.toggleGroup", json!({"group": group}));
    assert_eq!(out["collapsed"], false);
    let rows = s.rows();
    assert!(hidden_rows(&s, &rows).iter().all(|h| !h), "opened again");
}

#[test]
fn a_heading_the_list_does_not_have_is_refused() {
    let mut s = session();
    for params in [json!({"group": "Last Century"}), json!({}), json!({"group": 5}), json!(null)] {
        assert!(s.run("mail.toggleGroup", &params).is_err(), "{params}");
    }
    assert!(s.view.collapsed.is_empty());
}

#[test]
fn the_arrows_step_over_the_rows_of_a_collapsed_group() {
    let mut s = session();
    let (starts, len) = starts(&mut s);
    assert!(starts.len() >= 3, "{starts:?}");
    let rows = s.rows();
    let (above, below) = (rows[starts[1] - 1].id, rows[starts.get(2).copied().filter(|n| *n < len).unwrap()].id);
    run(&mut s, "mail.toggleGroup", json!({"group": rows[starts[1]].group.clone().unwrap()}));

    // From the last row above the collapsed group, Down lands on the first one below it, and Up goes back.
    run(&mut s, "mail.select", json!({"id": above}));
    run(&mut s, "mail.next", json!({}));
    assert_eq!(s.sel.messages, [below], "stepped over the group");
    run(&mut s, "mail.previous", json!({}));
    assert_eq!(s.sel.messages, [above], "and back");
    // Home and End never land on a hidden row.
    run(&mut s, "mail.first", json!({}));
    assert_eq!(s.sel.messages, [rows[0].id]);
}

#[test]
fn another_folder_starts_with_every_group_open() {
    let mut s = session();
    let (starts, _) = starts(&mut s);
    let rows = s.rows();
    run(&mut s, "mail.toggleGroup", json!({"group": rows[starts[1]].group.clone().unwrap()}));
    assert_eq!(s.view.collapsed.len(), 1);
    let other = s.mailbox.folders.iter().find(|f| f.id != s.view.folder && f.kind == mailcraft_model::FolderKind::Sent).map(|f| f.id).unwrap();
    run(&mut s, "folder.select", json!({"id": other}));
    assert!(s.view.collapsed.is_empty(), "a folder of its own list");
}

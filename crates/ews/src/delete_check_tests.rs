// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A folder deleted for good here is deleted on the Exchange server only when the server holds
//! nothing in it or under it that the owner wasn't shown (AU3-H7), in the mailbox and in its
//! online archive (#3141), against the strict stand-in. Every name and id is invented.

use std::future::Future;
use std::sync::atomic::AtomicBool;

use mailcraft_model::sync::{ChangeOutcome, EwsMailRequest, EwsMailResult, FolderChange, GraphFolder, Shown};

use crate::hierarchy::hierarchy_tests::Flagged;
use crate::standin::{AUTHORIZATION, StandIn, State, block_on};
use crate::*;

const URL: &str = "https://mail.example.org/EWS/Exchange.asmx";

fn client() -> Client {
    Client::new(URL, Secret::new(AUTHORIZATION)).unwrap()
}

fn request(changes: Vec<FolderChange>) -> EwsMailRequest {
    EwsMailRequest { email: "ada@example.org".into(), url: URL.into(), inbox_pass: false, changes, ..Default::default() }
}

fn run_with<E: HttpExchange>(exchange: &E, changes: Vec<FolderChange>) -> EwsMailResult {
    run_of(exchange, &request(changes))
}

fn run_of<E: HttpExchange>(exchange: &E, request: &EwsMailRequest) -> EwsMailResult {
    let mut all = EwsMailResult::default();
    block_on(sync_mail(&client(), exchange, request, &AtomicBool::new(false), &mut |_| true, &mut |piece| all.absorb(piece))).unwrap();
    all
}

/// A stand-in with "Old projects" in Deleted Items, a subfolder "2025" in it, and two messages in
/// each; the ids of the two folders and of the four messages.
fn standin() -> (StandIn, String, String, Vec<String>) {
    let standin = StandIn::new();
    let mut s = standin.state();
    let deleted = s.folder_id("deleteditems").unwrap();
    let top = s.add_folder("Old projects");
    let sub = s.add_folder("2025");
    for (id, parent) in [(&top, &deleted), (&sub, &top)] {
        if let Some(f) = s.folders.iter_mut().find(|f| f.id == *id) {
            f.parent = parent.clone();
        }
    }
    let messages = (0..4).map(|n| s.deliver(if n < 2 { &top } else { &sub }, &format!("Plan {n}"), true)).collect();
    drop(s);
    (standin, top, sub, messages)
}

/// [`standin`], whose mailbox has an online archive too, with the folders in the Deleted Items of
/// that when `archive`, and else in the mailbox's.
fn standin_in(archive: bool) -> (StandIn, String, String, Vec<String>) {
    let made = standin();
    let mut s = made.0.state();
    s.add_archive(true);
    let deleted = s.folder_id(if archive { "archivedeleteditems" } else { "deleteditems" }).unwrap();
    put(&mut s, &made.1, &deleted);
    drop(s);
    made
}

/// Puts the folder `id` in the folder `parent`.
fn put(s: &mut State, id: &str, parent: &str) {
    s.folders.iter_mut().filter(|f| f.id == id).for_each(|f| f.parent = parent.to_owned());
}

/// Makes a folder of the class `class` in the folder `parent`; its id.
fn add(s: &mut State, name: &str, class: &str, parent: &str) -> String {
    let id = s.add_folder(name);
    put(s, &id, parent);
    s.folders.iter_mut().filter(|f| f.id == id).for_each(|f| f.class = class.to_owned());
    id
}

fn delete(top: &str, folders: &[&String], messages: &[String]) -> FolderChange {
    let shown = Shown::of("Old projects", folders.iter().map(|f| f.as_str()), messages.iter().map(String::as_str));
    FolderChange::Delete { id: top.to_owned(), shown }
}

fn still_there(standin: &StandIn, id: &str) -> bool {
    standin.state().folders.iter().any(|f| f.id == id)
}

#[test]
fn a_folder_as_it_was_shown_is_deleted() {
    let (standin, top, sub, messages) = standin();
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(matches!(result.changes[0].outcome, ChangeOutcome::Done { .. }), "{:?}", result.changes);
    assert_eq!(standin.state().deletes, ["SoftDelete"]);
    assert!(!still_there(&standin, &top));
}

#[test]
fn mail_that_arrived_since_keeps_the_folder_and_says_how_much() {
    let (standin, top, sub, messages) = standin();
    standin.state().deliver(&top, "Arrived since", false);
    standin.state().deliver(&sub, "Arrived since too", false);
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 2 }, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty(), "nothing was deleted");
    assert!(still_there(&standin, &top) && still_there(&standin, &sub));
    // The folder list is read afresh, so that the folder comes back.
    assert!(result.folders.as_ref().is_some_and(|f| f.afresh && f.changed.iter().any(|f| f.id == top)));
}

#[test]
fn a_folder_made_elsewhere_under_it_keeps_it() {
    let (standin, top, sub, messages) = standin();
    {
        let mut s = standin.state();
        let made = s.add_folder("Made on the phone");
        if let Some(f) = s.folders.iter_mut().find(|f| f.id == made) {
            f.parent = sub.clone();
        }
    }
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 1 }, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
    assert!(still_there(&standin, &top));
}

#[test]
fn a_folder_under_it_the_list_cant_read_keeps_it() {
    let (standin, top, sub, messages) = standin();
    {
        // A folder of mail with no name to read, made elsewhere under the subfolder.
        let mut s = standin.state();
        let made = s.add_folder("   ");
        if let Some(f) = s.folders.iter_mut().find(|f| f.id == made) {
            f.parent = sub.clone();
        }
    }
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(matches!(&result.changes[0].outcome, ChangeOutcome::Refused { why } if why.contains("check")), "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
    assert!(still_there(&standin, &top));
}

#[test]
fn a_deletion_from_before_that_says_nothing_shown_goes_only_for_an_empty_folder() {
    let (standin, top, _, _) = standin();
    let result = run_with(&standin, vec![FolderChange::Delete { id: top.clone(), shown: Shown::default() }]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 5 }, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
}

/// Answers every request of the operation with a fault: the check can't be made.
struct Failing<'a>(&'a StandIn, &'a str);

impl HttpExchange for Failing<'_> {
    fn exchange(&self, request: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let done = block_on(self.0.exchange(request)).unwrap();
        let fail = body.contains(&format!("<m:{}", self.1));
        std::future::ready(if fail { Ok(HttpResponse::new(500, b"<oops/>".to_vec())) } else { done })
    }
}

#[test]
fn a_check_that_fails_deletes_nothing() {
    for archive in [false, true] {
        for op in ["SyncFolderHierarchy", "SyncFolderItems"] {
            let (standin, top, sub, messages) = standin_in(archive);
            let changes = vec![delete(&top, &[&top, &sub], &messages)];
            let result = run_of(&Failing(&standin, op), &EwsMailRequest { archive, ..request(changes) });
            let outcome = &result.changes[0].outcome;
            assert!(matches!(outcome, ChangeOutcome::Refused { why } if why.contains("check")), "archive {archive}, {op}: {outcome:?}");
            assert!(standin.state().deletes.is_empty(), "archive {archive}, {op}");
            assert!(still_there(&standin, &top), "archive {archive}, {op}");
        }
    }
}

/// A server that can't be reached.
struct Away;

impl HttpExchange for Away {
    fn exchange(&self, _: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        std::future::ready(Err(TransportError::Unreachable))
    }
}

#[test]
fn a_server_that_cant_be_reached_takes_nothing_for_done() {
    let (_, top, sub, messages) = standin();
    let result = run_with(&Away, vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(result.changes.is_empty(), "the deletion waits: {:?}", result.changes);
}

#[test]
fn a_folder_already_gone_on_the_server_is_gone() {
    let (standin, top, sub, messages) = standin();
    standin.state().delete_folder(&top);
    standin.state().deletes.clear();
    let result = run_with(&standin, vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, ChangeOutcome::Gone, "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
}

/// A server whose answer to a page of more than one change is too heavy to read (#964's kind).
struct Heavy<'a>(&'a StandIn);

impl HttpExchange for Heavy<'_> {
    fn exchange(&self, request: &HttpRequest) -> impl Future<Output = Result<HttpResponse, TransportError>> {
        let body = String::from_utf8_lossy(request.body());
        if body.contains("SyncFolderItems") && !body.contains("<m:MaxChangesReturned>1</m:MaxChangesReturned>") {
            return std::future::ready(Err(TransportError::BodyTooLarge));
        }
        std::future::ready(block_on(self.0.exchange(request)).unwrap())
    }
}

/// The check reads a folder whose pages are too heavy in smaller ones, as a run does, rather
/// than refusing the deletion every run (#2417).
#[test]
fn a_folder_whose_pages_are_too_heavy_is_checked_in_smaller_ones() {
    let (standin, top, sub, messages) = standin();
    let result = run_with(&Heavy(&standin), vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(matches!(result.changes[0].outcome, ChangeOutcome::Done { .. }), "{:?}", result.changes);
    assert!(!still_there(&standin, &top));
    // And mail that arrived since still keeps it.
    let (standin, top, sub, messages) = self::standin();
    let result = run_with(&Heavy(&standin), vec![delete(&top, &[&top, &sub], &messages[..3])]);
    assert!(!matches!(result.changes[0].outcome, ChangeOutcome::Done { .. }), "{:?}", result.changes);
    assert!(still_there(&standin, &top));
}

/// The check reads the folder list on past a page that says `0`, or text that is neither true nor
/// false (#3001), so a folder made elsewhere under the one to delete, which only the next page
/// has, keeps it. Before, the list ended at that page, the folder went unseen, and the deletion
/// took it on the server. In the online archive too, whose every page is asked of the archive's
/// list (#3141).
#[test]
fn a_folder_under_it_that_only_the_lists_next_page_has_keeps_it() {
    for (archive, first) in [(false, "0"), (false, "yes"), (true, "0"), (true, "yes")] {
        let case = format!("archive {archive}, {first:?}");
        let (standin, top, sub, messages) = standin_in(archive);
        let flags = [first, "1"];
        let server = Flagged::new(&standin, &flags).later("Made on the phone", Some(&sub));
        let changes = vec![delete(&top, &[&top, &sub], &messages)];
        let result = run_of(&server, &EwsMailRequest { archive, ..request(changes) });
        assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 1 }, "{case}: {:?}", result.changes);
        assert!(standin.state().deletes.is_empty(), "{case}: nothing was deleted");
        let made = standin.state().folders.iter().find(|f| f.name == "Made on the phone").map(|f| f.id.clone()).unwrap();
        assert!(still_there(&standin, &top) && still_there(&standin, &made), "{case}");
        // The folder list is read afresh, and has it.
        assert!(result.folders.as_ref().is_some_and(|f| f.afresh && f.changed.iter().any(|f| f.id == made)), "{case}: {:?}", result.folders);
    }
}

/// A server whose folder list says `0` on every page is asked for at most `MAX_HIERARCHY_PAGES` of
/// them by the check: then the check is no check, and the folder stays on the server (#3001). The
/// folder list read afresh after it stops there too, and no list is taken in.
#[test]
fn a_folder_list_that_always_says_0_keeps_the_folder() {
    let (standin, top, sub, messages) = standin();
    let server = Flagged::new(&standin, &["0"]);
    let result = run_with(&server, vec![delete(&top, &[&top, &sub], &messages)]);
    assert!(matches!(&result.changes[0].outcome, ChangeOutcome::Refused { why } if why.contains("check")), "{:?}", result.changes);
    assert!(standin.state().deletes.is_empty());
    assert!(still_there(&standin, &top) && still_there(&standin, &sub));
    assert_eq!(server.answers(), 2 * crate::run::MAX_HIERARCHY_PAGES);
    assert!(result.folders.is_none());
    assert!(result.errors.iter().any(|line| line == "Couldn't read the folders from the server"), "{:?}", result.errors);
}

/// A folder the check keeps on the server comes back in the folder list the same run reads afresh,
/// however many pages that list takes, as long as the check could read them all (#3087): both
/// follow it up to `MAX_HIERARCHY_PAGES`. Before, the check read up to 50 pages and the run up to
/// 20, so on a list of 26 whose second page had a folder under the one to delete, the folder was
/// kept and said to come back, and the run couldn't read the list: it didn't come back, and with
/// the list's state let go, no later full run read any folder's mail. (A run that only goes up
/// takes no list in: the folder comes back in the next run that reads the folder list.)
#[test]
fn a_folder_kept_on_a_long_folder_list_comes_back_in_the_same_run() {
    for more in ["false", "0"] {
        for pages in [26, crate::run::MAX_HIERARCHY_PAGES] {
            let case = format!("{more:?}, {pages} pages");
            let (standin, top, sub, messages) = standin();
            let flags: Vec<&str> = std::iter::repeat_n(more, pages - 1).chain(["1"]).collect();
            let server = Flagged::new(&standin, &flags).later("Made on the phone", Some(&sub));
            let result = run_with(&server, vec![delete(&top, &[&top, &sub], &messages)]);
            assert_eq!(result.changes[0].outcome, ChangeOutcome::NotShown { items: 1 }, "{case}: {:?}", result.changes);
            assert!(standin.state().deletes.is_empty(), "{case}: nothing was deleted");
            let made = standin.state().folders.iter().find(|f| f.name == "Made on the phone").map(|f| f.id.clone()).unwrap();
            let listed = |id: &String| result.folders.as_ref().is_some_and(|f| f.afresh && f.changed.iter().any(|f| f.id == *id));
            assert!(listed(&top) && listed(&sub) && listed(&made), "{case}: {:?}, {:?}", result.errors, result.folders);
            assert!(!result.errors.iter().any(|line| line == "Couldn't read the folders from the server"), "{case}: {:?}", result.errors);
            // The check read the list to its end, and so did the run.
            assert_eq!(server.answers(), 2 * pages, "{case}");
        }
    }
}

/// What happens on the server between the deletion here and the run: to the folder and to the one
/// under it, by their ids.
type Since = fn(&mut State, &str, &str);

/// Deletes the folder for good after each of `cases`, in the mailbox and in its online archive, in
/// a run that reads and in one that only goes up, and holds each to its outcome: deleted when it
/// is `Done`; kept when the check keeps it, and back in the folder list the same run reads afresh
/// when it reads; and every folder list asked for the store's own.
fn in_each_store(cases: &[(&str, Since, ChangeOutcome)]) {
    let mut wrong = Vec::new();
    for (root, archive) in [("msgfolderroot", false), ("archivemsgfolderroot", true)] {
        for push_only in [false, true] {
            for (case, since, outcome) in cases {
                let (standin, top, sub, messages) = standin_in(archive);
                since(&mut standin.state(), &top, &sub);
                let changes = vec![delete(&top, &[&top, &sub], &messages)];
                let result = run_of(&standin, &EwsMailRequest { archive, push_only, ..request(changes) });
                // The tops of the folder lists asked for: the check's, and the read afresh of a run
                // that reads, which has a folder that was kept.
                let kept = matches!(outcome, ChangeOutcome::NotShown { .. } | ChangeOutcome::Refused { .. });
                let back = kept && !push_only;
                let state = standin.state();
                let lists = state.requests.iter().filter(|r| r.operation == "SyncFolderHierarchy");
                let of_its_own = lists.map(|r| r.body.contains(&format!("Id=\"{root}\""))).collect::<Vec<_>>();
                let is_back = result.folders.as_ref().is_some_and(|f| f.afresh && f.changed.iter().any(|f| f.id == top));
                let got = (&result.changes[0].outcome, state.deletes.len(), state.folders.iter().any(|f| f.id == top), of_its_own, is_back);
                let want = (outcome, usize::from(matches!(outcome, ChangeOutcome::Done { .. })), kept, vec![true; 1 + usize::from(back)], back);
                if got != want {
                    wrong.push(format!("{root}, only up {push_only}, {case}: {got:?}, not {want:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// A folder of the online archive is checked against the archive's folder list, and one of the
/// mailbox against the mailbox's (#3141). Before, the check read the mailbox's list for both: a
/// folder of the archive is never in it, so it was taken for gone, and its deletion was dropped
/// with the folder still on the server.
#[test]
fn a_folder_is_checked_against_the_folder_list_of_its_own_store() {
    in_each_store(&[
        ("as it was shown", |_, _, _| {}, ChangeOutcome::Done { folder: GraphFolder::default() }),
        (
            "mail since",
            |s, top, sub| {
                s.deliver(top, "Arrived since", false);
                s.deliver(sub, "Arrived since too", false);
            },
            ChangeOutcome::NotShown { items: 2 },
        ),
        (
            "a folder made elsewhere",
            |s, _, sub| {
                add(s, "Made on the phone", "IPF.Note", sub);
            },
            ChangeOutcome::NotShown { items: 1 },
        ),
        (
            "gone already",
            |s, top, _| {
                s.delete_folder(top);
            },
            ChangeOutcome::Gone,
        ),
    ]);
}

/// The outcome of a check that couldn't be finished.
fn unchecked() -> ChangeOutcome {
    ChangeOutcome::Refused { why: "what the server holds in it couldn't be checked first, so nothing was deleted".into() }
}

/// A folder that isn't a mail folder isn't shown here, and may hold mail, or a mail folder (which
/// is shown elsewhere): one under the folder keeps it (#3141). Before, the check passed over it,
/// and the deletion took it, and what lay in it, on the server.
#[test]
fn a_folder_under_it_that_isnt_a_mail_folder_keeps_it() {
    in_each_store(&[
        (
            "mail in a folder of another class",
            |s, _, sub| {
                let imported = add(s, "Clients", "IPF.Imap", sub);
                s.deliver(&imported, "Never shown", false);
            },
            unchecked(),
        ),
        (
            "a mail folder in a folder of another class",
            |s, top, _| {
                let journal = add(s, "Journal", "IPF.Journal", top);
                let letters = add(s, "Letters", "IPF.Note", &journal);
                s.deliver(&letters, "Shown elsewhere", false);
            },
            unchecked(),
        ),
        (
            "a calendar",
            |s, top, _| {
                add(s, "Team calendar", "IPF.Appointment", top);
            },
            unchecked(),
        ),
        (
            "a calendar beside it",
            |s, top, _| {
                let deleted = s.folders.iter().find(|f| f.id == top).map(|f| f.parent.clone()).unwrap();
                add(s, "Team calendar", "IPF.Appointment", &deleted);
            },
            ChangeOutcome::Done { folder: GraphFolder::default() },
        ),
    ]);
}

/// A server that doesn't say where its calendar lies.
struct Placeless<'a>(&'a StandIn);

impl HttpExchange for Placeless<'_> {
    async fn exchange(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let reply = self.0.exchange(request).await?;
        let text = String::from_utf8_lossy(reply.body()).into_owned();
        let Some((before, calendar)) = text.split_once("<t:CalendarFolder>") else { return Ok(reply) };
        let calendar = calendar.replacen("<t:ParentFolderId ", "<t:Elsewhere ", 1);
        Ok(HttpResponse::new(reply.status(), format!("{before}<t:CalendarFolder>{calendar}").into_bytes()))
    }
}

/// One that isn't a mail folder and whose place the list doesn't say may lie under the folder, as
/// a mail folder that can't be read may: it keeps it (#3141).
#[test]
fn a_folder_that_isnt_a_mail_folder_and_has_no_place_keeps_it() {
    let (standin, top, sub, messages) = standin();
    let result = run_with(&Placeless(&standin), vec![delete(&top, &[&top, &sub], &messages)]);
    assert_eq!(result.changes[0].outcome, unchecked());
    assert!(standin.state().deletes.is_empty());
    assert!(still_there(&standin, &top));
}

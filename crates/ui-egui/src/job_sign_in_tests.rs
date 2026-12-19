// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A job's renewed tokens are kept only for the sign-in it was started with (GHSA-m8gv-9w82-whgj).
//!
//! One row for every kind of job that brings tokens back: it starts for a Microsoft account (a
//! shared mailbox's job, with its owner's sign-in), the owner changes the account to sign in with
//! an own identity provider while it runs, and its answer comes with a renewed refresh token.
//! Nothing of it is remembered or kept in memory, and the next sign-in hands it to nobody. The same
//! row with the account left as it was keeps the renewed token, as always. Hosts are fakes that
//! keep every job for the test to answer; every address is invented.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use mailcraft_engine::Session;
use mailcraft_model::remote::EventsDownload;
use mailcraft_model::remote_rules::RulesDownload;
use mailcraft_model::remote_tasks::TasksDownload;
use mailcraft_model::sync::{FolderListing, GraphFolder, GraphMailResult, MessagePage, SyncRequest, SyncResult, Tokens};
use mailcraft_model::{FolderKind, Id, Mailbox};
use serde_json::json;

use crate::auto_replies::{AutoRepliesJob, AutoRepliesResult};
use crate::category_sync::{CategoriesJob, CategoriesResult};
use crate::jobs::JobKind;
use crate::rule_sync::{RulesJob, RulesResult};
use crate::task_sync::{TasksJob, TasksResult};
use crate::{CalendarCheckRequest, CalendarCheckResult, FreeBusyRequest, FreeBusyResult, GraphRequest, GraphResult, MailApp, SecretStore, Services};

const NOW: i64 = 1_791_993_600;
const OWNER: &str = "noor@example.org";
/// The refresh token the job renewed: the Microsoft sign-in's.
const RENEWED: &str = "renewed-microsoft-refresh";
const RENEWED_ACCESS: &str = "renewed-microsoft-access";
const PROVIDER_TOKEN_URL: &str = "https://idp.provider.example/token";

type Kept<R, A> = Arc<Mutex<Vec<(R, mpsc::Sender<A>)>>>;

#[derive(Clone, Default)]
struct Hosts {
    sync: Kept<SyncRequest, SyncResult>,
    graph: Kept<GraphRequest, GraphResult>,
    tasks: Kept<TasksJob, TasksResult>,
    rules: Kept<RulesJob, RulesResult>,
    categories: Kept<CategoriesJob, CategoriesResult>,
    replies: Kept<AutoRepliesJob, AutoRepliesResult>,
    free_busy: Kept<FreeBusyRequest, FreeBusyResult>,
    check: Kept<CalendarCheckRequest, CalendarCheckResult>,
}

/// The first job the host was handed (the one started before the edit).
fn first<R, A>(kept: &Kept<R, A>) -> (R, mpsc::Sender<A>) {
    let mut all = kept.lock().unwrap();
    assert!(!all.is_empty(), "the host was handed a job");
    all.remove(0)
}

macro_rules! keep {
    ($slot:expr, $kept:expr) => {{
        let kept = $kept.clone();
        $slot = Some(Box::new(move |request| {
            let (tx, rx) = mpsc::channel();
            kept.lock().unwrap().push((request, tx));
            rx
        }));
    }};
}

/// The system's credential store.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Store {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), mailcraft_host::SecretError> {
        self.0.lock().unwrap().insert(key.into(), secret.into());
        Ok(())
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

impl Store {
    fn holds(&self, secret: &str) -> bool {
        self.0.lock().unwrap().values().any(|s| s == secret)
    }
}

fn tokens(access: &str, refresh: &str) -> Tokens {
    Tokens { access: access.into(), refresh: refresh.into(), expires_at: mailcraft_time::now() + 3_600, ..Default::default() }
}

/// A Microsoft account signed in this session, with a shared mailbox, every host keeping its jobs.
fn window() -> (MailApp, Id, Id, Hosts, Store) {
    let mut app = MailApp::new(Session::at(Mailbox::with_local_account("", ""), NOW, 0), Services::default());
    app.autosave = false;
    app.ui.remember_sign_in = true;
    let store = Store::default();
    app.services.secrets = Some(Arc::new(store.clone()));
    let hosts = Hosts::default();
    keep!(app.services.sync, hosts.sync);
    keep!(app.services.graph, hosts.graph);
    keep!(app.services.graph_tasks, hosts.tasks);
    keep!(app.services.graph_rules, hosts.rules);
    keep!(app.services.graph_categories, hosts.categories);
    keep!(app.services.graph_auto_replies, hosts.replies);
    keep!(app.services.free_busy, hosts.free_busy);
    keep!(app.services.check_calendar, hosts.check);
    // (A sign-in asked for after the edit goes nowhere: its request is looked at below.)
    app.services.sign_in = Some(Box::new(|_| mpsc::channel().1));
    let owner = app.execute("account.add", json!({"email": OWNER, "kind": "microsoft"})).unwrap()["id"].as_u64().unwrap();
    let shared =
        app.execute("account.addSharedMailbox", json!({"account": owner, "address": "support@example.org"})).unwrap()["id"].as_u64().unwrap();
    for (account, email) in [(owner, OWNER), (shared, "support@example.org")] {
        seed_inbox(&mut app, account, email);
    }
    app.tokens.insert(owner, tokens("own-access", "ref-1"));
    app.graph_tokens.insert(owner, tokens("own-access", "ref-1"));
    (app, owner, shared, hosts, store)
}

/// Give `account` an Inbox known to the server, with a delta link.
fn seed_inbox(app: &mut MailApp, account: Id, email: &str) {
    let folders = vec![GraphFolder { id: format!("in-{account}"), name: "Inbox".into(), kind: FolderKind::Inbox, ..Default::default() }];
    let link = format!("https://graph.microsoft.com/v1.0/me/mailFolders/in-{account}/messages/delta?$deltatoken=one");
    let pages = vec![MessagePage { folder: format!("in-{account}"), link, caught_up: true, ..Default::default() }];
    let seed =
        GraphMailResult { account, email: email.into(), listing: Some(FolderListing { folders, complete: true }), pages, ..Default::default() };
    mailcraft_engine::cmd::graph_mail::apply_graph_mail(&mut app.session, seed).unwrap();
}

/// The owner has `owner` sign in with an own identity provider instead of Microsoft.
fn to_own_provider(app: &mut MailApp, owner: Id) {
    let edit = app.execute(
        "account.edit",
        json!({
            "id": owner, "kind": "imap",
            "incoming": {"host": "imap.provider.example", "port": 993}, "outgoing": {"host": "smtp.provider.example", "port": 465},
            "auth": "oauth2", "provider": "custom", "clientId": "provider-client",
            "issuer": "https://idp.provider.example", "authorizeUrl": "https://idp.provider.example/authorize",
            "tokenUrl": PROVIDER_TOKEN_URL
        }),
    );
    assert!(edit.is_ok(), "{edit:?}");
    assert!(!app.tokens.contains_key(&owner) && !app.graph_tokens.contains_key(&owner), "the edit forgets the old sign-in");
}

/// The kinds of job whose answer brings tokens back.
const KINDS: &[JobKind] = &[
    JobKind::Graph,
    JobKind::Inbox,
    JobKind::Shared,
    JobKind::Calendar,
    JobKind::CalendarCheck,
    JobKind::FreeBusy,
    JobKind::Tasks,
    JobKind::Rules,
    JobKind::Categories,
    JobKind::AutoReplies,
];

/// A calendar of `account`'s server, for asking about other people's time.
fn free_busy_calendar(app: &mut MailApp, account: Id) -> Id {
    mailcraft_engine::cmd::remote::ensure_shared_calendars(&mut app.session);
    let mb = &mut app.session.mailbox;
    if let Some(c) = mb.calendars.iter().find(|c| c.origin.account == account) {
        return c.id;
    }
    let id = mb.calendars.iter().map(|c| c.id).chain(mb.messages.keys().copied()).max().unwrap_or(0) + 1_000;
    let calendar = mailcraft_model::Calendar {
        id,
        name: "Calendar".into(),
        visible: true,
        origin: mailcraft_model::remote::Origin { account, ..Default::default() },
        ..Default::default()
    };
    mb.calendars.push(calendar);
    app.session.mailbox_changed();
    id
}

/// Start a job of `kind`, change the owner's sign-in when `edit`, then let its answer in (with the
/// renewed tokens). What the window kept of them: in the credential store, in memory.
fn row(kind: JobKind, edit: bool) -> (bool, bool, MailApp, Id) {
    let (mut app, owner, shared, hosts, store) = window();
    let calendar = if kind == JobKind::FreeBusy { free_busy_calendar(&mut app, owner) } else { 0 };
    if kind == JobKind::Categories {
        // (Its list was read once: the next job keeps it in step.)
        let categories = vec![mailcraft_model::Category { name: "Red category".into(), color: mailcraft_model::outlook_colors::OUTLOOK_COLORS[0] }];
        let download = mailcraft_model::remote::CategoriesDownload { account: owner, email: OWNER.into(), categories, complete: true };
        mailcraft_engine::cmd::remote::apply_categories(&mut app.session, &download).unwrap();
    }
    match kind {
        JobKind::Graph => assert_eq!(app.run("ui.sync", json!({"account": owner})).unwrap()["started"], true),
        JobKind::Inbox => assert!(app.start_inbox_pass(owner, true, true).is_some()),
        JobKind::Shared => assert_eq!(app.run("ui.sync", json!({"account": shared})).unwrap()["started"], true),
        JobKind::Calendar => assert!(app.calendar_tick_at(true, crate::now_ms())),
        JobKind::CalendarCheck => {
            app.execute("ui.checkCalendar", json!({"account": owner, "confirmed": true})).unwrap();
        }
        JobKind::FreeBusy => {
            let day = mailcraft_time::Date::new(2026, 10, 14).unwrap();
            assert!(app.free_busy_at(calendar, &["kit@example.net".to_string()], day, crate::now_ms()).pending);
        }
        JobKind::Tasks => assert!(app.tasks_tick_at(0.0)),
        JobKind::Rules => assert!(app.rules_tick_at(0.0)),
        JobKind::Categories => assert!(app.categories_tick_at(0.0)),
        JobKind::AutoReplies => assert!(app.auto_replies_tick_at(0.0)),
        other => panic!("{other:?} has no row"),
    }
    assert!(app.job_running(kind), "{kind:?}: the job is under way");
    if edit {
        to_own_provider(&mut app, owner);
    }
    let renewed = Some(tokens(RENEWED_ACCESS, RENEWED));
    match kind {
        JobKind::Graph | JobKind::Inbox | JobKind::Shared => {
            let (mut request, tx) = first(&hosts.graph);
            drop(request.mail_pieces.take());
            tx.send(GraphResult { account: request.account.id, tokens: renewed, ..Default::default() }).unwrap();
            for _ in 0..4 {
                app.poll_graph();
            }
        }
        JobKind::Calendar => {
            let (request, tx) = first(&hosts.graph);
            let (from, to) = request.calendar.unwrap_or((NOW - 86_400, NOW + 86_400));
            let events = EventsDownload { from, to, complete: true, ..Default::default() }.for_account(&request.account);
            tx.send(GraphResult { account: request.account.id, tokens: renewed, events: Some(events), ..Default::default() }).unwrap();
            app.poll_calendar();
        }
        JobKind::CalendarCheck => {
            let (request, tx) = first(&hosts.check);
            tx.send(CalendarCheckResult { account: request.account.id, tokens: renewed, ok: true, ..Default::default() }).unwrap();
            app.poll_calendar_check();
        }
        JobKind::FreeBusy => {
            let (request, tx) = first(&hosts.free_busy);
            tx.send(FreeBusyResult { account: request.account.id, tokens: renewed, ..Default::default() }).unwrap();
            app.poll_free_busy();
        }
        JobKind::Tasks => {
            let (job, tx) = first(&hosts.tasks);
            let download = TasksDownload { account: job.account.id, email: job.account.email.clone(), complete: true, ..Default::default() };
            tx.send(TasksResult { account: job.account.id, tokens: renewed, download: Some(download), ..Default::default() }).unwrap();
            app.poll_tasks();
        }
        JobKind::Rules => {
            let (job, tx) = first(&hosts.rules);
            let download = RulesDownload { account: job.account.id, email: job.account.email.clone(), complete: true, ..Default::default() };
            tx.send(RulesResult { account: job.account.id, tokens: renewed, download: Some(download), ..Default::default() }).unwrap();
            app.poll_rules();
        }
        JobKind::Categories => {
            let (job, tx) = first(&hosts.categories);
            tx.send(CategoriesResult { account: job.account.id, tokens: renewed, ..Default::default() }).unwrap();
            app.poll_categories();
        }
        JobKind::AutoReplies => {
            let (job, tx) = first(&hosts.replies);
            tx.send(AutoRepliesResult { account: job.account.id, tokens: renewed, ..Default::default() }).unwrap();
            app.poll_auto_replies();
        }
        _ => {}
    }
    let remembered = store.holds(RENEWED);
    let in_memory = app.tokens.values().chain(app.graph_tokens.values()).chain(app.shared_calendar_tokens.values()).any(|t| t.refresh == RENEWED);
    (remembered, in_memory, app, owner)
}

#[test]
fn a_jobs_renewed_token_is_not_kept_after_the_sign_in_changed() {
    for kind in KINDS {
        let (remembered, in_memory, app, owner) = row(*kind, true);
        assert!(!remembered, "{kind:?}: Microsoft's renewed refresh token is not remembered under the own provider's name");
        assert!(!in_memory, "{kind:?}: nor kept in memory for the account");
        // The next Send/Receive asks the own provider's page, with nothing of Microsoft's.
        assert!(app.remembered("refresh", owner).is_none(), "{kind:?}: nothing remembered for the new sign-in");
    }
}

#[test]
fn a_jobs_renewed_token_is_kept_when_the_sign_in_is_the_same() {
    for kind in KINDS {
        let (remembered, in_memory, ..) = row(*kind, false);
        assert!(remembered, "{kind:?}: the renewed refresh token is remembered, as always");
        assert!(in_memory, "{kind:?}: and kept for the session");
    }
}

/// An Inbox check that gave way to a run keeps the sign-in its answer brings later, but only the
/// one it was started with.
#[test]
fn a_check_that_gave_way_keeps_its_token_only_for_its_own_sign_in() {
    for edit in [false, true] {
        let (mut app, owner, _, hosts, store) = window();
        assert!(app.start_inbox_pass(owner, true, true).is_some());
        app.give_up_inbox_check();
        assert!(app.job_running(JobKind::Inbox), "the check that gave way waits for its answer");
        if edit {
            to_own_provider(&mut app, owner);
        }
        let (mut request, tx) = first(&hosts.graph);
        drop(request.mail_pieces.take());
        tx.send(GraphResult { account: owner, tokens: Some(tokens(RENEWED_ACCESS, RENEWED)), ..Default::default() }).unwrap();
        app.inbox_check_tick();
        assert_eq!(store.holds(RENEWED), !edit, "edited: {edit}");
        assert_eq!(app.graph_tokens.get(&owner).is_some_and(|t| t.refresh == RENEWED), !edit, "edited: {edit}");
    }
}

/// A job whose start noted nothing (none does that) keeps nothing.
#[test]
fn an_answer_without_a_note_keeps_nothing() {
    let (mut app, owner, ..) = window();
    assert!(!app.job_sign_in_held(JobKind::Rules, owner));
    app.note_job_sign_in(JobKind::Rules, owner);
    assert!(app.job_sign_in_held(JobKind::Rules, owner));
    assert!(!app.job_sign_in_held(JobKind::Rules, owner), "a note is good for one answer");
}

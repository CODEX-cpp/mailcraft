// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! One refusal of a password that is right (#2325), as a load-balanced Exchange server gives now
//! and then: through the window, the host's runner and the loopback server of [`crate::ews_up_flow`],
//! which counts every sign-in it refused. And a password that is no longer right: it goes out once
//! more than it did, and no more often.

use serde_json::json;

use super::*;
use crate::ews_up_flow::{Mode, PASSWORD, Server, USER, first_run, here, send_receive, serve, window, write_and_send};

const MODES: [Mode; 2] = [Mode::Basic, Mode::Ntlm];

fn refused(server: &Server) -> usize {
    std::mem::take(&mut server.misbehaves.lock().unwrap().refused)
}

#[test]
fn a_stray_refusal_keeps_the_password_and_the_run_goes_on() {
    for mode in MODES {
        let server = serve(mode);
        server.standin.state().deliver("inbox", "Kickoff", false);
        let (mut app, account) = window(&server);
        first_run(&mut app, account);
        // Now and then, for as long as the password is taken in between.
        for subject in ["Budget", "Agenda"] {
            server.misbehaves.lock().unwrap().stray = 1;
            server.standin.state().deliver("inbox", subject, false);
            let started = send_receive(&mut app, json!({"account": account}));
            assert_ne!(started["pending"], "password");
            assert!(app.session.sync_status.starts_with("Up to date"), "{}", app.session.sync_status);
            assert!(here(&app, account, subject).is_some() && app.dialog.is_none());
            assert_eq!(refused(&server), 1);
        }
    }
}

#[test]
fn a_message_that_met_a_stray_refusal_goes_once() {
    let server = serve(Mode::Basic);
    let (mut app, account) = window(&server);
    first_run(&mut app, account);
    let before = server.standin.state().requests.len();
    {
        let mut misbehaves = server.misbehaves.lock().unwrap();
        (misbehaves.stray, misbehaves.stray_of) = (1, Some("CreateItem"));
    }
    write_and_send(&mut app, account, "Agenda");
    send_receive(&mut app, json!({"account": account}));
    assert_eq!(refused(&server), 1);
    let state = server.standin.state();
    let sent = state.requests.iter().skip(before).filter(|request| format!("{request:?}").contains("CreateItem")).count();
    assert_eq!(sent, 1, "the server had it once");
}

#[test]
fn a_password_that_was_changed_goes_out_once_more_and_is_then_asked_for() {
    for mode in MODES {
        let server = serve(mode);
        let (mut app, account) = window(&server);
        first_run(&mut app, account);
        server.misbehaves.lock().unwrap().changed = true;
        send_receive(&mut app, json!({"account": account}));
        assert!(app.session.sync_status.starts_with("The server turned down the sign-in for"), "{}", app.session.sync_status);
        assert_eq!(refused(&server), 2, "the refusal, and the one more try");
        // It is asked for, and nothing goes meanwhile. The old one typed again gets no more credit.
        assert_eq!(send_receive(&mut app, json!({"account": account}))["pending"], "password");
        assert_eq!(refused(&server), 0);
        app.dialog = None;
        send_receive(&mut app, json!({"account": account, "password": PASSWORD}));
        assert_eq!(refused(&server), 1);
        // The new one, mistyped: never taken, so sent once.
        app.dialog = None;
        send_receive(&mut app, json!({"account": account, "password": "another invented one"}));
        assert!(refused(&server) <= 1);
        assert!(app.session.sync_status.starts_with("The server turned down the sign-in for"), "{}", app.session.sync_status);
    }
}

#[test]
fn a_password_refused_the_first_time_is_sent_once() {
    let server = serve(Mode::Basic);
    server.misbehaves.lock().unwrap().changed = true;
    let (mut app, account) = window(&server);
    send_receive(&mut app, json!({"account": account, "password": PASSWORD}));
    assert_eq!(refused(&server), 1);
}

/// A transport of its own for `server` that shares `known`, and a request for it.
fn transport(server: &Server, known: &Arc<SignIns>) -> (Transport, HttpRequest) {
    let mut transport = Transport::new("").with_ntlm(ntlm_key(USER, "", PASSWORD));
    transport.known = known.clone();
    let request = HttpRequest::soap(&server.url, &Secret::basic(USER, PASSWORD).unwrap(), "<x/>".into()).unwrap();
    (transport, request)
}

fn taken(known: &Arc<SignIns>, request: &HttpRequest, certificate: &[u8]) {
    known.taken(&known.asking(request.url(), request.field("authorization").unwrap()), certificate);
}

#[test]
fn a_run_refused_while_another_tries_sends_nothing_and_is_no_refusal() {
    for mode in MODES {
        let (server, known) = (serve(mode), Arc::<SignIns>::default());
        // Two accounts with one sign-in: each its own transport.
        let (_, request) = transport(&server, &known);
        taken(&known, &request, b"");
        let asked = known.asking(request.url(), request.field("authorization").unwrap());
        let Refusal::TryOnce(trial) = known.refused(&asked, Some(b"".as_slice()), false, Instant::now()) else { panic!("it is tried") };
        server.misbehaves.lock().unwrap().changed = true;
        let (other, request) = transport(&server, &known);
        assert_eq!(other.send(&request).unwrap_err(), TransportError::Unreachable);
        assert_eq!(refused(&server), 1);
        // The other account's try was refused: so is this one, with no try of its own.
        trial.refused();
        let (other, request) = transport(&server, &known);
        assert_eq!(other.send(&request).unwrap().status(), 401);
        assert_eq!(refused(&server), 1);
    }
}

#[test]
fn a_server_that_shows_another_certificate_is_not_sent_the_password_again() {
    for mode in MODES {
        let (server, known) = (serve(mode), Arc::<SignIns>::default());
        server.misbehaves.lock().unwrap().changed = true;
        // Another one on the connection that was refused.
        let (first, request) = transport(&server, &known);
        taken(&known, &request, b"the one it had");
        assert_eq!(first.send(&request).unwrap().status(), 401);
        assert_eq!(refused(&server), 1);
        // Another one on the new connection, for a request and for a stream.
        let (second, request) = transport(&server, &known);
        let shows = || vec![b"the one it had".to_vec(), b"another".to_vec()];
        taken(&known, &request, b"the one it had");
        *second.shows.lock().unwrap() = shows();
        assert_eq!(second.send(&request).unwrap().status(), 401);
        assert_eq!(refused(&server), 1);
        taken(&known, &request, b"the one it had");
        *second.shows.lock().unwrap() = shows();
        assert_eq!(listen(&second, &request, &mut || {}), 401);
        assert_eq!(refused(&server), 1);
    }
}

/// The status of a stream asked for with `request`; `begun` is called at its first piece.
fn listen(transport: &Transport, request: &HttpRequest, begun: &mut dyn FnMut()) -> u16 {
    let (long, mut first) = (Duration::from_secs(20), true);
    let answer = transport.stream(request, long, long, &|| false, &mut |_| {
        if std::mem::take(&mut first) {
            begun();
        }
        true
    });
    answer.unwrap().status()
}

/// Whether the next refusal of `request` on a connection that shows `certificate` is worth a try,
/// which the server then takes.
fn worth_a_try(known: &Arc<SignIns>, request: &HttpRequest, certificate: &[u8]) -> bool {
    let asked = known.asking(request.url(), request.field("authorization").unwrap());
    match known.refused(&asked, Some(certificate), false, Instant::now()) {
        Refusal::TryOnce(trial) => {
            trial.taken();
            true
        }
        _ => false,
    }
}

#[test]
fn the_certificate_that_counts_is_the_one_the_password_went_to() {
    for mode in MODES {
        for stream in [false, true] {
            let (server, known) = (serve(mode), Arc::<SignIns>::default());
            server.misbehaves.lock().unwrap().chunked = true;
            let (transport, request) = transport(&server, &known);
            // The connections before this one, the one that learned how to sign in too, showed another.
            {
                let mut state = transport.sign_in.lock().unwrap();
                state.scheme = Some(if mode == Mode::Ntlm { Scheme::Ntlm } else { Scheme::Basic });
                state.certificate = Some(b"an earlier one".to_vec());
            }
            *transport.shows.lock().unwrap() = vec![b"its own".to_vec()];
            let status = if stream { listen(&transport, &request, &mut || {}) } else { transport.send(&request).unwrap().status() };
            assert_eq!(status, 200);
            assert!(worth_a_try(&known, &request, b"its own"), "{stream}");
            assert!(!worth_a_try(&known, &request, b"an earlier one"), "{stream}");
        }
    }
}

#[test]
fn a_watch_that_meets_one_stray_refusal_after_another_goes_on() {
    for mode in MODES {
        let (server, known) = (serve(mode), Arc::<SignIns>::default());
        server.misbehaves.lock().unwrap().chunked = true;
        let (transport, request) = transport(&server, &known);
        assert_eq!(transport.send(&request).unwrap().status(), 200);
        // Nothing but streams from here on, as the background watch has it. The first is taken as
        // soon as it begins.
        let mut at_once = false;
        assert_eq!(listen(&transport, &request, &mut || at_once = worth_a_try(&known, &request, b"")), 200);
        assert!(at_once);
        for _ in 0..2 {
            server.misbehaves.lock().unwrap().stray = 1;
            let mut at_once = false;
            assert_eq!(listen(&transport, &request, &mut || at_once = !known_is_being_tried(&known, &request)), 200);
            assert!(at_once, "the try is over when the stream begins");
            assert_eq!(refused(&server), 1);
        }
        // The password is changed: NTLM's directory took it a moment ago, and gets the refusal and
        // the one more try. With Basic the two tries of the half hour are used up: three in all.
        server.misbehaves.lock().unwrap().changed = true;
        assert_eq!(listen(&transport, &request, &mut || {}), 401);
        assert_eq!(refused(&server), if mode == Mode::Ntlm { 2 } else { 1 });
        // Whoever is still about gets no try.
        assert_eq!(listen(&transport, &request, &mut || {}), 401);
        assert_eq!(refused(&server), 1);
    }
}

/// A stream that is taken and then breaks off before any of it has come was taken all the same: the
/// next stray refusal doesn't cost the password.
#[test]
fn a_stream_that_ends_after_its_head_was_taken() {
    for mode in MODES {
        let (server, known) = (serve(mode), Arc::<SignIns>::default());
        server.misbehaves.lock().unwrap().chunked = true;
        let (transport, request) = transport(&server, &known);
        assert_eq!(transport.send(&request).unwrap().status(), 200);
        let long = Duration::from_secs(20);
        // The one more try after a stray refusal, cut off; then another stray refusal.
        {
            let mut m = server.misbehaves.lock().unwrap();
            (m.stray, m.cut_after_head) = (1, true);
        }
        assert!(transport.stream(&request, long, long, &|| false, &mut |_| true).is_err());
        assert_eq!(refused(&server), 1);
        {
            let mut m = server.misbehaves.lock().unwrap();
            (m.stray, m.cut_after_head) = (1, false);
        }
        assert_eq!(listen(&transport, &request, &mut || {}), 200);
        assert_eq!(refused(&server), 1);
        // The test server knows a wrong password there too.
        if mode == Mode::Basic {
            let wrong = Secret::basic("ada", "an invented password").unwrap();
            let request = HttpRequest::soap(request.url(), &wrong, "<x/>".into()).unwrap();
            assert_eq!(listen(&transport, &request, &mut || {}), 401);
        }
    }
}

/// Whether somebody is trying the sign-in of `request` just now.
fn known_is_being_tried(known: &Arc<SignIns>, request: &HttpRequest) -> bool {
    known.is_trying(&known.asking(request.url(), request.field("authorization").unwrap()))
}

#[test]
fn a_stream_refused_once_is_asked_for_once_more() {
    for mode in MODES {
        for changed in [false, true] {
            let (server, known) = (serve(mode), Arc::<SignIns>::default());
            let (transport, request) = transport(&server, &known);
            // (A request goes first: it learns how to sign in.)
            assert_ne!(transport.send(&request).unwrap().status(), 401);
            taken(&known, &request, b"");
            {
                let mut misbehaves = server.misbehaves.lock().unwrap();
                (misbehaves.stray, misbehaves.changed) = (usize::from(!changed), changed);
            }
            let long = Duration::from_secs(20);
            let answer = transport.stream(&request, long, long, &|| false, &mut |_| true).unwrap();
            assert_eq!((answer.status() == 401, refused(&server)), (changed, if changed { 2 } else { 1 }));
        }
    }
}

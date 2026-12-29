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
        // Another one on the new connection.
        let (second, request) = transport(&server, &known);
        taken(&known, &request, b"the one it had");
        second.sign_in.lock().unwrap().scheme = Some(if mode == Mode::Ntlm { Scheme::Ntlm } else { Scheme::Basic });
        second.sign_in.lock().unwrap().certificate = Some(b"the one it had".to_vec());
        assert_eq!(second.send(&request).unwrap().status(), 401);
        assert_eq!(refused(&server), 1);
    }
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

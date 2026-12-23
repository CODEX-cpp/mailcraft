// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1881: the owner's answer about older encryption is one connection's setting, the system's
//! TLS gets no more of the handshake's time than rustls would, and nor does the look at whether it
//! would speak to a server.

use std::net::TcpListener;
use std::sync::atomic::AtomicUsize;

use super::*;

/// The settings of a connection whose account's owner said `older`.
fn settings(older: OlderEncryption) -> Tls {
    let (config, verifier) = crate::tls::pinned_config(None).unwrap();
    Tls::new(config, verifier, older)
}

/// A server on this machine, said to speak TLS, that does with its `n`th connection what `serve`
/// says (each on a thread of its own); and how many connections it has had.
fn serving(serve: impl Fn(usize, TcpStream) + Send + Sync + 'static) -> (Server, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let counted = Arc::new(AtomicUsize::new(0));
    let tally = counted.clone();
    let serve = Arc::new(serve);
    std::thread::spawn(move || {
        for peer in listener.incoming().flatten() {
            let n = tally.fetch_add(1, Ordering::SeqCst);
            let serve = serve.clone();
            std::thread::spawn(move || serve(n, peer));
        }
    });
    (Server { host: "127.0.0.1".into(), port, security: Security::Tls }, counted)
}

/// How many connections a server has had, once those under way have been taken.
fn settled(connections: &AtomicUsize) -> usize {
    std::thread::sleep(Duration::from_millis(300));
    connections.load(Ordering::SeqCst)
}

/// Holds a connection, saying nothing, for longer than any test waits.
fn silent(peer: TcpStream) {
    std::thread::sleep(Duration::from_secs(20));
    drop(peer);
}

fn brief() -> Patience {
    Patience { handshake: Duration::from_millis(300), ..Patience::default() }
}

#[test]
fn an_agreed_handshake_gets_no_more_time_than_it_is_given() {
    let (quiet, _) = serving(|_, peer| silent(peer));
    let started = Instant::now();
    assert!(matches!(open_with(&quiet, Service::Http, &brief(), Some(settings(OlderEncryption::Agreed))), Err(NetError::Tls { .. })));
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn the_look_at_whether_the_system_s_tls_would_do_gets_only_the_time_that_is_left() {
    // The first two connections are closed at once, as an old server that has no suite in common does;
    // the look's own connection is then held without a word.
    let (server, _) = serving(|n, peer| if n < 2 { drop(peer) } else { silent(peer) });
    let started = Instant::now();
    assert!(matches!(open_with(&server, Service::Http, &brief(), Some(settings(OlderEncryption::Ask))), Err(NetError::Tls { .. })));
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn a_connection_whose_owner_could_not_be_asked_is_never_looked_at_again() {
    for tls in [None, Some(settings(OlderEncryption::Never))] {
        let (server, connections) = serving(|_, peer| drop(peer));
        assert!(matches!(open_with(&server, Service::Http, &brief(), tls), Err(NetError::Tls { .. })));
        assert_eq!(settled(&connections), 1, "no second connection");
    }
    // Where the owner could be asked, the usual way is tried once more, and then the system's TLS,
    // each on a connection of its own (Windows).
    let (server, connections) = serving(|_, peer| drop(peer));
    assert!(matches!(open_with(&server, Service::Http, &brief(), Some(settings(OlderEncryption::Ask))), Err(NetError::Tls { .. })));
    assert_eq!(settled(&connections), if cfg!(windows) { 3 } else { 1 }, "the usual way once more, then the look");
}

/// The first record of a TLS 1.2 server that chose `suite`, with a session id of `session` octets.
fn hello(suite: u16, session: u8) -> Vec<u8> {
    let mut bytes = vec![22, 3, 3, 0, 80, 2, 0, 0, 76, 3, 3];
    bytes.extend([7; 32]);
    bytes.push(session);
    bytes.extend(vec![9; usize::from(session)]);
    bytes.extend(suite.to_be_bytes());
    bytes.push(0);
    bytes
}

#[test]
fn only_a_suite_rustls_leaves_out_is_older_encryption() {
    // TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384, TLS_RSA_WITH_AES_128_CBC_SHA and
    // TLS_RSA_WITH_AES_256_GCM_SHA384 (no forward secrecy).
    for older in [0xc028, 0x002f, 0x009d] {
        for session in [0, 32] {
            assert_eq!(suite_chosen(&hello(older, session)), Some(older));
        }
        assert!(!spoken_by_rustls(older), "{older:04x}");
    }
    // TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 and TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256.
    for newer in [0xc030, 0xc02b] {
        assert_eq!(suite_chosen(&hello(newer, 32)), Some(newer));
        assert!(spoken_by_rustls(newer), "{newer:04x}");
    }
    // An alert, nothing, and one cut short at any place say nothing.
    assert_eq!(suite_chosen(&[21, 3, 3, 0, 2, 2, 40]), None);
    let whole = hello(0xc028, 32);
    for end in 0..whole.len() - 1 {
        assert_eq!(suite_chosen(whole.get(..end).unwrap()), None, "{end}");
    }
}

/// #2934 review: one closed connection is no evidence. The next one, made the usual way, works, and
/// the owner is asked nothing; and a server that closes every one is not said to offer older
/// encryption either.
#[cfg(windows)]
#[test]
fn a_connection_closed_once_or_always_is_not_older_encryption() {
    let (server, connections) = serving(|_, peer| drop(peer));
    let ended = open_with(&server, Service::Http, &brief(), Some(settings(OlderEncryption::Ask)));
    assert!(matches!(ended, Err(NetError::Tls { .. })));
    assert_eq!(settled(&connections), 3);
}

/// A watched read of a system TLS connection lets Schannel read the socket once (#1881): a
/// second read in the same call, which it makes while a record is not yet whole, is told the
/// socket gave up and leaves what is still to come where it is, so that the watcher is asked
/// between them. Unwatched, it reads as it likes.
#[cfg(windows)]
#[test]
fn a_watched_system_read_reads_the_socket_once() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    let mut within = system_tls::Within::new(server, None, Duration::from_secs(5));
    client.write_all(b"a").unwrap();
    within.reads_left = Some(1);
    let mut buf = [0u8; 8];
    assert_eq!(within.read(&mut buf).unwrap(), 1);
    client.write_all(b"b").unwrap();
    let started = Instant::now();
    assert_eq!(within.read(&mut buf).unwrap_err().kind(), ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
    within.reads_left = None;
    assert_eq!(within.read(&mut buf).unwrap(), 1);
    assert_eq!(buf[0], b'b');
}

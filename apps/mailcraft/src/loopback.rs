// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the program's own loopback ports share: the control port (`control_server`) and the
//! hand-over between two starts (`single_instance`).
//!
//! Any user of the computer can connect to a loopback port, so a connection that hasn't shown the
//! key costs little and holds nobody up ([`listen`]): at most [`MAX_WAITING`] of them have a place
//! at once, and one more takes the place of the one that has waited longest, so that idle
//! connections never keep the owner's own out. Each has one deadline for all it does until then
//! ([`Conn`]), however slowly its bytes come. Connections that showed the key have places of their
//! own ([`MAX_KEYED`]) and are never sent away for a newer one.

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The most connections of one listener that have not shown the key yet.
pub(crate) const MAX_WAITING: usize = 16;
/// The most connections of one listener that have.
pub(crate) const MAX_KEYED: usize = 32;
/// The most threads (and file handles) of one listener: those above, and as many again as wait,
/// for the ones that were sent away and are about to end.
const MAX_WORKERS: usize = MAX_KEYED + 2 * MAX_WAITING;
/// How long a connection with a deadline sleeps at most before it looks again whether bytes came,
/// time is up or its place is gone. (Looking, and not a blocking read woken by `shutdown`, which
/// wakes none on Windows.)
const LOOK: Duration = Duration::from_millis(25);
/// How long the listener rests when the system has no connection to give (no file handle left) or
/// no thread: asked again at once, it would keep a processor busy.
const REST: Duration = Duration::from_millis(100);

/// One listener's places.
#[derive(Default)]
struct Places {
    /// Connections without the key, the oldest first, by the flag that sends each away.
    waiting: VecDeque<Arc<AtomicBool>>,
    keyed: usize,
    /// Every connection that has a thread.
    workers: usize,
}

#[derive(Default)]
struct Door {
    places: Mutex<Places>,
    left: Condvar,
}

impl Door {
    fn places(&self) -> MutexGuard<'_, Places> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place for `stream`, the longest waiting one's when there is none free.
    fn admit(self: &Arc<Self>, stream: TcpStream, within: Duration) -> Conn {
        let mut conn = Conn::new(stream, within);
        let mut places = self.places();
        while places.waiting.len() >= MAX_WAITING {
            if let Some(oldest) = places.waiting.pop_front() {
                oldest.store(true, Ordering::Relaxed);
            }
        }
        // Full only while some that were sent away are still ending, which takes them a moment.
        let mut places = self.left.wait_while(places, |p| p.workers >= MAX_WORKERS).unwrap_or_else(PoisonError::into_inner);
        places.workers = places.workers.saturating_add(1);
        places.waiting.push_back(conn.sent_away.clone());
        conn.door = Some(self.clone());
        conn
    }
}

/// Whether the listener rests after this error of `accept`. Not when that one connection went before
/// it was taken: the next may be the owner's.
fn needs_rest(error: ErrorKind) -> bool {
    !matches!(error, ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted)
}

/// Serve every connection to `listener` on a thread of its own, each with `within` to show the key
/// ([`Conn::keyed`]). `Err` when the system gives no thread to listen on.
pub(crate) fn listen(listener: TcpListener, within: Duration, serve: impl Fn(Conn) + Send + Sync + 'static) -> std::io::Result<()> {
    let (door, serve) = (Arc::new(Door::default()), Arc::new(serve));
    let run = move || {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let (conn, serve) = (door.admit(stream, within), serve.clone());
                    // Without a thread this connection ends, and the listener stays.
                    if let Err(e) = std::thread::Builder::new().name("loopback connection".into()).spawn(move || serve(conn)) {
                        log::warn!("no thread for a connection to a loopback port: {e}");
                        std::thread::sleep(REST);
                    }
                }
                Err(e) if needs_rest(e.kind()) => std::thread::sleep(REST),
                Err(_) => {}
            }
        }
    };
    std::thread::Builder::new().name("loopback listener".into()).spawn(run).map(|_| ())
}

/// A connection with one deadline for all that is read and written on it, until the deadline is
/// moved ([`Conn::set_deadline`]).
pub(crate) struct Conn {
    stream: TcpStream,
    deadline: Cell<Option<Instant>>,
    /// Its place was given to a newer one: nothing more is read or written.
    sent_away: Arc<AtomicBool>,
    keyed: Cell<bool>,
    door: Option<Arc<Door>>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        let Some(door) = &self.door else { return };
        let mut places = door.places();
        places.workers = places.workers.saturating_sub(1);
        if self.keyed.get() {
            places.keyed = places.keyed.saturating_sub(1);
        } else {
            places.waiting.retain(|one| !Arc::ptr_eq(one, &self.sent_away));
        }
        door.left.notify_one();
    }
}

impl Conn {
    /// A connection this program made or took, with `within` from now.
    pub(crate) fn new(stream: TcpStream, within: Duration) -> Self {
        let conn = Self { stream, deadline: Cell::new(None), sent_away: Default::default(), keyed: Cell::new(false), door: None };
        conn.set_deadline(Some(within));
        conn
    }

    /// From now on there is this long for everything; `None`: as long as it takes.
    pub(crate) fn set_deadline(&self, within: Option<Duration>) {
        self.deadline.set(within.and_then(|within| Instant::now().checked_add(within)));
        // (One that can't be switched fails its next read or write, or is read blocking.)
        if let Err(e) = self.stream.set_nonblocking(self.deadline.get().is_some()) {
            log::debug!("a loopback connection can't be switched: {e}");
            self.sent_away.store(true, Ordering::Relaxed);
        }
    }

    /// It showed the key: it keeps its place from now on. `false` when its place has gone to a
    /// newer one already, or too many that showed it are open: nothing it asks may be done.
    pub(crate) fn keyed(&self) -> bool {
        if self.keyed.get() {
            return true;
        }
        let Some(door) = &self.door else { return false };
        let mut places = door.places();
        let Some(i) = places.waiting.iter().position(|one| Arc::ptr_eq(one, &self.sent_away)) else { return false };
        if places.keyed >= MAX_KEYED {
            return false;
        }
        places.waiting.remove(i);
        places.keyed = places.keyed.saturating_add(1);
        self.keyed.set(true);
        true
    }

    /// The other end and this one, as a proof of the key names them (`mailcraft_control_key::proof`).
    pub(crate) fn ends(&self) -> Option<(SocketAddr, SocketAddr)> {
        self.stream.peer_addr().ok().zip(self.stream.local_addr().ok())
    }

    /// Write `v` as one line.
    pub(crate) fn say(&self, v: &Value) -> std::io::Result<()> {
        let mut out = self;
        out.write_all(format!("{v}\n").as_bytes())
    }

    /// `io`, tried until it does something or the time is up.
    fn in_time(&self, mut io: impl FnMut(&TcpStream) -> std::io::Result<usize>) -> std::io::Result<usize> {
        let mut pause = Duration::from_millis(1);
        loop {
            if self.sent_away.load(Ordering::Relaxed) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            let Some(deadline) = self.deadline.get() else { return io(&self.stream) };
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            match io(&self.stream) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(pause.min(left)),
                done => return done,
            }
            pause = pause.saturating_mul(2).min(LOOK);
        }
    }
}

impl Read for &Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.in_time(|mut stream| stream.read(buf))
    }
}

impl Write for &Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.in_time(|mut stream| stream.write(buf))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "loopback_tests.rs"]
mod loopback_tests;

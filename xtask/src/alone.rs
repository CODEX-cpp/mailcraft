// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! One checkout's tests at a time on a machine. The network tests open thousands of loopback
//! connections, and each one keeps a port for a while after it closes (two minutes on Windows,
//! which has some 16,000 to hand out): the tests of two checkouts run side by side, as parallel
//! agents with a `CARGO_TARGET_DIR` each run them, use the ports up and fail in ways that look like
//! bugs ("the network couldn't get there"). The test step of `cargo xtask ci` holds this lock
//! while the tests run, so a second checkout's tests wait for the first's. It is best effort: only
//! checkouts with the same temporary directory share the lock, and when it can't be had the tests
//! run without it.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

/// The lock, in the temporary directory: every checkout that has the same one shares it.
pub fn path() -> PathBuf {
    std::env::temp_dir().join("mailcraft-xtask-test.lock")
}

/// Hold the lock at `path` until the file returned is dropped or this process ends, however it
/// ends; when somebody else holds it, `waiting` is called once and the wait is for them.
pub fn hold(path: &Path, waiting: impl FnOnce()) -> Result<File, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => return Ok(file),
        Err(TryLockError::WouldBlock) => waiting(),
        Err(TryLockError::Error(e)) => return Err(failed(e)),
    }
    file.lock().map_err(failed)?;
    Ok(file)
}

#[cfg(test)]
#[path = "alone_tests.rs"]
mod tests;

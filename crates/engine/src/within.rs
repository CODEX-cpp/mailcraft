// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Files inside one folder, for somebody who may name them but not reach past it
//! (`mailcraft-cli mcp --files DIR`).
//!
//! A path that was looked at and is opened afterwards may lead elsewhere by then: whoever can write
//! in the folder can put a link where one of its folders was. So nothing here is opened by a whole
//! path: each folder on the way is opened in the one before it, never through a link, and the file
//! in the last of them.
//!
//! - On Unix that is `openat` from the folder itself, which is held open all the while.
//! - Windows has no such call in the standard library: there each folder on the way is held open so
//!   that nobody can rename or remove it meanwhile, and a new file gets its bytes only once it is
//!   seen to be in the folder.

use std::fs::File;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The folder, as it was when it was named.
#[derive(Clone, Debug)]
pub struct Folder {
    path: PathBuf,
    /// (On Windows it is only held, so that it stays where it is.)
    #[cfg_attr(windows, allow(dead_code))]
    held: Arc<File>,
}

impl Folder {
    /// `path` must be a folder that is there; a link to one is followed, here only.
    pub fn open(path: &Path) -> Result<Folder> {
        let path = path.canonicalize()?;
        let held = Arc::new(system::folder(&path)?);
        Ok(Folder { path, held })
    }

    /// Where it is, every link followed.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The plain file `real` names, to be read: a path in the folder, every link in it followed. An
    /// error when there is a link by now, or anything else than a plain file (a pipe isn't waited for).
    pub fn read(&self, real: &Path) -> Result<File> {
        let (way, name) = self.way(real)?;
        let file = way.read(name)?;
        if file.metadata()?.is_file() { Ok(file) } else { Err(Error::new(ErrorKind::InvalidInput, "not a file")) }
    }

    /// Bytes from mail as the new file `real` names, as [`Folder::read`] does: never over one that is
    /// there (an error of kind `AlreadyExists` then), and marked as from the Internet. What was written
    /// of a file that couldn't be written whole is removed.
    pub(crate) fn write_new(&self, real: &Path, bytes: &[u8]) -> Result<()> {
        let (way, name) = self.way(real)?;
        let mut file = way.create(name)?;
        if let Err(e) = way.holds(name).and_then(|()| file.write_all(bytes)).and_then(|()| file.flush()) {
            drop(file);
            way.remove(name);
            return Err(e);
        }
        way.mark(name, file);
        Ok(())
    }

    /// The way to the folder `real` is in, and the file's name there.
    fn way<'a>(&self, real: &'a Path) -> Result<(system::Way, &'a std::ffi::OsStr)> {
        let outside = || Error::new(ErrorKind::InvalidInput, "not in the folder");
        let below = real.strip_prefix(&self.path).map_err(|_| outside())?;
        let mut names = Vec::new();
        for part in below.components() {
            let Component::Normal(name) = part else { return Err(outside()) };
            names.push(name);
        }
        let name = names.pop().ok_or_else(outside)?;
        Ok((system::Way::to(self, &names)?, name))
    }
}

#[cfg(unix)]
mod system {
    use super::{File, Folder, Path, Result};
    use rustix::fs::{AtFlags, Mode, OFlags};
    use std::ffi::OsStr;

    const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    pub(super) fn folder(path: &Path) -> Result<File> {
        Ok(rustix::fs::open(path, FOLDER, Mode::empty())?.into())
    }

    /// The last folder on the way, open.
    pub(super) struct Way(File);

    impl Way {
        pub(super) fn to(from: &Folder, names: &[&OsStr]) -> Result<Way> {
            let mut dir = from.held.try_clone()?;
            for name in names {
                dir = rustix::fs::openat(&dir, *name, FOLDER, Mode::empty())?.into();
            }
            Ok(Way(dir))
        }

        pub(super) fn read(&self, name: &OsStr) -> Result<File> {
            let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            Ok(rustix::fs::openat(&self.0, name, how, Mode::empty())?.into())
        }

        pub(super) fn create(&self, name: &OsStr) -> Result<File> {
            let how = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            // (As the standard library makes a file; the umask takes from it.)
            Ok(rustix::fs::openat(&self.0, name, how, Mode::from_raw_mode(0o666))?.into())
        }

        /// (It was made in the folder that is held open: nowhere else.)
        pub(super) fn holds(&self, _: &OsStr) -> Result<()> {
            Ok(())
        }

        pub(super) fn remove(&self, name: &OsStr) {
            let _ = rustix::fs::unlinkat(&self.0, name, AtFlags::empty());
        }

        pub(super) fn mark(&self, _: &OsStr, file: File) {
            crate::mark::mark_open_from_internet(&file);
        }
    }
}

#[cfg(windows)]
mod system {
    use super::{Error, File, Folder, Path, PathBuf, Result};
    use std::ffi::OsStr;
    use std::os::windows::fs::OpenOptionsExt;

    /// FILE_FLAG_BACKUP_SEMANTICS, without which no folder is opened, and
    /// FILE_FLAG_OPEN_REPARSE_POINT: a link (a junction too) opens as itself.
    const AS_ITSELF: u32 = 0x0200_0000 | 0x0020_0000;
    /// FILE_SHARE_READ and FILE_SHARE_WRITE, without FILE_SHARE_DELETE: while it is open nobody
    /// renames or removes it, nor a folder it is in.
    const STAYS: u32 = 0x1 | 0x2;

    pub(super) fn folder(path: &Path) -> Result<File> {
        let held = std::fs::OpenOptions::new().read(true).share_mode(STAYS).custom_flags(AS_ITSELF).open(path)?;
        // (Of a link `is_dir` is false.)
        if held.metadata()?.is_dir() { Ok(held) } else { Err(Error::other("a link is in the way")) }
    }

    /// The path of the last folder on the way, and every folder on it, held where it is.
    pub(super) struct Way {
        path: PathBuf,
        _held: Vec<File>,
    }

    impl Way {
        pub(super) fn to(from: &Folder, names: &[&OsStr]) -> Result<Way> {
            let (mut path, mut held) = (from.path.clone(), Vec::new());
            for name in names {
                path.push(name);
                held.push(folder(&path)?);
            }
            Ok(Way { path, _held: held })
        }

        /// Whether the file `name` is in the folder: one with a file in it can't become a junction,
        /// so this stays true once it is.
        pub(super) fn holds(&self, name: &OsStr) -> Result<()> {
            let file = self.path.join(name);
            if file.canonicalize()? == file { Ok(()) } else { Err(Error::other("a link is in the way")) }
        }

        pub(super) fn read(&self, name: &OsStr) -> Result<File> {
            let file = self.path.join(name);
            // Held as what it is, a link as itself: what has the name then stays while it is opened.
            let held = std::fs::OpenOptions::new().read(true).share_mode(STAYS).custom_flags(AS_ITSELF).open(&file)?;
            if held.metadata()?.is_symlink() {
                return Err(Error::other("a link is in the way"));
            }
            File::open(&file)
        }

        pub(super) fn create(&self, name: &OsStr) -> Result<File> {
            std::fs::OpenOptions::new().write(true).create_new(true).open(self.path.join(name))
        }

        pub(super) fn remove(&self, name: &OsStr) {
            let _ = std::fs::remove_file(self.path.join(name));
        }

        pub(super) fn mark(&self, name: &OsStr, file: File) {
            drop(file);
            crate::mark::mark_from_internet(&self.path.join(name));
        }
    }
}

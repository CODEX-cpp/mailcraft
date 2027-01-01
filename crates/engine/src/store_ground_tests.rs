// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The folder of an open mailbox is exchanged for another *while* something beside it is removed: whichever look
//! comes first after that ends the job, and nothing goes from the other folder.
#![cfg(unix)]

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::dav_raw::{self, Store};

fn deep_copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let to = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            deep_copy(&e.path(), &to);
        } else {
            fs::copy(e.path(), to).unwrap();
        }
    }
}

type Job = Box<dyn FnOnce(&Path)>;

/// Prepares the mailbox at the path given, of which `gone` are messages it had: what is then done to it.
type Prepare = fn(&Path) -> Job;

fn documents(path: &Path) {
    for href in ["/a.ics", "/b.ics", "/c.ics"] {
        assert!(Store::open(path, 5).keep(href, "\"1\"", "BEGIN:VCALENDAR", 0, &HashMap::new));
    }
    dav_raw::settle();
}

/// The mailbox saved with half its messages gone, whose content nothing names now; and which that is.
fn half_gone(path: &Path) -> Vec<ContentRef> {
    let mut mb = with_headers_and_content(6);
    save(path, &mb).unwrap();
    let ids: Vec<Id> = mb.messages.keys().copied().take(3).collect();
    let gone = ids.iter().flat_map(|id| content_names(*id, &mb.messages.remove(id).unwrap())).collect();
    save(path, &mb).unwrap();
    gone
}

fn with_headers_and_content(n: usize) -> Mailbox {
    let (mut mb, headers) = (secret_mailbox(n), with_exchange_headers(n));
    for (m, h) in mb.messages.values_mut().zip(headers.messages.values()) {
        Arc::make_mut(m).header_block = h.header_block.clone();
    }
    mb
}

const JOBS: &[(&str, Prepare)] = &[
    ("sweep", |path| {
        half_gone(path);
        fs::write(blob_dir(path).join("headers-900.pack"), "nobody's").unwrap();
        fs::write(temp_beside(path), "x").unwrap();
        fs::write(temp_beside(path), "x").unwrap();
        Box::new(|path| drop(sweep(path, Duration::ZERO)))
    }),
    ("forget", |path| {
        let gone = half_gone(path);
        Box::new(move |path| {
            forget_when_saved(path, 1, gone);
            forget_due(path, 1);
        })
    }),
    ("forget header lines", |path| {
        let mut mb = with_exchange_headers(3);
        save(path, &mb).unwrap();
        let gone: Vec<ContentRef> = mb.messages.values().map(|m| Ref::of(&m.header_block.data).to_model()).collect();
        mb.messages.clear();
        save(path, &mb).unwrap();
        Box::new(move |path| {
            forget_when_saved(path, 1, gone);
            forget_due(path, 1);
        })
    }),
    ("take away what no mailbox names", |path| {
        half_gone(path);
        fs::remove_file(path).unwrap();
        Box::new(|path| {
            remove_unwritten(path);
        })
    }),
    ("give packs back", |path| {
        half_gone(path);
        fs::write(blob_dir(path).join("headers-900.pack"), "nobody's").unwrap();
        fs::write(blob_dir(path).join("headers-901.pack"), "nobody's").unwrap();
        Box::new(|path| {
            let (shared, mb) = (shared(path), open(path).unwrap().mailbox);
            let mut st = lock(&shared.state);
            drop(compact(&mut st, path, &mb, None, 0, &[], &Progress::default()));
        })
    }),
    ("take back", |path| {
        save(path, &secret_mailbox(2)).unwrap();
        let written = Written::beside(path);
        for bytes in [b"ahead 1", b"ahead 2", b"ahead 3"] {
            written.put(&blob_dir(path), &Ref::of(bytes), bytes).unwrap();
        }
        Box::new(move |_| {
            written.take_back();
        })
    }),
    ("documents: sweep", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        documents(path);
        Box::new(|path| dav_raw::sweep(path, 5, &std::collections::HashSet::new()))
    }),
    ("documents: drop one", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        documents(path);
        Box::new(|path| dav_raw::drop_one(path, 5, "/a.ics"))
    }),
    ("documents: drop one, listed", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        documents(path);
        Box::new(|path| Store::open(path, 5).drop_one("/a.ics"))
    }),
    ("documents: drop all", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        documents(path);
        Box::new(|path| dav_raw::drop_all(path, 5))
    }),
    ("documents: try removals again", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        for n in 1..4 {
            let gone = dav_dir(path).join(format!("5.gone-1-2-{n}"));
            fs::create_dir_all(&gone).unwrap();
            fs::write(gone.join("a".repeat(64)), "x").unwrap();
        }
        Box::new(dav_raw::retry_removals)
    }),
    ("older copies", |path| {
        fs::write(path, [crate::io::INDEX_MAGIC.as_slice(), &3u32.to_le_bytes(), &[0; 4]].concat()).unwrap();
        for version in ["0.5.0", "0.6.0", "0.7.0"] {
            fs::write(beside(path, &format!(".before-{version}")), "older").unwrap();
        }
        Box::new(|path| drop(crate::store_before::keep_before_newer_format(path, 4, "0.21.0")))
    }),
    ("go back", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        fs::copy(path, beside(path, ".before-0.21.0")).unwrap();
        Box::new(|path| drop(crate::store_before::put_back(path, "0.21.0")))
    }),
    ("set aside", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        for end in [seal::FOLDER, SEALED_DAV] {
            fs::create_dir_all(beside(path, end).join("aa")).unwrap();
            fs::write(beside(path, end).join("aa").join("x"), "x").unwrap();
        }
        fs::write(beside(path, convert::CONVERTING), "x\n").unwrap();
        Box::new(|path| drop(convert::set_aside(path)))
    }),
    ("look beside", |path| {
        save(path, &secret_mailbox(1)).unwrap();
        fs::write(beside(path, convert::CONVERTING), "").unwrap();
        Box::new(convert::look_beside)
    }),
];

/// With the hook run at the `n`th look of each job, for every `n` there is.
#[test]
fn a_folder_exchanged_between_two_removals_loses_nothing() {
    let mut wrong = Vec::new();
    for (name, prepare) in JOBS {
        for n in 0.. {
            let t = Temp::in_memory(&format!("ground-{}-{n}", name.replace([' ', ':', ','], "-")));
            let (dir, theirs, aside) = (t.0.join("mail"), t.0.join("theirs"), t.0.join("mail (old)"));
            fs::create_dir(&dir).unwrap();
            let path = dir.join("m.mailcraft");
            let job = prepare(&path);
            if path.exists() && *name != "older copies" {
                is_kept_at(&path);
            }
            dav_raw::settle();
            deep_copy(&dir, &theirs);
            let before = all_of(&theirs);
            let asked = Arc::new(AtomicUsize::new(0));
            let (count, from, to) = (asked.clone(), dir.clone(), aside.clone());
            lock(&ASKING).push((
                path.clone(),
                Box::new(move || {
                    if count.fetch_add(1, Ordering::SeqCst) == n {
                        fs::rename(&from, &to).unwrap();
                        fs::rename(&theirs, &from).unwrap();
                    }
                }),
            ));
            job(&path);
            dav_raw::settle();
            lock(&ASKING).retain(|(of, _)| *of != path);
            if asked.load(Ordering::SeqCst) <= n {
                assert!(n > 0, "{name}: it never looks");
                break;
            }
            // (By what each is called in the folder: it has another name now.)
            let inside = |all: BTreeMap<PathBuf, Vec<u8>>, dir: &Path| -> BTreeMap<PathBuf, Vec<u8>> {
                all.into_iter().map(|(f, bytes)| (f.strip_prefix(dir).unwrap().to_path_buf(), bytes)).collect()
            };
            let (was, is) = (inside(before, &t.0.join("theirs")), inside(all_of(&dir), &dir));
            let lost: Vec<_> = was.iter().filter(|(f, bytes)| is.get(*f) != Some(bytes)).map(|(f, _)| f).collect();
            let new: Vec<_> = is.keys().filter(|f| !was.contains_key(*f)).collect();
            if !(lost.is_empty() && new.is_empty()) {
                wrong.push(format!("{name}, at look {n}: lost {lost:?}, new {new:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Undisturbed, the same jobs remove what they are there to remove.
#[test]
fn a_folder_that_stays_is_tidied_as_before() {
    for (name, prepare) in JOBS {
        let t = Temp::in_memory(&format!("ground-stays-{}", name.replace([' ', ':', ','], "-")));
        let path = t.file();
        let job = prepare(&path);
        let before = all_of(&t.0);
        job(&path);
        dav_raw::settle();
        assert!(all_of(&t.0) != before, "{name}: it did nothing");
    }
}

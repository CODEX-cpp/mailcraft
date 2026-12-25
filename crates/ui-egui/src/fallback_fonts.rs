// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The system's fallback faces ([`crate::theme::FALLBACK_FACES`]: Chinese, Japanese, Korean,
//! Thai…), read when a letter only they have is first drawn, and not at every start: a Chinese
//! face alone is about twenty megabytes, held for the life of the program (#2883).
//!
//! - An egui plugin looks at the text of each pass once it is laid out, in every window of the
//!   program. A letter the other fonts of its family don't have ([`other_faces_have`]) is looked
//!   for in the fallback faces, in their order, on a thread of its own ([`Search`]): a face is
//!   read to learn which letters it has, and kept only when it is the first that has one wanted.
//!   So each letter is drawn in the face it would be drawn in if all of them were there.
//! - The faces go behind every other font of every family, in their order. Text drawn before is an
//!   empty box until then, and laid out again with them ([`loaded`], [`crate::fonts::generation`]).
//! - The faces the interface's own language needs are read before the first frame ([`install`]).
//! - A face that was read stays for the life of the program, within the caps of [`Search`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, Weak};

use egui::{FontData, FontDefinitions, FontFamily, Galley, Shape};

use crate::theme::{FALLBACK_FONT_CAP, FALLBACK_FONTS_CAP, FALLBACK_FONTS_MAX, find_font_files, read_font};

/// The names the fallback faces are registered under begin with this; their place follows.
pub(crate) const PREFIX: &str = "SystemFallback";

/// The most letters remembered as looked at; past it they are looked at again.
const MOST_SEEN: usize = 200_000;

/// The most letters a face is asked for: more than Unicode has.
const MOST_LETTERS: usize = 0x11_0000;

/// How deep shapes in shapes are followed.
const MOST_NESTED: usize = 32;

/// A fallback face that was read: where it is, and the letters it has, in ranges.
struct Face {
    path: PathBuf,
    letters: Vec<(u32, u32)>,
}

impl Face {
    fn has(&self, c: char) -> bool {
        let c = u32::from(c);
        let after = self.letters.partition_point(|(first, _)| *first <= c);
        after.checked_sub(1).and_then(|at| self.letters.get(at)).is_some_and(|(_, last)| c <= *last)
    }
}

/// The letters the first face of `bytes` has, in ranges.
fn letters(bytes: &[u8]) -> Vec<(u32, u32)> {
    use skrifa::MetadataProvider as _;
    let Ok(font) = skrifa::FontRef::from_index(bytes, 0) else { return Vec::new() };
    let mut all: Vec<u32> = font.charmap().mappings().take(MOST_LETTERS).map(|(c, _)| c).collect();
    all.sort_unstable();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for c in all {
        match ranges.last_mut() {
            Some((_, last)) if c <= last.saturating_add(1) => *last = c,
            _ => ranges.push((c, c)),
        }
    }
    ranges.shrink_to_fit();
    ranges
}

/// The walk over the fallback faces: one group of file names for each script, best first, of
/// which the first that can be read counts. At most [`FALLBACK_FONTS_MAX`] faces, each of at most
/// `cap` bytes, and [`FALLBACK_FONTS_CAP`] of them together.
pub(crate) struct Search<'a> {
    dirs: Vec<PathBuf>,
    groups: &'a [&'a [&'a str]],
    cap: u64,
    /// The files there are, by name in lower case; looked for once.
    found: Option<HashMap<String, PathBuf>>,
    next: usize,
    total: u64,
    faces: Vec<Face>,
}

impl<'a> Search<'a> {
    pub(crate) fn new(dirs: &[PathBuf], groups: &'a [&'a [&'a str]], cap: u64) -> Search<'a> {
        Search { dirs: dirs.to_vec(), groups, cap, found: None, next: 0, total: 0, faces: Vec::new() }
    }

    /// Read the next face there is, and learn its letters.
    pub(crate) fn next_face(&mut self) -> Option<Vec<u8>> {
        while self.faces.len() < FALLBACK_FONTS_MAX {
            let group = *self.groups.get(self.next)?;
            self.next = self.next.saturating_add(1);
            let found = self.found.get_or_insert_with(|| find_font_files(&self.dirs, self.groups));
            for name in group {
                let Some(path) = found.get(&name.to_lowercase()) else { continue };
                // A face read for an earlier script covers this one.
                if self.faces.iter().any(|face| face.path == *path) {
                    break;
                }
                let Some(bytes) = read_font(path, self.cap.min(FALLBACK_FONTS_CAP.saturating_sub(self.total))) else { continue };
                self.total = self.total.saturating_add(bytes.len() as u64);
                self.faces.push(Face { path: path.clone(), letters: letters(&bytes) });
                return Some(bytes);
            }
        }
        None
    }

    /// The faces to give egui for `wanted`, by their place: for each letter the first face that
    /// has it, unless `have` has that one already.
    fn faces_for(&mut self, wanted: &[char], have: &[usize]) -> BTreeMap<usize, Arc<FontData>> {
        let mut out: BTreeMap<usize, Arc<FontData>> = BTreeMap::new();
        for c in wanted {
            loop {
                if let Some(at) = self.faces.iter().position(|face| face.has(*c)) {
                    if have.contains(&at) || out.contains_key(&at) {
                        break;
                    }
                    let Some(face) = self.faces.get_mut(at) else { break };
                    match read_font(&face.path, self.cap) {
                        Some(bytes) => {
                            out.insert(at, Arc::new(FontData::from_owned(bytes)));
                            break;
                        }
                        // Gone since it was looked at: it has nothing any more.
                        None => face.letters.clear(),
                    }
                } else {
                    let Some(bytes) = self.next_face() else { break };
                    let at = self.faces.len().saturating_sub(1);
                    if self.faces.last().is_some_and(|face| face.has(*c)) {
                        out.insert(at, Arc::new(FontData::from_owned(bytes)));
                        break;
                    }
                }
            }
        }
        out
    }
}

/// Whether nothing is drawn for `c`, or nothing a font of the system would have: controls and
/// spaces, what is ignored where it isn't known (joiners, marks of direction, variation
/// selectors, tags), and private use.
fn draws_nothing(c: char) -> bool {
    c.is_control()
        || c.is_whitespace()
        || matches!(u32::from(c),
            0xad | 0x34f | 0x61c | 0x115f..=0x1160 | 0x17b4..=0x17b5 | 0x180b..=0x180f | 0x200b..=0x200f
            | 0x2028..=0x202e | 0x2060..=0x206f | 0x3164 | 0xe000..=0xf8ff | 0xfe00..=0xfe0f | 0xfeff | 0xffa0
            | 0xfff0..=0xffff | 0x1_d173..=0x1_d17a | 0xe_0000..=0x10_ffff)
}

/// Whether a font of `family` that isn't a fallback face has `c`.
fn other_faces_have(fonts: &FontDefinitions, family: &FontFamily, c: char) -> bool {
    use skrifa::MetadataProvider as _;
    fonts.families.get(family).into_iter().flatten().filter(|name| !name.starts_with(PREFIX)).filter_map(|name| fonts.font_data.get(name)).any(
        |data| {
            let bytes: &[u8] = (*data.font).as_ref();
            skrifa::FontRef::from_index(bytes, data.index).is_ok_and(|font| font.charmap().map(c).is_some())
        },
    )
}

/// The place of a fallback face, from its name.
fn place(name: &str) -> Option<usize> {
    name.strip_prefix(PREFIX)?.parse().ok()
}

/// Put `faces` behind every other font of every family, in the order of their places. Whether
/// `fonts` changed.
pub(crate) fn add(fonts: &mut FontDefinitions, faces: &BTreeMap<usize, Arc<FontData>>) -> bool {
    let mut changed = false;
    for (at, data) in faces {
        let name = format!("{PREFIX}{at}");
        if fonts.font_data.contains_key(&name) {
            continue;
        }
        for names in fonts.families.values_mut() {
            let before = names.iter().position(|n| place(n).is_some_and(|p| p > *at)).unwrap_or(names.len());
            names.insert(before, name.clone());
        }
        fonts.font_data.insert(name, data.clone());
        changed = true;
    }
    changed
}

/// How many fallback faces egui draws with.
pub(crate) fn loaded(ctx: &egui::Context) -> usize {
    ctx.fonts(|f| f.definitions().font_data.keys().filter(|name| name.starts_with(PREFIX)).count())
}

/// Give `fonts` the fallback faces that `text` (the name of the interface's language, in itself)
/// needs, at once, and have the others read when they are wanted.
pub(crate) fn install(ctx: &egui::Context, fonts: &mut FontDefinitions, text: &str) {
    install_with(ctx, fonts, text, Search::new(&crate::theme::fallback_dirs(), crate::theme::FALLBACK_FACES, FALLBACK_FONT_CAP));
}

pub(crate) fn install_with(ctx: &egui::Context, fonts: &mut FontDefinitions, text: &str, mut search: Search<'static>) {
    let wanted: Vec<char> =
        text.chars().filter(|c| !c.is_ascii() && !draws_nothing(*c) && !other_faces_have(fonts, &FontFamily::Proportional, *c)).collect();
    let faces = search.faces_for(&wanted, &[]);
    add(fonts, &faces);
    ctx.add_plugin(Fallbacks { search: Some(search), faces, wanted, ..Default::default() });
}

/// What a reading thread brings back: the walk, and the faces it read.
type Read = (Search<'static>, BTreeMap<usize, Arc<FontData>>);

#[derive(Default)]
struct Fallbacks {
    /// The walk; a reading thread has it while it reads.
    search: Option<Search<'static>>,
    /// (In a lock because a plugin has to be `Sync`.)
    reading: Option<Mutex<Receiver<Read>>>,
    /// The faces given to egui.
    faces: BTreeMap<usize, Arc<FontData>>,
    /// The letters looked for that the other fonts don't have, not yet looked for.
    wanted: Vec<char>,
    /// The letters looked at, for each family.
    seen: HashMap<FontFamily, HashSet<char>>,
    /// The texts of the last pass, already looked at (a `Weak` keeps the address its own).
    texts: HashMap<usize, Weak<Galley>>,
}

impl Fallbacks {
    fn look_at(&mut self, fonts: &FontDefinitions, shape: &Shape, texts: &mut HashMap<usize, Weak<Galley>>, depth: usize) {
        match shape {
            Shape::Text(text) => {
                let key = Arc::as_ptr(&text.galley) as usize;
                if texts.insert(key, Arc::downgrade(&text.galley)).is_some() || self.texts.contains_key(&key) || text.galley.job.text.is_ascii() {
                    return;
                }
                for section in &text.galley.job.sections {
                    let part = text.galley.job.text.get(section.byte_range.start.0..section.byte_range.end.0).unwrap_or_default();
                    if part.is_ascii() {
                        continue;
                    }
                    let family = &section.format.font_id.family;
                    if !self.seen.contains_key(family) {
                        self.seen.insert(family.clone(), HashSet::new());
                    }
                    let Some(seen) = self.seen.get_mut(family) else { continue };
                    for c in part.chars().filter(|c| !c.is_ascii()) {
                        if seen.insert(c) && !draws_nothing(c) && !other_faces_have(fonts, family, c) {
                            self.wanted.push(c);
                        }
                    }
                }
            }
            Shape::Vec(shapes) if depth < MOST_NESTED => {
                for shape in shapes {
                    self.look_at(fonts, shape, texts, depth.saturating_add(1));
                }
            }
            _ => {}
        }
    }

    /// Take in what the reading thread brought.
    fn take(&mut self) {
        let Some(reading) = &mut self.reading else { return };
        match reading.get_mut().unwrap_or_else(|e| e.into_inner()).try_recv() {
            Ok((search, faces)) => {
                self.search = Some(search);
                self.faces.extend(faces);
                self.reading = None;
            }
            Err(TryRecvError::Empty) => {}
            // The thread ended without an answer: the letters it looked for stay boxes.
            Err(TryRecvError::Disconnected) => self.reading = None,
        }
    }

    /// Look for the letters wanted, on a thread of its own (at once, under test).
    fn read(&mut self, ctx: &egui::Context) {
        if self.wanted.is_empty() {
            return;
        }
        let Some(mut search) = self.search.take() else { return };
        let wanted = std::mem::take(&mut self.wanted);
        let have: Vec<usize> = self.faces.keys().copied().collect();
        if cfg!(test) {
            self.faces.extend(search.faces_for(&wanted, &have));
            self.search = Some(search);
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        let (ctx, window) = (ctx.clone(), ctx.viewport_id());
        let started = std::thread::Builder::new().name("fallback-fonts".into()).spawn(move || {
            let faces = search.faces_for(&wanted, &have);
            let _ = send.send((search, faces));
            ctx.request_repaint_of(window);
        });
        match started {
            Ok(_) => self.reading = Some(Mutex::new(receive)),
            Err(e) => log::warn!("couldn't start reading the fallback fonts: {e}"),
        }
    }
}

impl egui::Plugin for Fallbacks {
    fn debug_name(&self) -> &'static str {
        "mailcraft fallback fonts"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if self.seen.values().map(HashSet::len).sum::<usize>() > MOST_SEEN {
            self.seen.clear();
        }
        let mut texts = HashMap::with_capacity(self.texts.len());
        ctx.fonts(|f| {
            for clipped in &output.shapes {
                self.look_at(f.definitions(), &clipped.shape, &mut texts, 0);
            }
        });
        self.texts = texts;
        self.take();
        self.read(ctx);
        // (Looked at in every pass: fonts given by another part of the program in the same pass,
        // `fonts.rs`, take the place of these, and these of those; each gives its own again.)
        let missing = ctx.fonts(|f| self.faces.keys().any(|at| !f.definitions().font_data.contains_key(&format!("{PREFIX}{at}"))));
        if missing {
            let mut fonts = ctx.fonts(|f| f.definitions().clone());
            if add(&mut fonts, &self.faces) {
                ctx.set_fonts(fonts);
                // egui takes them in as the next pass begins, in every window.
                let windows: Vec<egui::ViewportId> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
                for window in windows {
                    ctx.request_repaint_of(window);
                }
                ctx.request_repaint();
            }
        }
    }
}

/// Every fallback face there is under `dirs`, by its place.
pub(crate) fn all(dirs: &[PathBuf], groups: &[&[&str]], cap: u64) -> Vec<Arc<FontData>> {
    let mut search = Search::new(dirs, groups, cap);
    std::iter::from_fn(|| search.next_face()).map(|bytes| Arc::new(FontData::from_owned(bytes))).collect()
}

#[cfg(test)]
#[path = "fallback_fonts_tests.rs"]
mod tests;

// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! `cargo xtask baseline [--base <rev>] [--results <file>]`: the security baseline
//! (`docs/casa-requirements.md`) holds what it says it holds.
//!
//! - Each of the 48 CASA and 41 DASA requirements of the pinned specification has exactly one row,
//!   with every column filled in and one of the four statuses; an UNKNOWN says what is missing.
//! - The table of counts agrees with the rows.
//! - The files and the tests the evidence names exist, so evidence can't be deleted unnoticed.
//! - `--base <rev>`: no status is worse than at `<rev>` without an exception that has not expired,
//!   or a new row saying that the problem was found and not caused by the change.
//! - `--results <file>`: what the release artifact checks found (`<ID> ok|bad <words>` a line)
//!   agrees with the rows: a `bad` passes only when its row is a FAIL and that very check is in
//!   `xtask/artifact-failures.txt`, so a known gap hides no new one.
//!
//! It can't tell whether the evidence shows what a row says: whoever changes a row does.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

pub const DOC: &str = "docs/casa-requirements.md";
/// The commit of the specification the rows are read against (the document must name it).
const PIN: &str = "63be51be0977512225c0bedf69c5dd69b98eab90";
const COLUMNS: usize = 7;
/// The artifact checks known to fail, one a line: `<ID> <words>`, as the checks write them.
const FAILURES: &str = "xtask/artifact-failures.txt";

/// How many requirements each group of the pinned specification has.
const CASA: &[(&str, u8)] = &[
    ("1.1", 3),
    ("1.2", 1),
    ("1.3", 4),
    ("2.1", 1),
    ("2.2", 3),
    ("2.3", 4),
    ("2.4", 1),
    ("3.1", 6),
    ("3.2", 2),
    ("3.3", 1),
    ("4.1", 4),
    ("5.1", 10),
    ("5.2", 1),
    ("6.1", 1),
    ("6.2", 1),
    ("6.3", 1),
    ("6.4", 1),
    ("6.5", 1),
    ("6.6", 1),
    ("6.7", 1),
];
const DASA: &[(&str, u8)] = &[
    ("1.1", 3),
    ("1.2", 4),
    ("1.3", 3),
    ("1.4", 4),
    ("1.5", 2),
    ("1.6", 3),
    ("1.7", 2),
    ("1.8", 2),
    ("1.9", 1),
    ("1.10", 2),
    ("2.1", 4),
    ("2.2", 1),
    ("2.3", 1),
    ("3.1", 2),
    ("3.2", 1),
    ("3.3", 2),
    ("4.1", 3),
    ("4.2", 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Pass,
    Fail,
    Unknown,
    NotApplicable,
}

impl Status {
    const ALL: [Status; 4] = [Status::Pass, Status::Fail, Status::Unknown, Status::NotApplicable];

    fn read(text: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|s| s.word() == text)
    }

    fn word(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Unknown => "UNKNOWN",
            Status::NotApplicable => "N/A",
        }
    }
}

/// A requirement's row: where it is, its status when that is one, and its evidence.
#[derive(Debug)]
struct Row {
    id: String,
    line: usize,
    status: Option<Status>,
    evidence: String,
}

/// Every ID of the pinned specification, `CASA-1.1.1` to `DASA-4.2.1`.
pub fn ids() -> Vec<String> {
    let of = |name: &str, groups: &[(&str, u8)]| -> Vec<String> {
        groups.iter().flat_map(|(group, n)| (1..=*n).map(move |i| format!("{group}.{i}"))).map(|id| format!("{name}-{id}")).collect()
    };
    let mut all = of("CASA", CASA);
    all.extend(of("DASA", DASA));
    all
}

/// The text of `# …Requirements` down to the next `## `: the rows. Other tables of the document
/// (what changed, the exceptions) name IDs too, and aren't rows.
fn section<'a>(text: &'a str, heading: &str) -> Vec<(usize, &'a str)> {
    let mut lines = text.lines().enumerate().skip_while(|(_, l)| l.trim_end() != heading);
    lines.next();
    lines.take_while(|(_, l)| !l.starts_with("## ")).map(|(i, l)| (i + 1, l)).collect()
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

/// The rows of `text`, and what is wrong with how they are written.
fn rows(text: &str) -> (Vec<Row>, Vec<String>) {
    let (mut rows, mut problems) = (Vec::new(), Vec::new());
    for (line, l) in section(text, "## The requirements") {
        let Some(cells) = cells(l) else { continue };
        let Some(id) = cells.first().filter(|c| c.starts_with("CASA-") || c.starts_with("DASA-")) else { continue };
        if cells.len() != COLUMNS {
            problems.push(format!("{DOC}:{line}: {id} has {} columns, not {COLUMNS}", cells.len()));
        }
        if cells.iter().any(|c| c.is_empty()) {
            problems.push(format!("{DOC}:{line}: {id} has an empty column"));
        }
        let word = cells.get(3).copied().unwrap_or_default();
        let status = Status::read(word);
        if status.is_none() {
            problems.push(format!("{DOC}:{line}: {id} has the status `{word}`, not PASS, FAIL, UNKNOWN or N/A"));
        }
        let evidence = cells.get(4).copied().unwrap_or_default().to_string();
        if status == Some(Status::Unknown) && !evidence.contains("**Missing:**") {
            problems.push(format!("{DOC}:{line}: {id} is UNKNOWN and doesn't say what is missing (`**Missing:** …`)"));
        }
        rows.push(Row { id: (*id).to_string(), line, status, evidence });
    }
    (rows, problems)
}

/// What is wrong with the document by itself.
pub fn check(text: &str) -> Vec<String> {
    let (rows, mut problems) = rows(text);
    if !text.contains(PIN) {
        problems.push(format!("{DOC}: doesn't name the pinned commit {PIN}"));
    }
    let known: BTreeSet<String> = ids().into_iter().collect();
    let mut seen: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for row in &rows {
        seen.entry(&row.id).or_default().push(row.line);
        if !known.contains(&row.id) {
            problems.push(format!("{DOC}:{}: {} is no requirement of the pinned specification", row.line, row.id));
        }
    }
    for id in ids() {
        match seen.get(id.as_str()).map(Vec::as_slice) {
            None => problems.push(format!("{DOC}: {id} has no row")),
            Some([_]) => {}
            Some(lines) => problems.push(format!("{DOC}: {id} has {} rows (lines {lines:?})", lines.len())),
        }
    }
    for name in ["CASA", "DASA"] {
        let count = |s: Status| rows.iter().filter(|r| r.id.starts_with(name) && r.status == Some(s)).count();
        let of = Status::ALL.map(count);
        let want = format!("| {name} | {} | {} | {} | {} | {} |", of[0], of[1], of[2], of[3], of.iter().sum::<usize>());
        if !text.lines().any(|l| l.trim_end() == want) {
            problems.push(format!("{DOC}: the counts don't agree with the rows; the {name} line should be `{want}`"));
        }
    }
    problems
}

/// The words in backticks of `text`.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

/// The repository file a piece of evidence names, without its symbol (`a/b.rs: name`).
fn file_named(word: &str) -> Option<&str> {
    const TOPS: &[&str] = &["crates/", "apps/", "packaging/", "docs/", "xtask/", "fuzz/", ".github/", ".cargo/"];
    let path = word.split([':', ' ']).next()?;
    (TOPS.iter().any(|t| path.starts_with(t)) && !path.contains(['*', '{', '<'])).then_some(path)
}

/// A test or function a piece of evidence names: a long name in snake case (not a C symbol, which
/// begins with an underscore).
fn function_named(word: &str) -> Option<&str> {
    let plain = !word.starts_with('_') && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    (plain && word.bytes().filter(|b| *b == b'_').count() >= 2).then_some(word)
}

/// The files and functions the evidence names that aren't there.
fn missing_evidence(text: &str, exists: impl Fn(&str) -> bool, functions: &BTreeSet<String>) -> Vec<String> {
    let mut problems = Vec::new();
    for row in rows(text).0 {
        for word in quoted(&row.evidence) {
            if let Some(path) = file_named(word)
                && !exists(path)
            {
                problems.push(format!("{DOC}:{}: {} names `{path}`, which isn't there", row.line, row.id));
            }
            if let Some(name) = function_named(word)
                && !functions.contains(name)
            {
                problems.push(format!("{DOC}:{}: {} names `{name}`, and no Rust file has a function of that name", row.line, row.id));
            }
        }
    }
    problems
}

/// The names after `fn ` in Rust source.
fn functions_in(source: &str, into: &mut BTreeSet<String>) {
    for piece in source.split("fn ").skip(1) {
        let name: String = piece.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if !name.is_empty() {
            into.insert(name);
        }
    }
}

/// The IDs with an exception that names a reason and an owner and holds on `today`
/// (`YYYY-MM-DD`, which sorts as text).
fn excepted(text: &str, today: &str) -> BTreeSet<String> {
    section(text, "## Exceptions")
        .into_iter()
        .filter_map(|(_, l)| match cells(l)?.as_slice() {
            [id, reason, owner, until] if !reason.is_empty() && !owner.is_empty() && crate::docs_log::is_date(until) && *until >= today => {
                Some((*id).to_string())
            }
            _ => None,
        })
        .collect()
}

/// The IDs with a row under "Found, not caused" that says what was found, how it is known to have been
/// there before, and when. `old`'s rows don't count: each covers only the change that adds it.
fn found(old: &str, new: &str) -> BTreeSet<String> {
    const HEADING: &str = "## Found, not caused";
    let before: BTreeSet<Vec<&str>> = section(old, HEADING).into_iter().filter_map(|(_, l)| cells(l)).collect();
    section(new, HEADING)
        .into_iter()
        .filter_map(|(_, l)| cells(l))
        .filter(|row| !before.contains(row))
        .filter_map(|row| match row.as_slice() {
            [id, what, shown, date] if !what.is_empty() && !shown.is_empty() && crate::docs_log::is_date(date) => Some((*id).to_string()),
            _ => None,
        })
        .collect()
}

/// The rows of `new` that are worse than in `old`: a PASS that is anything else (N/A has to be the
/// owner's word too), and anything that has become FAIL. A document from before the IDs had their
/// prefixes has no rows to compare.
///
/// The second list is what an exception, or a problem found and not caused, let through. That it is
/// so is for whoever reviews the change to see: the document can't prove it, as the change may have written both.
fn worse(old: &str, new: &str, today: &str) -> (Vec<String>, Vec<String>) {
    let before: BTreeMap<String, Status> = rows(old).0.into_iter().filter_map(|r| Some((r.id, r.status?))).collect();
    let (excepted, found) = (excepted(new, today), found(old, new));
    let (mut problems, mut let_through) = (Vec::new(), Vec::new());
    for row in rows(new).0 {
        let (Some(now), Some(was)) = (row.status, before.get(&row.id).copied()) else { continue };
        let bad = now != was && (was == Status::Pass || now == Status::Fail);
        if !bad {
            continue;
        }
        let change = format!("{} went from {} to {}", row.id, was.word(), now.word());
        if excepted.contains(&row.id) {
            let_through.push(format!("{change} under an exception: check that the owner approved it, before this is merged"));
        } else if now != Status::NotApplicable && found.contains(&row.id) {
            let_through.push(format!("{change}, said to be found and not caused by this change: check that the base has the problem"));
        } else {
            problems.push(format!("{DOC}:{}: {change} without an exception the owner approved (› Exceptions), or a new row saying it was there before (› Found, not caused)", row.line));
        }
    }
    (problems, let_through)
}

/// What the artifact checks found, held against the rows: what fails, and what is only said.
/// A `bad` passes only when its row is a FAIL and `failures` ([`FAILURES`]) lists that very check: a
/// row stands for several checks on several files, and a known one must not hide another.
fn against(text: &str, failures: &str, results: &str) -> (Vec<String>, Vec<String>) {
    let known: BTreeSet<&str> = failures.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let status: BTreeMap<String, Status> = rows(text).0.into_iter().filter_map(|r| Some((r.id, r.status?))).collect();
    let (mut problems, mut notes) = (Vec::new(), Vec::new());
    let mut any = false;
    for line in results.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut words = line.splitn(3, ' ');
        let (id, found, what) = (words.next().unwrap_or_default(), words.next().unwrap_or_default(), words.next().unwrap_or_default());
        any = true;
        match (status.get(id), found) {
            (Some(Status::Fail), "bad") if !known.contains(format!("{id} {what}").as_str()) => {
                problems.push(format!("{id} is a FAIL in {DOC}, but not for this, which is new ({FAILURES}): {what}"));
            }
            (Some(was), "bad") if *was != Status::Fail => problems.push(format!("{id} is {} in {DOC}, and the check says: {what}", was.word())),
            (Some(_), "ok") if known.contains(format!("{id} {what}").as_str()) => {
                notes.push(format!("::warning::{id} now passes, so take it out of {FAILURES}: {what}"));
            }
            (Some(_), "ok" | "bad") => notes.push(format!("{id} {found}: {what}")),
            _ => problems.push(format!("not a result: `{line}`")),
        }
    }
    if !any {
        problems.push("no results: the checks didn't run".into());
    }
    (problems, notes)
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Today's date (UTC), as the exceptions write theirs.
fn today() -> Result<String, String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    Ok(date(now.as_secs() / 86_400))
}

/// The date `days` after 1970-01-01.
fn date(days: u64) -> String {
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let (mut year, mut left) = (1970, days);
    while left >= if leap(year) { 366 } else { 365 } {
        left -= if leap(year) { 366 } else { 365 };
        year += 1;
    }
    let mut month = 1;
    for length in [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if left < length {
            break;
        }
        left -= length;
        month += 1;
    }
    format!("{year:04}-{month:02}-{:02}", left + 1)
}

pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    const USAGE: &str = "usage: cargo xtask baseline [--base <rev>] [--results <file>]";
    let (mut base, mut results) = (None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        match *arg {
            "--base" => base = Some(*value),
            "--results" => results = Some(*value),
            _ => return Err(USAGE.into()),
        }
    }
    let text = std::fs::read_to_string(root.join(DOC)).map_err(|e| format!("{DOC}: {e}"))?;
    let mut problems = check(&text);

    let mut functions = BTreeSet::new();
    for file in git(root, &["ls-files", "--cached", "--others", "--exclude-standard", "*.rs"])?.lines() {
        // (A file deleted and not yet committed is listed and can't be read.)
        if let Ok(source) = std::fs::read_to_string(root.join(file)) {
            functions_in(&source, &mut functions);
        }
    }
    problems.extend(missing_evidence(&text, |p| root.join(p).exists(), &functions));

    if let Some(rev) = base {
        // (A revision that isn't there is an error; a revision without the document has no rows.)
        git(root, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).map_err(|_| format!("no commit `{rev}`"))?;
        let old = git(root, &["show", &format!("{rev}:{DOC}")]).unwrap_or_default();
        let (bad, let_through) = worse(&old, &text, &today()?);
        problems.extend(bad);
        // (`::warning::` shows on the pull request itself, beside a green check.)
        let_through.iter().for_each(|n| println!("::warning::{n}"));
    }
    if let Some(file) = results {
        let found = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let failures = std::fs::read_to_string(root.join(FAILURES)).map_err(|e| format!("{FAILURES}: {e}"))?;
        let (bad, notes) = against(&text, &failures, &found);
        problems.extend(bad);
        notes.iter().for_each(|n| println!("{n}"));
    }
    if problems.is_empty() {
        println!("baseline: {} requirements, each with one row, a status and evidence that is there", ids().len());
        return Ok(());
    }
    problems.iter().for_each(|p| eprintln!("{p}"));
    Err(format!("{} problem(s) in the security baseline ({DOC})", problems.len()))
}

#[cfg(test)]
#[path = "baseline_tests.rs"]
mod tests;

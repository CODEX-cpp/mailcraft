// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

/// (Windows checks the document out with its own line endings, and the tests look for several lines.)
fn real() -> String {
    std::fs::read_to_string(crate::root().join(DOC)).unwrap().replace("\r\n", "\n")
}

/// The document with the row of `id` put through `change`.
fn with_row(id: &str, change: impl Fn(&str) -> String) -> String {
    let start = format!("| {id} | ");
    let mut in_rows = false;
    let mut hit = 0;
    let out: Vec<String> = real()
        .lines()
        .map(|l| {
            if l.starts_with("## ") {
                in_rows = l == "## The requirements";
            }
            if in_rows && l.starts_with(&start) {
                hit += 1;
                change(l)
            } else {
                l.to_string()
            }
        })
        .collect();
    assert_eq!(hit, 1, "{id}");
    out.join("\n")
}

fn says(problems: &[String], words: &str) -> bool {
    problems.iter().any(|p| p.contains(words))
}

#[test]
fn the_specification_has_48_and_41_requirements() {
    let all = ids();
    assert_eq!(all.iter().filter(|i| i.starts_with("CASA-")).count(), 48);
    assert_eq!(all.iter().filter(|i| i.starts_with("DASA-")).count(), 41);
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), 89);
    assert!(all.contains(&"CASA-5.1.10".to_string()) && all.contains(&"DASA-1.10.2".to_string()));
}

#[test]
fn the_baseline_in_the_repository_holds() {
    assert_eq!(check(&real()), Vec::<String>::new());
}

#[test]
fn a_row_removed_doubled_or_made_up_is_found() {
    for id in ids() {
        assert!(says(&check(&with_row(&id, |_| String::new())), &format!("{id} has no row")), "{id}");
    }
    assert!(says(&check(&with_row("DASA-1.1.1", |l| format!("{l}\n{l}"))), "DASA-1.1.1 has 2 rows"));
    assert!(says(&check(&with_row("DASA-1.1.1", |l| l.replacen("DASA-1.1.1", "DASA-9.9.9", 1))), "DASA-9.9.9 is no requirement"));
}

#[test]
fn a_status_that_is_none_an_empty_column_and_an_unknown_with_nothing_missing_are_found() {
    assert!(says(&check(&with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| Met |", 1))), "has the status `Met`"));
    assert!(says(&check(&with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "|  |", 1))), "has an empty column"));
    assert!(says(&check(&with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| PASS | more |", 1))), "has 8 columns"));
    assert!(says(&check(&with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| UNKNOWN |", 1))), "doesn't say what is missing"));
}

#[test]
fn counts_that_dont_agree_with_the_rows_are_found() {
    assert!(says(&check(&with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| FAIL |", 1))), "the counts don't agree"));
}

#[test]
fn evidence_that_is_gone_is_found() {
    let text = with_row("DASA-2.1.1", |l| l.replacen("V8:", "`crates/gone.rs: thing`, `a_test_that_was_deleted`:", 1));
    let problems = missing_evidence(&text, |p| p != "crates/gone.rs", &BTreeSet::new());
    assert!(says(&problems, "names `crates/gone.rs`"));
    assert!(says(&problems, "names `a_test_that_was_deleted`"));
    let mut found = BTreeSet::new();
    functions_in("pub fn one_two_three() {}\nasync fn four<'a>(x: &'a str) {}", &mut found);
    assert!(found.contains("one_two_three") && found.contains("four"));
}

#[test]
fn a_worse_status_needs_an_exception_that_has_not_expired() {
    let old = real();
    let lost = with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| UNKNOWN |", 1));
    assert!(says(&worse(&old, &lost, "2026-12-22").0, "DASA-2.1.1 went from PASS to UNKNOWN"));
    let dodged = with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| N/A |", 1));
    assert!(says(&worse(&old, &dodged, "2026-12-22").0, "from PASS to N/A"));
    let failed = with_row("DASA-1.9.1", |l| l.replacen("| UNKNOWN |", "| FAIL |", 1));
    assert!(says(&worse(&old, &failed, "2026-12-22").0, "from UNKNOWN to FAIL"));

    let head = "| ID | Reason | Owner | Expires (YYYY-MM-DD) |\n|---|---|---|---|";
    assert!(lost.contains(head));
    let with = |row: &str| lost.replacen(head, &format!("{head}\n{row}"), 1);
    let (bad, let_through) = worse(&old, &with("| DASA-2.1.1 | why | who | 2027-01-31 |"), "2026-12-22");
    assert!(bad.is_empty() && says(&let_through, "check that the owner approved it"), "let through, and said");
    for row in [
        "| DASA-2.1.1 | why | who | 2026-12-21 |",
        "| DASA-2.1.1 |  | who | 2027-01-31 |",
        "| DASA-2.1.1 | why | who | never |",
        "| DASA-2.1.1 | why | who | 2026-13-01 |",
        "| DASA-2.1.1 | why | who | 2027-02-29 |",
    ] {
        assert!(!worse(&old, &with(row), "2026-12-22").0.is_empty(), "{row}");
    }
}

#[test]
fn a_problem_that_was_there_before_is_said_and_blocks_nothing() {
    let old = real();
    let head = "| ID | What was found | How it is known to have been there before | Found (YYYY-MM-DD) |\n|---|---|---|---|";
    let with = |text: &str, row: &str| {
        assert!(text.contains(head));
        text.replacen(head, &format!("{head}\n{row}"), 1)
    };
    let row = "| DASA-2.1.1 | what | in v0.18.0 | 2026-12-22 |";
    for now in ["FAIL", "UNKNOWN"] {
        let corrected = with_row("DASA-2.1.1", |l| l.replacen("| PASS |", &format!("| {now} |"), 1));
        let (bad, said) = worse(&old, &with(&corrected, row), "2026-12-22");
        assert!(bad.is_empty() && says(&said, "check that the base has the problem"), "{now}");
        // A row from an earlier change excuses nothing.
        assert!(!worse(&with(&old, row), &with(&corrected, row), "2026-12-22").0.is_empty(), "{now}");
        for row in [
            "| DASA-2.1.2 | what | in v0.18.0 | 2026-12-22 |",
            "| DASA-2.1.1 |  | in v0.18.0 | 2026-12-22 |",
            "| DASA-2.1.1 | what |  | 2026-12-22 |",
            "| DASA-2.1.1 | what | in v0.18.0 | lately |",
        ] {
            assert!(!worse(&old, &with(&corrected, row), "2026-12-22").0.is_empty(), "{row}");
        }
    }
    let dodged = with_row("DASA-2.1.1", |l| l.replacen("| PASS |", "| N/A |", 1));
    assert!(!worse(&old, &with(&dodged, row), "2026-12-22").0.is_empty(), "nothing found makes a requirement not apply");
}

#[test]
fn a_better_status_and_a_document_from_before_the_ids_are_no_regression() {
    let better = with_row("DASA-1.9.1", |l| l.replacen("| UNKNOWN |", "| PASS |", 1));
    assert!(worse(&real(), &better, "2026-12-22").0.is_empty());
    assert!(worse("## The requirements\n| 1.1.1 | 2.2.1 | a | b | Met |\n", &real(), "2026-12-22").0.is_empty());
}

#[test]
fn results_are_held_against_the_rows() {
    let text = real();
    let against = |known: &str, results: &str| super::against(&text, known, results);
    assert!(says(&against("", "DASA-2.1.1 bad x: ASLR\n").0, "DASA-2.1.1 is PASS"));
    assert!(says(&against("DASA-2.1.1 x: ASLR", "DASA-2.1.1 bad x: ASLR\n").0, "DASA-2.1.1 is PASS"), "the list waives no PASS");
    assert!(says(&against("", "DASA-1.2.4 bad a key\n").0, "DASA-1.2.4 is UNKNOWN"));
    assert!(against("", "DASA-2.1.1 ok x: ASLR\n").0.is_empty());
    assert!(!against("", "").0.is_empty(), "no results is no pass");
    assert!(!against("", "DASA-2.1.1 maybe\n").0.is_empty());
}

#[test]
fn a_known_failure_hides_no_other_of_its_requirement() {
    let known = "# why\nDASA-3.2.1 app: stapled\n";
    let (bad, notes) = against(&real(), known, "DASA-3.2.1 bad app: stapled\nDASA-3.2.1 ok app: signed\n");
    assert!(bad.is_empty() && notes.len() == 2);
    let (bad, _) = against(&real(), known, "DASA-3.2.1 bad app: stapled\nDASA-3.2.1 bad app: signed\n");
    assert!(bad.len() == 1 && says(&bad, "which is new"));
    let (bad, notes) = against(&real(), known, "DASA-3.2.1 ok app: stapled\n");
    assert!(bad.is_empty() && says(&notes, "take it out"));
}

#[test]
fn dates_are_the_calendars() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(11_016), "2000-02-29");
    assert_eq!(date(20_454), "2026-01-01");
}

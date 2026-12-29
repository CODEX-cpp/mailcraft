// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A message whose text goes on after a file: every text part is in the body, in order.
//!
//! The shape Exchange gives such a part (`ATT00001.htm`, a size and dates, marked `attachment`)
//! is from public descriptions of it, not checked on a real message. Synthetic mail only.
use proptest::prelude::*;

use crate::body_parts::is_exchange_name;
use crate::{Message, parse};

const DOCX: &str = "Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document; name=\"plan.docx\"\nContent-Disposition: attachment; filename=\"plan.docx\"\nContent-Transfer-Encoding: base64\n\nUEsDBA==";

/// A `multipart/<kind>` of `parts`, each its header and body.
fn multi(kind: &str, boundary: &str, parts: &[&str]) -> String {
    let parts: String = parts.iter().map(|p| format!("--{boundary}\n{p}\n")).collect();
    format!("Content-Type: multipart/{kind}; boundary={boundary}\n\n{parts}--{boundary}--\n")
}

fn read(entity: &str) -> Message {
    parse(format!("From: ada@example.org\nTo: bob@example.org\nSubject: Plans\nMIME-Version: 1.0\n{entity}").replace('\n', "\r\n").as_bytes())
}

fn html(text: &str) -> String {
    format!("Content-Type: text/html; charset=utf-8\n\n<html><head></head><body><div>{text}</div></body></html>")
}

fn plain(text: &str) -> String {
    format!("Content-Type: text/plain; charset=utf-8\n\n{text}")
}

/// A part as Exchange writes one that came without a name.
fn named(media_type: &str, name: &str, disposition: &str, body: &str) -> String {
    let disposition = match disposition {
        "" => String::new(),
        d => format!(
            "Content-Disposition: {d}; filename=\"{name}\"; size={};\n\tcreation-date=\"Mon, 28 Dec 2026 09:00:00 GMT\";\n\tmodification-date=\"Mon, 28 Dec 2026 09:00:00 GMT\"\n",
            body.len()
        ),
    };
    format!("Content-Type: {media_type}; name=\"{name}\"\nContent-Description: {name}\n{disposition}\n{body}")
}

fn names(m: &Message) -> Vec<&str> {
    m.attachments.iter().map(|a| a.name.as_str()).collect()
}

/// The words of the body as the reading pane shows it.
fn shown(m: &Message) -> String {
    let text = m.body.html.as_deref().map_or_else(|| m.body.text.clone(), mailcraft_html::to_text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn html_after_a_file_goes_on_with_the_body() {
    let m = read(&multi("mixed", "b", &[&html("First"), DOCX, &html("Second"), DOCX, &html("Third")]));
    assert_eq!(shown(&m), "First Second Third");
    assert_eq!(names(&m), ["plan.docx", "plan.docx"]);
}

#[test]
fn a_text_that_exchange_named_goes_on_with_the_body() {
    for disposition in ["attachment", "inline", ""] {
        let part = |name: &str, text: &str| named("text/html", name, disposition, &format!("<html><body><div>{text}</div></body></html>"));
        let m = read(&multi("mixed", "b", &[&html("First"), DOCX, &part("ATT00001.htm", "Second"), DOCX, &part("ATT00002.htm", "Third")]));
        assert_eq!(shown(&m), "First Second Third", "{disposition}");
        assert_eq!(m.body.text, "First\n\nSecond\n\nThird", "{disposition}");
        assert_eq!(names(&m), ["plan.docx", "plan.docx"], "{disposition}");

        // The same in plain text.
        let part = |name: &str, text: &str| named("text/plain", name, disposition, text);
        let m = read(&multi("mixed", "b", &[&plain("First"), DOCX, &part("ATT00001.txt", "Second"), DOCX, &part("ATT00002.txt", "Third")]));
        assert_eq!((m.body.text.as_str(), m.body.html.as_deref()), ("First\n\nSecond\n\nThird", None), "{disposition}");
        assert_eq!(names(&m), ["plan.docx", "plan.docx"], "{disposition}");
    }
    // After a body in two versions, as Exchange sends it.
    let both = multi("alternative", "a", &[&plain("First"), &html("First")]);
    let part = named("text/html", "ATT00001.htm", "attachment", "<html><body>Second</body></html>");
    let m = read(&multi("mixed", "b", &[&both, DOCX, &part]));
    assert_eq!((shown(&m).as_str(), m.body.text.as_str()), ("First Second", "First\n\nSecond"));
    assert_eq!(names(&m), ["plan.docx"]);
}

#[test]
fn plain_text_and_html_mixed_are_both_shown_in_their_order() {
    let m = read(&multi("mixed", "b", &[&plain("First"), DOCX, &html("Second"), DOCX, &plain("Third")]));
    assert_eq!((shown(&m).as_str(), m.body.text.as_str()), ("First Second Third", "First\n\nSecond\n\nThird"));
    let m = read(&multi("mixed", "b", &[&html("First"), DOCX, &plain("Second <b>not bold</b>"), DOCX, &html("Third")]));
    assert_eq!(shown(&m), "First Second <b>not bold</b> Third");
    // HTML with no element round it doesn't run on in the line before.
    let bare = |text: &str| format!("Content-Type: text/html\n\n{text}");
    let m = read(&multi("mixed", "b", &[&bare("First"), DOCX, &bare("Second")]));
    assert_eq!(m.body.text, "First\n\nSecond");
}

#[test]
fn a_text_file_somebody_attached_stays_a_file() {
    for (media_type, name, disposition) in [
        ("text/plain", "notes.txt", "attachment"),
        ("text/plain", "notes.txt", "inline"),
        ("text/plain", "notes.txt", ""),
        ("text/html", "page.html", "inline"),
        ("text/html", "ATTENDEES.htm", "attachment"),
        ("text/plain", "ATT0001.txt", "attachment"),
        ("text/plain", "ATT00001.htm", "attachment"),
        ("text/plain", "ATT00001-old.txt", "attachment"),
        ("text/csv", "ATT00001.csv", "attachment"),
        ("text/plain", "ATT00001.txt", "x-other"),
    ] {
        let m = read(&multi("mixed", "b", &[&plain("First"), DOCX, &named(media_type, name, disposition, "Mine")]));
        assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["plan.docx", name]), "{name} {disposition}");
        assert_eq!(m.attachments[1].data.as_slice(), b"Mine");
    }
    // Marked as a file, with no name.
    let m = read(&multi("mixed", "b", &[&plain("First"), "Content-Type: text/plain\nContent-Disposition: attachment\n\nMine"]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["attachment.txt"]));
}

#[test]
fn a_name_exchange_gives_counts_only_beside_the_text_it_goes_on_with() {
    let part = named("text/plain", "ATT00001.txt", "attachment", "Second");
    // Before any text, alone, a version of the body, beside a signature, in an attached message.
    let m = read(&multi("mixed", "b", &[&part, &plain("First")]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["ATT00001.txt"]));
    assert_eq!(names(&read(&part)), ["ATT00001.txt"]);
    let m = read(&multi("alternative", "b", &[&plain("First"), &part]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["ATT00001.txt"]));
    let m = read(&multi("signed", "b", &[&plain("First"), &part]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["ATT00001.txt"]));
    let inner = format!("Content-Type: message/rfc822\n\nSubject: Inner\n{}", multi("mixed", "i", &[&plain("Inner"), &part]));
    let m = read(&multi("mixed", "b", &[&plain("First"), &inner]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["message.eml"]));
    // Beside the text in another multipart than its own.
    let m = read(&multi("mixed", "b", &[&plain("First"), &multi("mixed", "i", &[DOCX, &part])]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["plan.docx", "ATT00001.txt"]));
}

#[test]
fn an_empty_part_exchange_made_is_neither_shown_nor_listed() {
    let blank = named("text/plain", "ATT00001.txt", "attachment", " \n\n");
    let line = named("text/html", "ATT00002.htm", "attachment", "<html><head><meta charset=utf-8></head><body><div><br>&nbsp;</div></body></html>");
    let m = read(&multi("mixed", "b", &[&html("First"), DOCX, &blank, &line]));
    assert_eq!((m.body.text.as_str(), names(&m)), ("First", vec!["plan.docx"]));
    assert!(!m.body.html.unwrap().contains("<br>"));
    // One with a picture or hidden words is not empty; nor is a blank file somebody attached.
    let picture = named("text/html", "ATT00001.htm", "attachment", "<img src=\"cid:logo@example.org\">");
    let hidden = named("text/html", "ATT00002.htm", "attachment", "<p style=\"display:none\">Unseen</p>");
    let m = read(&multi("mixed", "b", &[&html("First"), &picture, &hidden, &named("text/plain", "empty.txt", "attachment", " ")]));
    assert!(m.body.html.as_deref().is_some_and(|h| h.contains("cid:logo@example.org")));
    assert_eq!((m.hidden_text.as_str(), names(&m)), ("Unseen", vec!["empty.txt"]));
}

#[test]
fn an_alternative_gives_one_version_and_the_rest_of_the_message_stays() {
    // Apple Mail: all the text in plain, or the HTML with the file between.
    let rich = multi("mixed", "m", &[&html("First"), DOCX, &html("Second")]);
    let m = read(&multi("alternative", "a", &[&plain("First\nSecond"), &rich]));
    assert_eq!((shown(&m).as_str(), m.body.text.as_str()), ("First Second", "First\nSecond"));
    // Text beside the HTML that the plain version doesn't have is in both.
    let rich = multi("mixed", "m", &[&html("First"), DOCX, &plain("A footer")]);
    let m = read(&multi("alternative", "a", &[&plain("First"), &rich]));
    assert_eq!((shown(&m).as_str(), m.body.text.as_str()), ("First A footer", "First\n\nA footer"));
    // Text before the alternative is no version of it.
    let both = multi("alternative", "a", &[&plain("Second"), &html("Second")]);
    let m = read(&multi("mixed", "b", &[&plain("First"), &both]));
    assert_eq!((shown(&m).as_str(), m.body.text.as_str()), ("First Second", "First\n\nSecond"));
    // A named text of the version that isn't shown is listed.
    let other = multi("mixed", "m", &[&plain("First"), &named("text/plain", "ATT00001.txt", "attachment", "Second")]);
    let m = read(&multi("alternative", "a", &[&other, &html("First")]));
    assert_eq!((shown(&m).as_str(), names(&m)), ("First", vec!["ATT00001.txt"]));
}

#[test]
fn a_part_the_body_cannot_show_is_listed_in_its_place() {
    // Taken in by what the part before left open, or hidden by its style sheet.
    for open in ["First<!-- not closed", "First<style>.x{display:none}</style><div class=x>", "First<textarea><!--"] {
        let first = format!("Content-Type: text/html\n\n{open}");
        let second = named("text/html", "ATT00001.htm", "attachment", "<div class=x>Second</div>");
        let m = read(&multi("mixed", "b", &[&first, DOCX, &second, DOCX]));
        let seen = shown(&m).contains("Second");
        assert!(seen || names(&m) == ["plan.docx", "ATT00001.htm", "plan.docx"], "{open}: {:?} {:?}", shown(&m), names(&m));
    }
    let m = read(&multi("mixed", "b", &["Content-Type: text/html\n\nFirst<!-- not closed", DOCX, &html("Second")]));
    assert_eq!(names(&m), ["plan.docx", "attachment.html"]);
    assert!(String::from_utf8_lossy(&m.attachments[1].data).contains("Second"));
    // Past the most that is read of a body.
    let long = "word ".repeat(mailcraft_html::MAX_INPUT / 5 + 10);
    for first in [plain(&long), html(&long)] {
        let m = read(&multi("mixed", "b", &[&first, &named("text/plain", "ATT00001.txt", "inline", "Second"), DOCX]));
        assert_eq!(names(&m), ["ATT00001.txt", "plan.docx"]);
    }
}

#[test]
fn thousands_of_parts_are_read_quickly_and_none_is_lost() {
    // Each hidden by the first part's style sheet, before a long text that is shown.
    let hidden: Vec<String> =
        (0..5_000).map(|i| named("text/html", &format!("ATT{i:05}.htm"), "attachment", &format!("<p class=x>part{i}</p>"))).collect();
    let long = html(&"word ".repeat(200_000));
    let first = "Content-Type: text/html\n\n<style>.x{display:none}</style>First".to_string();
    let parts: Vec<&str> = [&first, &long].into_iter().chain(&hidden).map(String::as_str).collect();
    let started = std::time::Instant::now();
    let m = read(&multi("mixed", "b", &parts));
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    assert!(m.parts_cut);
    assert_eq!(m.attachments.len(), 997);
    assert_eq!(names(&m)[..2], ["ATT00000.htm", "ATT00001.htm"]);
    // Shown ones, in plain text beside HTML.
    let small: Vec<String> = (0..5_000).map(|i| if i % 2 == 0 { plain(&format!("part{i}.")) } else { html(&format!("part{i}.")) }).collect();
    let m = read(&multi("mixed", "b", &small.iter().map(String::as_str).collect::<Vec<_>>()));
    assert!(m.parts_cut && m.attachments.is_empty());
    let want: Vec<String> = (0..999).map(|i| format!("part{i}.")).collect();
    assert_eq!(shown(&m), want.join(" "));
}

#[test]
fn names_that_exchange_gives() {
    for (name, media_type) in [("ATT00001.htm", "text/html"), ("att00012.HTML", "text/html"), ("ATT1234567.txt", "text/plain")] {
        assert!(is_exchange_name(name, media_type), "{name}");
    }
    for name in [
        "",
        "ATT",
        "ATT.txt",
        "ATT1234.txt",
        "ATT00001",
        "ATT00001.txt.txt",
        "xATT00001.txt",
        "ATT0000a.txt",
        "\u{e9}\u{e9}00001.txt",
        "ATT00001.pdf",
    ] {
        assert!(!is_exchange_name(name, "text/plain"), "{name}");
    }
    assert!(!is_exchange_name("ATT00001.txt", "text/html") && !is_exchange_name("ATT00001.txt", "application/pdf"));
}

proptest! {
    /// Every word of every text part is in the body shown or in a listed file, and each file is
    /// there once, in order.
    #[test]
    fn no_part_is_lost(parts in proptest::collection::vec((0u8..7, "[a-z]{1,8}", "(<p>|</p>|<!--|-->|<div>|</div>|<table>|<td>|<b>|<style>|</style>|x ){0,3}"), 1..8)) {
        let mut words = Vec::new();
        let parts: Vec<String> = parts
            .into_iter()
            .enumerate()
            .map(|(i, (kind, word, markup))| {
                let word = format!("{word}{i}q");
                words.push(word.clone());
                match kind {
                    0 | 1 => plain(&word),
                    2 | 3 => format!("Content-Type: text/html\n\n<p>{word}</p>{markup}"),
                    4 => named("text/plain", "ATT00001.txt", "attachment", &word),
                    5 => named("text/html", "ATT00002.htm", "inline", &word),
                    _ => named("text/plain", "notes.txt", "attachment", &word),
                }
            })
            .collect();
        let m = read(&multi("mixed", "b", &parts.iter().map(String::as_str).collect::<Vec<_>>()));
        let pane = shown(&m);
        for word in words {
            let filed = m.attachments.iter().any(|a| String::from_utf8_lossy(&a.data).contains(&word));
            prop_assert!(pane.contains(&word) || filed, "{} in {:?} {:?}", word, pane, names(&m));
        }
    }
}

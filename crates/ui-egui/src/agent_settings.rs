// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! What an agent is given of the window's state by the methods the gate lets through unasked
//! (`ui.inspect`, `ui.alerts`): what is listed here, and nothing else.
//!
//! A new field of [`crate::UiState`], of the engine's preferences or of the view is left out until
//! somebody lists it. A setting is listed only beside a command that is safe for agents and sets
//! or shows it: one whose own command asks the owner, or is never an agent's, stays out, and so
//! does one with no command of its own. The owner's own scripts get everything.

use serde_json::{Value, json};

/// The fields of [`crate::UiState`], each with its command. (`options` and `view` have lists of
/// their own: [`OPTIONS`], [`VIEW`].)
pub(crate) const SETTINGS: &[(&str, &str)] = &[
    ("tab", "ui.tab"),
    ("backstage", "ui.backstage"),
    ("backstagePage", "ui.backstage"),
    ("ribbonCollapsed", "ui.collapseRibbon"),
    ("ribbonMode", "ui.ribbonMode"),
    ("showFormattingMarks", "ui.showFormattingMarks"),
    ("theme", "ui.theme"),
    ("highContrast", "ui.highContrast"),
    ("animations", "ui.animations"),
    ("accent", "ui.accent"),
    ("customAccent", "ui.accent"),
    ("darkStyle", "ui.darkStyle"),
    ("startView", "ui.startView"),
    ("lightMessages", "ui.lightMessages"),
    ("lightCompose", "ui.lightCompose"),
    ("checkSpellingAsYouType", "ui.spelling"),
    ("spellingLanguage", "ui.spelling"),
    ("spellingIgnoreUppercase", "ui.spelling"),
    ("spellingIgnoreNumbers", "ui.spelling"),
    ("showBcc", "ui.showBcc"),
    ("showCc", "ui.showCc"),
    ("interfaceSize", "ui.interfaceSize"),
    ("language", "ui.language"),
    ("collapsedFolders", "ui.toggleFolder"),
    ("pinFavorites", "ui.pinFavorites"),
    ("showAllAccounts", "ui.showAllAccounts"),
];

/// The engine's preferences (`options`), each with its command.
pub(crate) const OPTIONS: &[(&str, &str)] = &[
    ("columns", "view.columns"),
    ("previewLines", "view.previewLines"),
    ("showGroups", "view.groups"),
    ("oneLine", "view.oneLine"),
    ("olderByMonth", "view.olderByMonth"),
    ("tightSpacing", "view.density"),
    ("shadeRows", "view.shadeRows"),
    ("highlightUnread", "view.highlightUnread"),
    ("compactRows", "view.compactRows"),
    ("zoom", "view.zoom"),
    ("timeScale", "view.timeScale"),
    ("weekNumbers", "view.weekNumbers"),
    ("ownWorkHours", "view.workHours"),
    ("ownFavorites", "view.favorites"),
    ("timeZone", "view.timeZone"),
    ("secondZone", "view.timeZone"),
    ("zoneLabel", "view.timeZone"),
    ("secondZoneLabel", "view.timeZone"),
];

/// How the window is arranged and what it shows, which `view.inspect` (safe) answers too.
pub(crate) const VIEW: &[&str] = &[
    "module",
    "folder",
    "sort",
    "sortDescending",
    "thenBy",
    "conversations",
    "filter",
    "gmailTabs",
    "unified",
    "search",
    "scope",
    "readingPane",
    "folderPane",
    "navFoot",
    "calendar",
    "date",
    "days",
    "weeks",
    "inCalendar",
    "overlay",
    "overlayFront",
    "peopleSearch",
    "peopleSort",
    "taskFilter",
    "taskSort",
    "taskAccount",
    "tasksOnly",
    "peopleAccount",
    "peopleBook",
];

/// The rest of `ui.inspect`: what is on the screen, and what the window is doing.
const INSPECT: &[&str] = &[
    "ui",
    "view",
    "selection",
    "composing",
    "beingWritten",
    "dialog",
    "panel",
    "agentQuestion",
    "windows",
    "window",
    "items",
    "title",
    "dirty",
    "syncing",
    "saving",
    "opening",
    "mailboxEncryption",
    "status",
    "textSelection",
    "perf",
    "input",
];

/// `input` of it: where the keyboard is, not what was pressed.
const INPUT: &[&str] = &["windowFocused", "focus", "bodyFocused"];

/// `ui.alerts`: its two switches are settings the owner is asked about (`ui.desktopAlerts`).
const ALERTS: &[&str] = &["available", "trouble", "shown"];

/// Only the fields of `value` that `given` says yes to; nothing of what has no fields.
fn keep(value: &mut Value, given: impl Fn(&str) -> bool) {
    match value.as_object_mut() {
        Some(fields) => fields.retain(|name, _| given(name)),
        None => *value = json!({}),
    }
}

/// `ui.inspect`'s answer (`all`) as an agent gets it.
pub(crate) fn inspected(mut all: Value) -> Value {
    keep(&mut all, |name| INSPECT.contains(&name));
    let listed = |list: &'static [(&str, &str)]| move |name: &str| list.iter().any(|(field, _)| *field == name);
    let ui = &mut all["ui"];
    keep(ui, |name| matches!(name, "options" | "view") || listed(SETTINGS)(name));
    keep(&mut ui["options"], listed(OPTIONS));
    keep(&mut ui["view"], |name| VIEW.contains(&name));
    keep(&mut all["view"], |name| VIEW.contains(&name));
    keep(&mut all["input"], |name| INPUT.contains(&name));
    all
}

/// `ui.alerts`' answer (`all`) as an agent gets it.
pub(crate) fn alerts(mut all: Value) -> Value {
    keep(&mut all, |name| ALERTS.contains(&name));
    all
}

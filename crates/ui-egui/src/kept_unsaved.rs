// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The line above the status bar that says where the mailbox is that was kept in a new file when MailCraft last
//! closed ([`MailApp::save_on_exit`]): what is at its old name is another, or the older one, and its owner would
//! take the changes of that run for lost.

use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::MailApp;

/// The file the mailbox was kept in, and how many pieces of its content couldn't be read then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptUnsaved {
    /// (As text: whatever the file is called, the settings can be written.)
    pub path: String,
    #[serde(default)]
    pub missing: usize,
    /// How many changes to calendars and contacts wait to be read again from their server.
    #[serde(default)]
    pub waiting: usize,
}

impl MailApp {
    /// What the line says; `None` while that mailbox is open, and once it was put away.
    pub fn kept_unsaved_notice(&self) -> Option<String> {
        let kept =
            self.ui.kept_unsaved.as_ref().filter(|kept| self.session.path.as_deref().is_none_or(|open| open.to_string_lossy() != kept.path))?;
        let said = crate::i18n::fmt(
            tl!("When MailCraft last closed, your mailbox couldn't be saved in its place. It was kept as {file}."),
            &[("file", &kept.path)],
        );
        let n = kept.missing;
        let missing = (n > 0).then(|| {
            let said = tln!(
                n,
                "{n} part of a message couldn't be read from the mailbox's content folder",
                "{n} parts of messages couldn't be read from the mailbox's content folder"
            );
            format!("{}.", said.trim_end_matches('.'))
        });
        let waiting = crate::files::waits_again(kept.waiting).map(|said| format!("{}.", said.trim_end_matches('.')));
        Some([Some(said), missing, waiting].into_iter().flatten().collect::<Vec<_>>().join(" "))
    }
}

/// The line, at every start until its owner puts it away: the usual mailbox is opened again each time.
pub(crate) fn bar(app: &mut MailApp, ui: &mut Ui) {
    let Some(said) = app.kept_unsaved_notice() else { return };
    let buttons = [("keptUnsavedOpen", tl!("Open"), true), ("keptUnsavedOk", tl!("OK"), false)];
    crate::updates::bar(app, ui, "kept_unsaved", &said, &buttons, |app, pressed| {
        let path = app.ui.kept_unsaved.as_ref().map(|kept| kept.path.clone());
        let _ = match path {
            Some(path) if pressed == "keptUnsavedOpen" => app.run("file.open", json!({"path": path})),
            _ => app.run("ui.dismissKeptUnsavedNotice", json!({})),
        };
    });
}

/// `ui.dismissKeptUnsavedNotice`: puts the line away for good.
pub(crate) fn dismiss(app: &mut MailApp) -> Result<Value, String> {
    Ok(json!({"dismissed": app.ui.kept_unsaved.take().is_some()}))
}

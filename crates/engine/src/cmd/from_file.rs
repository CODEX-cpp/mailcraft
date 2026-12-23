// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The changes to events, contacts, to-dos and rules that came with a mailbox file wait until the
//! owner says they may go ([`mailcraft_model::FromFile`]): this is that word.

use serde_json::{Value, json};

use crate::{CmdResult, CommandSpec, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("sync.sendHeldChanges", "Send Changes From This Mailbox File", "Send / Receive", send_held_changes)
            .pure()
            .when(|s| if s.mailbox.held_from_file().is_empty() { Some("no change from a mailbox file waits") } else { None })
            .params(r#"{} — the owner's yes to the changes that came with a mailbox file and wait (to events, contacts, to-dos and rules; a meeting's may write to the people invited): they go at the next Send/Receive. Answers {"sent": number (how many are to go)}"#),
    ]
}

fn send_held_changes(s: &mut Session, _: &Value) -> CmdResult {
    let sent = s.mailbox.send_changes_from_file();
    // (Undoing a step from before it would hold them again, some of them gone already.)
    s.forget_history();
    s.mailbox_changed();
    Ok(json!({ "sent": sent }))
}

#[cfg(test)]
#[path = "from_file_tests.rs"]
mod tests;

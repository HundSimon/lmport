// SPDX-License-Identifier: GPL-3.0-or-later
//! Records which sheet columns and command arguments the player reads.
//!
//! Off unless a tool calls `start`, so the player pays one thread-local
//! check per access. `utaudit` compares the record with the data to find
//! columns and arguments that hold values the player never looks at.

use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    static SEEN: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
}

pub fn start() {
    SEEN.with(|s| *s.borrow_mut() = Some(BTreeSet::new()));
}

pub fn take() -> BTreeSet<String> {
    SEEN.with(|s| s.borrow_mut().take().unwrap_or_default())
}

#[inline]
pub fn note(key: impl FnOnce() -> String) {
    SEEN.with(|s| {
        if let Some(set) = s.borrow_mut().as_mut() {
            set.insert(key());
        }
    });
}

/// The name a command is filed under: labels collapse to "*", text rows to "(text)".
pub fn cmd_key(cmd: &str) -> &str {
    if cmd.starts_with('*') {
        "*"
    } else if cmd.is_empty() {
        "(text)"
    } else {
        cmd
    }
}

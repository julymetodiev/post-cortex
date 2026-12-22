// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A long task's text (owner 2026-12-03, docs/modules/board.md): changed in
//! part, each edit's old text found exactly once; and how many comments
//! came after it was last set.

use crate::domain::{Broken, Task};

use post_cortex_proto::board::TextEdit;

/// How often `part` occurs in `text`, overlapping ones too, counted up to
/// two: enough to tell none, once and more than once.
fn occurrences(text: &str, part: &str) -> usize {
    let mut times = 0;
    let mut from = 0;
    while times < 2 {
        let Some(at) = text[from..].find(part) else {
            break;
        };
        times += 1;
        let start = from + at;
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    times
}

/// `text` with `edits` applied in order, each to the text the one before
/// left.
///
/// # Errors
/// An edit whose old text is empty, is not in the text or occurs more than
/// once in it (counted from 1).
fn edited(text: &str, edits: &[TextEdit]) -> Result<String, Broken> {
    let mut text = text.to_string();
    for (at, edit) in edits.iter().enumerate() {
        let edit_no = at + 1;
        if edit.old_text.is_empty() {
            return Err(Broken::Empty("an edit's old_text"));
        }
        match occurrences(&text, &edit.old_text) {
            0 => return Err(Broken::EditNotFound { edit: edit_no }),
            1 => text = text.replacen(edit.old_text.as_str(), &edit.new_text, 1),
            _ => return Err(Broken::EditNotOnce { edit: edit_no }),
        }
    }
    Ok(text)
}

/// The new text of a task whose text is `text`, from a whole `whole` or
/// from `edits`; none when the call changes neither.
///
/// # Errors
/// Both given; an edit that does not apply ([`edited`]).
pub fn new_text(
    text: &str,
    whole: Option<String>,
    edits: &[TextEdit],
) -> Result<Option<String>, Broken> {
    match (whole, edits.is_empty()) {
        (Some(_), false) => Err(Broken::TextAndEdits),
        (Some(whole), true) => Ok(Some(whole)),
        (None, true) => Ok(None),
        (None, false) => edited(text, edits).map(Some),
    }
}

/// `task` with its text set in its version `version`, when it had
/// `comments` comments.
#[must_use]
pub fn text_set(task: Task, comments: u32, version: u64) -> Task {
    Task {
        text_comments: comments,
        text_version: version,
        ..task
    }
}

/// How many of `comments` (a task's now) came after its text was last set;
/// none while that is not known.
#[must_use]
pub fn comments_since_text(task: &Task, comments: u32) -> Option<u32> {
    (task.text_version != 0).then(|| comments.saturating_sub(task.text_comments))
}

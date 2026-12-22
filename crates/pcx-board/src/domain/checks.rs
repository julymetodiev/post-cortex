// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A task's checklist (owner 2026-12-03, docs/modules/board.md): the lines
//! left on it, each checked on its own.

use post_cortex_proto::board::{Check, Progress};

use crate::domain::{Broken, said};

/// What a call changes in a checklist, by line id: applied as
/// [`checked`] says.
#[derive(Debug, Clone, Copy, Default)]
pub struct Checking<'a> {
    /// New lines, by their text.
    pub add: &'a [String],
    /// The lines checked as done.
    pub done: &'a [String],
    /// The lines checked as not done again.
    pub undone: &'a [String],
    /// The lines removed.
    pub remove: &'a [String],
}

impl Checking<'_> {
    fn is_empty(&self) -> bool {
        self.add.is_empty()
            && self.done.is_empty()
            && self.undone.is_empty()
            && self.remove.is_empty()
    }
}

/// `checks` with lines saying `texts` added at the end, each with the next
/// id (one more than the highest numbered id).
///
/// # Errors
/// A text that says nothing.
pub fn added(mut checks: Vec<Check>, texts: &[String]) -> Result<Vec<Check>, Broken> {
    let mut next = checks
        .iter()
        .filter_map(|c| c.id.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    for text in texts {
        next += 1;
        checks.push(Check {
            id: next.to_string(),
            text: said("a line of the checklist", text)?.to_string(),
            done: false,
            checked_by: None,
            checked_in: None,
        });
    }
    Ok(checks)
}

/// `checks` changed by `change` in the task's version `version` by `by`
/// (none: not known): lines added, then done, undone and removed. A line
/// done already keeps who checked it.
///
/// # Errors
/// A change that names nothing; an empty text; an id the checklist does
/// not have; a line both done and undone.
pub fn checked(
    checks: Vec<Check>,
    change: Checking<'_>,
    by: Option<&str>,
    version: u64,
) -> Result<Vec<Check>, Broken> {
    if change.is_empty() {
        return Err(Broken::Empty("the change of the checklist"));
    }
    if let Some(both) = change.done.iter().find(|id| change.undone.contains(id)) {
        return Err(Broken::DoneAndUndone { line: both.clone() });
    }
    let mut checks = added(checks, change.add)?;
    let named = change.done.iter().chain(change.undone).chain(change.remove);
    if let Some(unknown) = named
        .into_iter()
        .find(|id| !checks.iter().any(|c| &c.id == *id))
    {
        return Err(Broken::UnknownLine {
            line: unknown.clone(),
        });
    }
    for line in &mut checks {
        if change.done.contains(&line.id) && !line.done {
            line.done = true;
            line.checked_by = by.map(String::from);
            line.checked_in = Some(version);
        } else if change.undone.contains(&line.id) {
            line.done = false;
            line.checked_by = None;
            line.checked_in = None;
        }
    }
    checks.retain(|c| !change.remove.contains(&c.id));
    Ok(checks)
}

/// The progress of `checks`: done of all; none when there are no lines.
#[must_use]
pub fn checklist(checks: &[Check]) -> Option<Progress> {
    if checks.is_empty() {
        return None;
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Some(Progress {
        done: count(checks.iter().filter(|c| c.done).count()),
        total: count(checks.len()),
    })
}

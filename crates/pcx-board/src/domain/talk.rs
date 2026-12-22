// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What is said on a task: a comment, and a decision with the run that asks
//! it; both name the task and its board.

use pcx_module_api::text::clip;
use pcx_team::Stakes;

use crate::domain::{Attachment, Broken, Comment, Decision, Risk, TITLE_CHARS, said, task_id};

/// The task a comment or a decision is on, and its board (which both name,
/// so a board's listing reads its own; cf1763e8).
#[derive(Debug, Clone, Copy)]
pub struct OnTask<'a> {
    /// The task's id.
    pub task: &'a str,
    /// Its board's id.
    pub board: &'a str,
}

/// What a new comment says and links to: its text, the comment it answers,
/// the comments of its task it corrects (by id), its files and its key.
#[derive(Debug, Clone, Default)]
pub struct Said<'a> {
    /// Its text.
    pub text: &'a str,
    /// Its key, unique on its task ([`crate::domain::key`]); none: none.
    pub key: Option<String>,
    /// The comment it answers.
    pub answers: Option<String>,
    /// The comments of its task it corrects.
    pub corrects: Vec<String>,
    /// Its files.
    pub attachments: Vec<Attachment>,
}

/// A comment on `on` saying what `what` says.
///
/// # Errors
/// An empty text.
pub fn comment(on: OnTask<'_>, what: Said<'_>) -> Result<Comment, Broken> {
    let text = said("text", what.text)?;
    let first = text.lines().next().unwrap_or(text);
    Ok(Comment {
        task: on.task.to_string(),
        answers: what.answers,
        title: clip(first, TITLE_CHARS),
        attachments: what.attachments,
        board: on.board.to_string(),
        corrects: what.corrects,
        key: what.key.unwrap_or_default(),
    })
}

/// Whether `by` may edit or delete a comment whose author is `author`
/// (none: not known): only its author does.
///
/// # Errors
/// `by` is not its author.
pub fn authored(author: Option<&str>, by: Option<&str>) -> Result<(), Broken> {
    match (author, by) {
        (Some(author), Some(by)) if author == by => Ok(()),
        (author, _) => Err(Broken::NotTheAuthor {
            author: author.unwrap_or_default().to_string(),
        }),
    }
}

/// `comment` saying `text` instead, edited by `by` whose author is
/// `author` (none: not known): its title is its new first line.
///
/// # Errors
/// `by` is not its author; an empty text.
pub fn reworded(
    comment: Comment,
    author: Option<&str>,
    by: Option<&str>,
    text: &str,
) -> Result<Comment, Broken> {
    authored(author, by)?;
    let text = said("text", text)?;
    let first = text.lines().next().unwrap_or(text);
    Ok(Comment {
        title: clip(first, TITLE_CHARS),
        ..comment
    })
}

/// Each of `names` as the id among `ids` (a task's comments) it names, a
/// short id too.
///
/// # Errors
/// A name that is no comment among them, or begins more than one.
pub fn comment_ids<'a>(
    names: &[String],
    ids: impl IntoIterator<Item = &'a str> + Clone,
) -> Result<Vec<String>, Broken> {
    names
        .iter()
        .map(|name| {
            task_id(name, ids.clone())?.ok_or_else(|| Broken::UnknownComment {
                comment: name.clone(),
            })
        })
        .collect()
}

/// The comments among `comments` (a task's, by id, oldest first) that
/// correct comment `id`.
pub fn corrected_by<'a>(
    id: &str,
    comments: impl IntoIterator<Item = (&'a str, &'a Comment)>,
) -> Vec<String> {
    comments
        .into_iter()
        .filter(|(_, c)| c.corrects.iter().any(|by| by == id))
        .map(|(by, _)| by.to_string())
        .collect()
}

/// The run a decision names (`run`; empty: none), when the module that asks
/// it, as the host names it (`module`), is the workflow module: only a
/// workflow's run asks a decision by its run.
///
/// # Errors
/// A run named by another caller.
pub fn asked_by_run(run: Option<&str>, module: Option<&str>) -> Result<Option<String>, Broken> {
    let Some(run) = run.filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if module != Some(pcx_module_api::name::WORKFLOW) {
        return Err(Broken::RunOfNoWorkflow {
            caller: module.unwrap_or_default().to_string(),
        });
    }
    Ok(Some(run.to_string()))
}

/// `decided_by`'s decision on `on`: `what`, `why`, risking `risk`, asked
/// by `run` ([`asked_by_run`]); one that risks nothing needs no approval.
///
/// # Errors
/// An empty what or why; no risk named.
pub fn decide(
    on: OnTask<'_>,
    what: &str,
    why: &str,
    decided_by: &str,
    risk: Risk,
    stakes: Stakes,
    run: Option<String>,
) -> Result<Decision, Broken> {
    if risk == Risk::Unspecified {
        return Err(Broken::Empty("risk"));
    }
    Ok(Decision {
        task: on.task.to_string(),
        what: said("what", what)?.to_string(),
        why: said("why", why)?.to_string(),
        decided_by: said("the decider", decided_by)?.to_string(),
        risk: risk.into(),
        approved_by: None,
        stakes: Some(stakes),
        held_because: None,
        approval_note: None,
        withdrawn: None,
        declined_by: None,
        decline_note: None,
        amended: None,
        run,
        board: on.board.to_string(),
    })
}

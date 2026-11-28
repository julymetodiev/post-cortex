// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What is said on a task: a comment, and a decision with the run that asks
//! it; both name the task and its board.

use pcx_module_api::text::clip;
use pcx_team::Stakes;

use crate::domain::{Attachment, Broken, Comment, Decision, Risk, TITLE_CHARS, said};

/// The task a comment or a decision is on, and its board (which both name,
/// so a board's listing reads its own; cf1763e8).
#[derive(Debug, Clone, Copy)]
pub struct OnTask<'a> {
    /// The task's id.
    pub task: &'a str,
    /// Its board's id.
    pub board: &'a str,
}

/// A comment on `on` saying `text` with `attachments`, answering
/// `answers`.
///
/// # Errors
/// An empty text.
pub fn comment(
    on: OnTask<'_>,
    text: &str,
    answers: Option<String>,
    attachments: Vec<Attachment>,
) -> Result<Comment, Broken> {
    let text = said("text", text)?;
    let first = text.lines().next().unwrap_or(text);
    Ok(Comment {
        task: on.task.to_string(),
        answers,
        title: clip(first, TITLE_CHARS),
        attachments,
        board: on.board.to_string(),
    })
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

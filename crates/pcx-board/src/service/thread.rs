// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A task's thread and its comments (docs/modules/board.md, a long task):
//! each comment as its head unless asked whole, with the comments that
//! correct it, and when the task's text was last set; a comment added once
//! by its key, edited or deleted by its author.

use std::collections::HashMap;

use pcx_documents::{Item, Typed};
use pcx_module_api::{ModuleError, ModuleErrorKind};
use prost_types::Timestamp;

use crate::domain::{self, Comment, Decision, Kind, Said, Task};
use crate::service::{Placed, Related, Service, Talk, broken, placed, related};

/// Which comments of a thread are answered whole; the others are their
/// heads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whole {
    /// These, by id or short id (none: only heads).
    Named(Vec<String>),
    /// Every one.
    All,
}

/// A comment of a thread: whole, or its head (its text left out).
#[derive(Debug, Clone, PartialEq)]
pub struct Remark {
    /// The comment; its text is empty when it is a head.
    pub comment: Item<Comment>,
    /// The characters of its text.
    pub size: u32,
    /// Whether it is whole.
    pub whole: bool,
    /// The comments of its task that correct it, the oldest first.
    pub corrected_by: Vec<String>,
}

/// A comment added, or the comment of its key.
#[derive(Debug, Clone, PartialEq)]
pub struct Commented {
    /// The comment.
    pub comment: Remark,
    /// Whether its task had it already (its key's).
    pub existing: bool,
}

/// A comment deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    /// Its id.
    pub id: String,
    /// Its task's id.
    pub task: String,
}

/// A task with its discussion: what a task's detail shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    /// The task.
    pub task: Placed,
    /// Its comments, the oldest first.
    pub comments: Vec<Remark>,
    /// Its decisions, the oldest first.
    pub decisions: Vec<Item<Decision>>,
    /// The tasks related to it.
    pub related: Related,
    /// Why its branch's commits could not be read now; none: the task's
    /// links hold the branch's commits now, or it has no branch.
    pub commits_unread: Option<String>,
    /// When its text was last set; none: not known yet.
    pub text_set_at: Option<Timestamp>,
}

/// `comments` (a task's, the oldest first) as a thread answers them: those
/// `whole` names whole, the others their heads.
///
/// # Errors
/// A name that is no comment of them.
fn remarks(comments: Vec<Item<Comment>>, whole: &Whole) -> Result<Vec<Remark>, ModuleError> {
    let named = match whole {
        Whole::All => None,
        Whole::Named(names) => Some(
            domain::comment_ids(names, comments.iter().map(|c| c.document.id.as_str()))
                .map_err(broken)?,
        ),
    };
    let corrected: Vec<Vec<String>> = comments
        .iter()
        .map(|c| {
            let all = comments.iter().map(|o| (o.document.id.as_str(), &o.data));
            domain::corrected_by(&c.document.id, all)
        })
        .collect();
    Ok(comments
        .into_iter()
        .zip(corrected)
        .map(|(comment, corrected_by)| {
            let id = comment.document.id.as_str();
            let whole = named.as_ref().is_none_or(|n| n.iter().any(|w| w == id));
            remark(comment, whole, corrected_by)
        })
        .collect())
}

/// `comment` as a thread answers it: `whole`, or its head (its text left
/// out), corrected by `corrected_by`.
fn remark(mut comment: Item<Comment>, whole: bool, corrected_by: Vec<String>) -> Remark {
    // A count as the wire carries it, saturating (no text is longer).
    let size = u32::try_from(comment.document.text.chars().count()).unwrap_or(u32::MAX);
    if !whole {
        comment.document.text.clear();
    }
    Remark {
        comment,
        size,
        whole,
        corrected_by,
    }
}

impl Service<'_> {
    /// Task `id` with its standing, comments (those `whole` names whole,
    /// the others their heads), decisions, the tasks related to it, when
    /// its text was last set, and its branch's commits read now
    /// (docs/modules/board.md, git): when they cannot be, the ones kept
    /// when it was linked, and why.
    ///
    /// # Errors
    /// No such task; a comment named that is not the task's
    /// (`NotFound`); memory failed.
    pub async fn thread(&self, id: &str, whole: &Whole) -> Result<Thread, ModuleError> {
        let mut task = self.task(id).await?;
        let id = task.document.id.clone();
        let id = id.as_str();
        let board = self.board(&task.data.board).await?;
        let branch = task.data.links.as_ref().and_then(|l| l.branch.clone());
        let commits_unread = match (board.data.repo.as_deref(), branch) {
            (Some(repo), Some(branch)) => match self.commits.branch_commits(repo, &branch).await {
                Ok(commits) => {
                    task.data.links.get_or_insert_default().commits = commits;
                    None
                }
                Err(e) => Some(e.message),
            },
            _ => None,
        };
        let (tasks, mut comments, decisions, text_set_at) = tokio::try_join!(
            self.board_tasks(&board.document.id),
            self.comments_of(id),
            self.board_decisions(&board.document.id),
            self.text_set_at(&task)
        )?;
        // A count as the wire carries it, saturating (a task never has more).
        let own = u32::try_from(comments.len()).unwrap_or(u32::MAX);
        let mut talk = Talk {
            counts: HashMap::from([(id.to_string(), own)]),
            decisions,
        };
        let task = placed(&board.data, task, &tasks, &talk);
        // The related tasks' comments are counted, only theirs.
        let named: Vec<String> = related(&board.data, &task, &tasks, &talk)
            .all()
            .map(|p| p.task.document.id.clone())
            .collect();
        talk.counts.extend(
            self.counts(tasks.iter().filter(|t| named.contains(&t.document.id)))
                .await?,
        );
        let related = related(&board.data, &task, &tasks, &talk);
        // Newest first: the task's, oldest first.
        let mut decisions: Vec<Item<Decision>> = talk
            .decisions
            .into_iter()
            .filter(|d| d.data.task == id)
            .collect();
        comments.reverse();
        decisions.reverse();
        Ok(Thread {
            task,
            comments: remarks(comments, whole)?,
            decisions,
            related,
            commits_unread,
            text_set_at,
        })
    }

    /// When `task`'s text was last set: when its version that set it was
    /// written; none while that version is not known.
    async fn text_set_at(&self, task: &Item<Task>) -> Result<Option<Timestamp>, ModuleError> {
        match task.data.text_version {
            0 => Ok(None),
            v if v == task.document.version => Ok(task.document.updated_at),
            v => Ok(Typed::new(self.docs, Kind::Task.document())
                .find_version::<Task>(&task.document.id, v)
                .await?
                .and_then(|set| set.document.updated_at)),
        }
    }

    /// A comment on task `id` saying what `said` says with its files,
    /// answering the comment it names and correcting comments of the same
    /// task (ids or short ids); with a key the task has a comment of
    /// already, that comment unchanged.
    ///
    /// # Errors
    /// No such task or comment answered; a comment corrected that is not
    /// the task's (`NotFound`); an empty text; a key too long; an image
    /// memory does not have.
    pub async fn comment(&self, id: &str, said: Said<'_>) -> Result<Commented, ModuleError> {
        let task = self.task(id).await?;
        let id = task.document.id.as_str();
        let key = domain::key(said.key.as_deref()).map_err(broken)?;
        if let Some(key) = &key {
            let of = Comment {
                task: id.to_string(),
                key: key.clone(),
                ..Comment::default()
            };
            let known: Vec<Item<Comment>> = self
                .all(Kind::Comment, Some((&of, &["task", "key"])))
                .await?;
            if let Some(known) = known.into_iter().next() {
                let corrected_by = self.corrections(&known).await?;
                return Ok(Commented {
                    comment: remark(known, true, corrected_by),
                    existing: true,
                });
            }
        }
        if let Some(answered) = &said.answers {
            self.get::<Comment>(Kind::Comment, answered).await?;
        }
        let corrects = if said.corrects.is_empty() {
            Vec::new()
        } else {
            let comments = self.comments_of(id).await?;
            domain::comment_ids(
                &said.corrects,
                comments.iter().map(|c| c.document.id.as_str()),
            )
            .map_err(broken)?
        };
        let on = domain::OnTask {
            task: id,
            board: &task.data.board,
        };
        let text = said.text;
        let comment = domain::comment(
            on,
            Said {
                corrects,
                key,
                ..said
            },
        )
        .map_err(broken)?;
        let written = self.create(Kind::Comment, &comment, text.trim()).await?;
        // A new comment is whole, and no comment corrects it yet.
        Ok(Commented {
            comment: remark(written, true, Vec::new()),
            existing: false,
        })
    }

    /// Comment `id` saying `text` instead, from `version`: only its author
    /// edits it, and its earlier versions stay in memory's history.
    ///
    /// # Errors
    /// No such comment; the caller is not its author (`Denied`); an empty
    /// text; it changed since that version (`Conflict`).
    pub async fn update_comment(
        &self,
        id: &str,
        version: u64,
        text: &str,
    ) -> Result<Remark, ModuleError> {
        let current = self.get::<Comment>(Kind::Comment, id).await?;
        let reworded = domain::reworded(
            current.data,
            current.document.author.as_deref(),
            self.author,
            text,
        )
        .map_err(broken)?;
        let written = self
            .change(
                Kind::Comment,
                &current.document.id,
                version,
                &reworded,
                text.trim(),
            )
            .await?;
        let corrected_by = self.corrections(&written).await?;
        Ok(remark(written, true, corrected_by))
    }

    /// Delete comment `id`, read at `version`, with its history: only its
    /// author deletes it.
    ///
    /// # Errors
    /// No such comment; the caller is not its author (`Denied`); it changed
    /// since that version (`Conflict`).
    pub async fn delete_comment(&self, id: &str, version: u64) -> Result<Deleted, ModuleError> {
        let current = self.get::<Comment>(Kind::Comment, id).await?;
        domain::authored(current.document.author.as_deref(), self.author).map_err(broken)?;
        if current.document.version != version {
            return Err(ModuleError::new(
                ModuleErrorKind::Conflict,
                format!(
                    "comment {id} changed since version {version}; read version {} and decide again",
                    current.document.version
                ),
            ));
        }
        Typed::new(self.docs, Kind::Comment.document())
            .delete(&current.document.id)
            .await?;
        Ok(Deleted {
            id: current.document.id,
            task: current.data.task,
        })
    }

    /// The comments of `comment`'s task that correct it.
    async fn corrections(&self, comment: &Item<Comment>) -> Result<Vec<String>, ModuleError> {
        let comments = self.comments_of(&comment.data.task).await?;
        Ok(domain::corrected_by(
            &comment.document.id,
            comments.iter().map(|c| (c.document.id.as_str(), &c.data)),
        ))
    }
}

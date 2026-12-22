// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board service: the board's operations over its ports, the domain's
//! rules applied to what they read and write (ARCHITECTURE section 8).
//! Between the handlers and the ports.

use std::collections::HashMap;

use pcx_documents::{Documents, Item, Typed};
use pcx_module_api::{ModuleError, ModuleErrorKind, PersonRole};
use pcx_team::Act;
use prost::{Message, Name};

use crate::domain::{self, Board, Comment, Decision, Kind, Task};
use crate::ports::{Commits, Events, Records};
use crate::team::TeamRules;

/// A task added, or the task of its key.
#[derive(Debug, Clone, PartialEq)]
pub struct Added {
    /// The task.
    pub task: Placed,
    /// Whether the board had it already (its key's).
    pub existing: bool,
}

/// A board's tasks and its plans.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    /// The tasks.
    pub tasks: Vec<Placed>,
    /// Its plans, in the tasks' order.
    pub plans: Vec<Placed>,
}

/// A decision or comment of task `task`, to find them by.
fn of_task<T: Default>(task: &str, with: impl FnOnce(&mut T, String)) -> T {
    let mut example = T::default();
    with(&mut example, task.to_string());
    example
}

/// The board's operations in one workspace, as `author` (the caller the
/// host names; none: an unnamed caller) whose person has `role` in the
/// organisation (none: not known).
pub struct Service<'a> {
    docs: &'a dyn Documents,
    records: &'a dyn Records,
    commits: &'a dyn Commits,
    events: &'a dyn Events,
    author: Option<&'a str>,
    role: Option<PersonRole>,
    module: Option<&'a str>,
}

impl<'a> Service<'a> {
    /// The board over its ports.
    pub fn new(
        docs: &'a dyn Documents,
        records: &'a dyn Records,
        commits: &'a dyn Commits,
        events: &'a dyn Events,
        author: Option<&'a str>,
        role: Option<PersonRole>,
    ) -> Self {
        Self {
            docs,
            records,
            commits,
            events,
            author,
            role,
            module: None,
        }
    }

    /// This board called from module `module`, as the host names it (a
    /// module asks decisions in its own name).
    #[must_use]
    pub fn called_from(mut self, module: Option<&'a str>) -> Self {
        self.module = module;
        self
    }

    /// The tasks of `board` in its columns' order, each column by rank
    /// (in `column` when one is named; only those whose key starts with
    /// `key_prefix` when one is), and its plans in the same order.
    ///
    /// # Errors
    /// No such board; a column it does not have; memory failed.
    pub async fn tasks(
        &self,
        board: &str,
        column: Option<&str>,
        key_prefix: Option<&str>,
    ) -> Result<Listing, ModuleError> {
        let owner = self.board(board).await?;
        let only = column
            .map(|c| domain::column(&owner.data, Some(c)))
            .transpose()
            .map_err(broken)?;
        let tasks = self.board_tasks(&owner.document.id).await?;
        let listed = |t: &Item<Task>| {
            key_prefix.is_none_or(|p| t.data.key.starts_with(p))
                && only.as_ref().is_none_or(|c| &t.data.column == c)
        };
        let answered = tasks.iter().filter(|t| listed(t));
        let talk = match key_prefix {
            None => self.board_talk(&owner.document.id, answered).await?,
            // A key prefix names a few tasks: only their decisions are read,
            // not the board's.
            Some(_) => self.tasks_talk(answered).await?,
        };
        let every: Vec<Placed> = in_order(&owner.data, &tasks)
            .into_iter()
            .map(|t| placed(&owner.data, t.clone(), &tasks, &talk))
            .collect();
        let plans = every
            .iter()
            .filter(|p| p.standing.progress.is_some())
            .cloned()
            .collect();
        let tasks = every.into_iter().filter(|p| listed(&p.task)).collect();
        Ok(Listing { tasks, plans })
    }

    async fn authorize(&self, act: Act) -> Result<(), ModuleError> {
        TeamRules::new(self.docs)
            .authorize(self.author, self.role, self.module, act)
            .await
    }

    fn author(&self) -> Result<&'a str, ModuleError> {
        self.author.filter(|a| !a.trim().is_empty()).ok_or_else(|| {
            ModuleError::new(
                ModuleErrorKind::FailedPrecondition,
                "a decision names who makes it: the call names no author",
            )
        })
    }

    async fn board(&self, id: &str) -> Result<Item<Board>, ModuleError> {
        self.get(Kind::Board, id).await
    }

    /// Task `id`, or the task of the workspace whose id it begins (a short
    /// id, as the app shows it).
    ///
    /// # Errors
    /// No such task; a short id of more than one; memory failed.
    async fn task(&self, id: &str) -> Result<Item<Task>, ModuleError> {
        let typed = Typed::new(self.docs, Kind::Task.document());
        match typed.find(id).await {
            Ok(Some(task)) => return Ok(task),
            // Memory refuses a name that is not a whole id: a short id.
            Ok(None) => {}
            Err(e) if e.kind == ModuleErrorKind::InvalidArgument => {}
            Err(e) => return Err(e),
        }
        if id.chars().count() >= domain::SHORT_ID {
            let every: Vec<Item<Task>> = typed.all(None).await?;
            let named = domain::task_id(id, every.iter().map(|t| t.document.id.as_str()))
                .map_err(broken)?;
            if let Some(task) = named.and_then(|n| every.into_iter().find(|t| t.document.id == n)) {
                return Ok(task);
            }
        }
        Err(typed.not_found(id))
    }

    /// Every task of board `id`.
    async fn board_tasks(&self, id: &str) -> Result<Vec<Item<Task>>, ModuleError> {
        let of = Task {
            board: id.to_string(),
            ..Task::default()
        };
        self.all(Kind::Task, Some((&of, &["board"]))).await
    }

    /// How many comments task `id` has, and its decisions.
    async fn talk(&self, id: &str) -> Result<Talk, ModuleError> {
        let (comments, decisions) = tokio::try_join!(self.count(id), self.decisions_of(id))?;
        Ok(Talk {
            counts: HashMap::from([(id.to_string(), comments)]),
            decisions,
        })
    }

    /// How many comments task `id` has, as memory counts them: none read.
    async fn count(&self, id: &str) -> Result<u32, ModuleError> {
        let of: Comment = of_task(id, |c: &mut Comment, task| c.task = task);
        let counted = Typed::new(self.docs, Kind::Comment.document())
            .count((&of, &["task"]))
            .await?;
        // A count as the wire carries it, saturating (a task never has more).
        Ok(u32::try_from(counted).unwrap_or(u32::MAX))
    }

    /// How many comments each of `tasks` has, counted at once.
    async fn counts<'t>(
        &self,
        tasks: impl Iterator<Item = &'t Item<Task>>,
    ) -> Result<HashMap<String, u32>, ModuleError> {
        let ids: Vec<&str> = tasks.map(|t| t.document.id.as_str()).collect();
        let counted = futures::future::try_join_all(ids.iter().map(|id| self.count(id))).await?;
        Ok(ids.into_iter().map(str::to_string).zip(counted).collect())
    }

    /// The comments of task `id`, the newest first.
    async fn comments_of(&self, id: &str) -> Result<Vec<Item<Comment>>, ModuleError> {
        let of: Comment = of_task(id, |c: &mut Comment, task| c.task = task);
        self.all(Kind::Comment, Some((&of, &["task"]))).await
    }

    /// How many comments each of `tasks` (of board `board`) has, counted, not
    /// read (owner 2026-12-21: a listing read every comment of its board to
    /// count them), and the decisions of the board's tasks: read by the board
    /// they name, not the workspace's (cf1763e8).
    async fn board_talk<'t>(
        &self,
        board: &str,
        tasks: impl Iterator<Item = &'t Item<Task>>,
    ) -> Result<Talk, ModuleError> {
        let (counts, decisions) =
            tokio::try_join!(self.counts(tasks), self.board_decisions(board))?;
        Ok(Talk { counts, decisions })
    }

    /// The decisions of the tasks of board `board`, newest first: read by the
    /// board they name.
    async fn board_decisions(&self, board: &str) -> Result<Vec<Item<Decision>>, ModuleError> {
        let of = Decision {
            board: board.to_string(),
            ..Decision::default()
        };
        self.all(Kind::Decision, Some((&of, &["board"]))).await
    }

    /// How many comments each of `tasks` has, and their decisions, each
    /// task's read by the task it names, at once.
    async fn tasks_talk<'t>(
        &self,
        tasks: impl Iterator<Item = &'t Item<Task>>,
    ) -> Result<Talk, ModuleError> {
        let each = futures::future::try_join_all(tasks.map(|t| self.talk(&t.document.id))).await?;
        Ok(each.into_iter().fold(Talk::default(), |mut all, talk| {
            all.counts.extend(talk.counts);
            all.decisions.extend(talk.decisions);
            all
        }))
    }

    /// The decisions of task `id`, the newest first.
    async fn decisions_of(&self, id: &str) -> Result<Vec<Item<Decision>>, ModuleError> {
        let of: Decision = of_task(id, |d: &mut Decision, task| d.task = task);
        self.all(Kind::Decision, Some((&of, &["task"]))).await
    }

    async fn get<T: Message + Name + Default>(
        &self,
        kind: Kind,
        id: &str,
    ) -> Result<Item<T>, ModuleError> {
        Typed::new(self.docs, kind.document()).get(id).await
    }

    async fn all<T: Message + Name + Default>(
        &self,
        kind: Kind,
        matching: Option<(&T, &[&str])>,
    ) -> Result<Vec<Item<T>>, ModuleError> {
        Typed::new(self.docs, kind.document()).all(matching).await
    }

    async fn create<T: Message + Name + Default>(
        &self,
        kind: Kind,
        value: &T,
        text: &str,
    ) -> Result<Item<T>, ModuleError> {
        Typed::new(self.docs, kind.document())
            .create(value, text)
            .await
    }

    async fn change<T: Message + Name + Default>(
        &self,
        kind: Kind,
        id: &str,
        version: u64,
        value: &T,
        text: &str,
    ) -> Result<Item<T>, ModuleError> {
        Typed::new(self.docs, kind.document())
            .change(id, version, value, text)
            .await
    }
}

mod boards;
mod decisions;
mod fill;
mod moves;
mod placed;
mod rules;
mod tasks;
mod thread;

pub use decisions::Entry;
pub use placed::{Placed, Related};
pub use thread::{Remark, Thread, Whole};

use placed::{Talk, by_id, in_order, named, placed, related, with, written};
use rules::{all_on_board, broken, on_board};

#[cfg(test)]
mod tests;

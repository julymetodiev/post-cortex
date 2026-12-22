// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Adding and changing a task (ARCHITECTURE section 8): its fields, its
//! text whole or in part, and its checklist (docs/modules/board.md, a long
//! task). A task keeps how many comments it had when its text was set.

use pcx_module_api::{ModuleError, ModuleErrorKind};
use pcx_team::Act;
use post_cortex_proto::board::{AddTaskRequest, CheckTaskRequest, UpdateTaskRequest};

use crate::domain::{self, Broken, Checking, Kind, Task};
use crate::ports::BoardEvent;
use crate::service::{
    Added, Placed, Service, Talk, all_on_board, broken, by_id, named, on_board, placed, with,
    written,
};

/// How many comments task `id` has in `talk`, as a task keeps their count.
fn count(talk: &Talk, id: &str) -> u32 {
    talk.counts.get(id).copied().unwrap_or_default()
}

impl Service<'_> {
    /// A new task on `board`, at the end of its column, in its plan,
    /// waiting on the tasks named, with its checklist; with a key the board
    /// has a task of already, that task unchanged.
    ///
    /// # Errors
    /// No such board; a column it does not have; an empty title or line; a
    /// key too long; a plan or a dependency the board's rules refuse; an
    /// image memory does not have.
    pub async fn add_task(&self, task: AddTaskRequest) -> Result<Added, ModuleError> {
        let owner = self.board(&task.board).await?;
        let key = domain::key(task.key.as_deref()).map_err(broken)?;
        if let Some(key) = &key {
            let tasks = self.board_tasks(&owner.document.id).await?;
            if let Some(known) = tasks.iter().find(|t| &t.data.key == key) {
                let talk = self.talk(&known.document.id).await?;
                return Ok(Added {
                    task: written(placed(&owner.data, known.clone(), &tasks, &talk)),
                    existing: true,
                });
            }
        }
        let title = task.title.trim();
        if title.is_empty() {
            return Err(broken(Broken::Empty("title")));
        }
        let column = domain::column(&owner.data, task.column.as_deref()).map_err(broken)?;
        if domain::closes(&owner.data, &column) {
            self.authorize(Act::Close).await?;
        }
        let checks = domain::added(Vec::new(), &task.checks).map_err(broken)?;
        let tasks = self.board_tasks(&owner.document.id).await?;
        let board_tasks = by_id(&tasks);
        let parent = task
            .parent
            .and_then(named)
            .map(|p| on_board(&p, &board_tasks))
            .transpose()?;
        if let Some(parent) = &parent {
            domain::plan(None, parent, &board_tasks).map_err(broken)?;
        }
        let depends_on = all_on_board(&task.depends_on, &board_tasks)?;
        let depends_on = domain::dependencies(None, &depends_on, &board_tasks).map_err(broken)?;
        let rank = domain::place(&column, None, None, &board_tasks).map_err(broken)?;
        let data = Task {
            title: title.to_string(),
            board: owner.document.id,
            column,
            assignee: task.assignee,
            labels: task.labels,
            priority: task.priority,
            links: Some(domain::Links::default()),
            parent,
            depends_on,
            rank,
            attachments: task.attachments,
            key: key.unwrap_or_default(),
            checks,
            ..Task::default()
        };
        // A document's first version is 1 (docs/host.md); a new task has no
        // comments yet.
        let data = domain::text_set(data, 0, 1);
        let added = self.create(Kind::Task, &data, &task.text).await?;
        self.events
            .emitted(BoardEvent::TaskCreated {
                task: added.document.id.clone(),
                board: added.data.board.clone(),
                title: added.data.title.clone(),
                column: added.data.column.clone(),
            })
            .await;
        let tasks = with(tasks, &added);
        Ok(Added {
            task: written(placed(&owner.data, added, &tasks, &Talk::default())),
            existing: false,
        })
    }

    /// Change the task `edit` names from the version the caller read: a
    /// held task too (its text is how its decision is discussed). Its text
    /// is given whole or by edits of parts of it; a text that changes is
    /// kept with the count of the task's comments. A branch links its
    /// commits.
    ///
    /// # Errors
    /// No such task; it changed since that version (`Conflict`); a whole
    /// text with edits, or an edit that does not apply; a branch on a board
    /// that names no repository; a plan or a dependency the board's rules
    /// refuse; an image memory does not have.
    pub async fn update_task(&self, edit: UpdateTaskRequest) -> Result<Placed, ModuleError> {
        let current = self.task(&edit.task).await?;
        let (id, version) = (current.document.id.clone(), edit.version);
        let id = id.as_str();
        let text = domain::new_text(&current.document.text, edit.text, &edit.edits)
            .map_err(broken)?
            .filter(|t| t != &current.document.text);
        let board = self.board(&current.data.board).await?;
        let (tasks, talk) = tokio::try_join!(self.board_tasks(&board.document.id), self.talk(id))?;
        let board_tasks = by_id(&tasks);
        let mut task = current.data;
        if let Some(title) = edit.title {
            if title.trim().is_empty() {
                return Err(broken(Broken::Empty("title")));
            }
            task.title = title.trim().to_string();
        }
        if let Some(assignee) = edit.assignee {
            task.assignee = named(assignee);
        }
        if let Some(labels) = edit.labels {
            task.labels = labels.labels;
        }
        if let Some(priority) = edit.priority {
            task.priority = Some(priority);
        }
        if let Some(parent) = edit.parent {
            task.parent = named(parent)
                .map(|p| on_board(&p, &board_tasks))
                .transpose()?;
            if let Some(parent) = &task.parent {
                domain::plan(Some(id), parent, &board_tasks).map_err(broken)?;
            }
        }
        if let Some(depends_on) = edit.depends_on {
            let depends_on = all_on_board(&depends_on.tasks, &board_tasks)?;
            task.depends_on =
                domain::dependencies(Some(id), &depends_on, &board_tasks).map_err(broken)?;
        }
        if let Some(attachments) = edit.attachments {
            task.attachments = attachments.attachments;
        }
        let mut links = task.links.take().unwrap_or_default();
        if let Some(pull_request) = edit.pull_request {
            links.pull_request = Some(pull_request);
        }
        if let Some(branch) = edit.branch {
            let repo = board.data.repo.as_deref().ok_or_else(|| {
                ModuleError::new(
                    ModuleErrorKind::FailedPrecondition,
                    format!(
                        "board {} names no repository for its branches",
                        board.data.name
                    ),
                )
            })?;
            links.commits = self.commits.branch_commits(repo, &branch).await?;
            links.branch = Some(branch);
        }
        task.links = Some(links);
        // The version this change writes is one more than the one read
        // (docs/host.md); a conflict writes nothing.
        let (task, text) = match text {
            Some(text) => (domain::text_set(task, count(&talk, id), version + 1), text),
            None => (task, current.document.text),
        };
        let changed = self.change(Kind::Task, id, version, &task, &text).await?;
        let tasks = with(tasks, &changed);
        let answer = placed(&board.data, changed, &tasks, &talk);
        Ok(written(Placed {
            // A change by edits applies them all, or the call was refused.
            edits_applied: u32::try_from(edit.edits.len()).unwrap_or(u32::MAX),
            ..answer
        }))
    }

    /// Change the checklist of the task `change` names from the version
    /// the caller read: lines added, done (checked by the caller), undone
    /// and removed, in one new version. A held task's lines too.
    ///
    /// # Errors
    /// No such task; it changed since that version (`Conflict`); a change
    /// that names nothing, an empty line, an id the checklist does not
    /// have, a line both done and undone.
    pub async fn check_task(&self, change: CheckTaskRequest) -> Result<Placed, ModuleError> {
        let current = self.task(&change.task).await?;
        let id = current.document.id.clone();
        let id = id.as_str();
        let checking = Checking {
            add: &change.add,
            done: &change.done,
            undone: &change.undone,
            remove: &change.remove,
        };
        let mut task = current.data;
        task.checks = domain::checked(
            std::mem::take(&mut task.checks),
            checking,
            self.author,
            change.version + 1,
        )
        .map_err(broken)?;
        let board = self.board(&task.board).await?;
        let changed = self
            .change(
                Kind::Task,
                id,
                change.version,
                &task,
                &current.document.text,
            )
            .await?;
        let (tasks, talk) = tokio::try_join!(self.board_tasks(&board.document.id), self.talk(id))?;
        Ok(written(placed(&board.data, changed, &tasks, &talk)))
    }
}

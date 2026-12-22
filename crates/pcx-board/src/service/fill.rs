// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board each comment and decision names (cf1763e8): a board's listing
//! reads them by it. One written before it was kept gets its task's board
//! once, when the module starts; so does a task's text the version and
//! comment count it was set at (docs/modules/board.md, a long task).

use std::collections::HashMap;

use pcx_documents::{Item, Typed};
use pcx_module_api::{ModuleError, ModuleErrorKind};
use post_cortex_proto::pb::Document;
use prost::{Message, Name};

use crate::domain::{self, Comment, Decision, Kind, Task};
use crate::service::Service;

/// A document of a task that names the task's board.
trait OnBoard: Message + Name + Default {
    /// Its task's id.
    fn task(&self) -> &str;
    /// The board it names; empty: none yet.
    fn board(&self) -> &str;
    /// It, naming `board`.
    fn on(self, board: &str) -> Self;
}

impl OnBoard for Comment {
    fn task(&self) -> &str {
        &self.task
    }
    fn board(&self) -> &str {
        &self.board
    }
    fn on(self, board: &str) -> Self {
        Self {
            board: board.to_string(),
            ..self
        }
    }
}

impl OnBoard for Decision {
    fn task(&self) -> &str {
        &self.task
    }
    fn board(&self) -> &str {
        &self.board
    }
    fn on(self, board: &str) -> Self {
        Self {
            board: board.to_string(),
            ..self
        }
    }
}

impl Service<'_> {
    /// Every comment and decision of the workspace that names no board, with
    /// its task's board written in. One whose task is gone is left as it is;
    /// one changed meanwhile is filled at the next start. Answers how many it
    /// filled.
    ///
    /// # Errors
    /// Memory failed.
    pub async fn fill_boards(&self) -> Result<usize, ModuleError> {
        let tasks: Vec<Item<Task>> = self.all(Kind::Task, None).await?;
        let board_of: HashMap<&str, &str> = tasks
            .iter()
            .map(|t| (t.document.id.as_str(), t.data.board.as_str()))
            .collect();
        let comments = self.fill_kind::<Comment>(Kind::Comment, &board_of).await?;
        let decisions = self
            .fill_kind::<Decision>(Kind::Decision, &board_of)
            .await?;
        Ok(comments + decisions)
    }

    /// Every task of the workspace whose text is not known to be set yet
    /// (written before `text_version` was kept, docs/modules/board.md), with
    /// its earliest version that has its text now and how many of its
    /// comments were written before that version written in. One changed
    /// meanwhile is filled at the next start. Answers how many it filled.
    ///
    /// # Errors
    /// Memory failed.
    pub async fn fill_texts(&self) -> Result<usize, ModuleError> {
        let (tasks, comments) = tokio::try_join!(
            self.all::<Task>(Kind::Task, None),
            self.all::<Comment>(Kind::Comment, None)
        )?;
        let typed = Typed::new(self.docs, Kind::Task.document());
        let mut filled = 0;
        for task in tasks.into_iter().filter(|t| t.data.text_version == 0) {
            let mut set = task.document.clone();
            while set.version > 1 {
                match typed
                    .find_version::<Task>(&task.document.id, set.version - 1)
                    .await?
                {
                    Some(earlier) if earlier.document.text == task.document.text => {
                        set = earlier.document;
                    }
                    _ => break,
                }
            }
            let at = set.updated_at.map(|t| (t.seconds, t.nanos));
            let before = comments
                .iter()
                .filter(|c| c.data.task == task.document.id)
                .filter(|c| c.document.updated_at.map(|t| (t.seconds, t.nanos)) < at)
                .count();
            // A count as the wire carries it, saturating (a task never has more).
            let before = u32::try_from(before).unwrap_or(u32::MAX);
            let data = domain::text_set(task.data, before, set.version);
            filled += self.fill(Kind::Task, &task.document, &data).await?;
        }
        Ok(filled)
    }

    /// Every task, comment and decision whose latest version a fill wrote as
    /// the board (`module`, its id; before 0.7.24 a fill wrote as itself)
    /// written again as the author of its version before, its data and text
    /// unchanged: who wrote it is shown again, and edits and deletes it. One
    /// changed meanwhile is given back at the next start. Answers how many.
    ///
    /// # Errors
    /// Memory failed.
    pub async fn fill_authors(&self, module: &str) -> Result<usize, ModuleError> {
        let tasks = self.give_back::<Task>(Kind::Task, module).await?;
        let comments = self.give_back::<Comment>(Kind::Comment, module).await?;
        let decisions = self.give_back::<Decision>(Kind::Decision, module).await?;
        Ok(tasks + comments + decisions)
    }

    async fn give_back<T: Message + Name + Default>(
        &self,
        kind: Kind,
        module: &str,
    ) -> Result<usize, ModuleError> {
        let typed = Typed::new(self.docs, kind.document());
        let mut given = 0;
        for item in self.all::<T>(kind, None).await? {
            let latest = &item.document;
            if latest.author.as_deref() != Some(module) || latest.version < 2 {
                continue;
            }
            let Some(before) = typed
                .find_version::<T>(&latest.id, latest.version - 1)
                .await?
            else {
                continue;
            };
            let Some(author) = before.document.author.as_deref().filter(|a| *a != module) else {
                continue;
            };
            match typed
                .change_as(
                    &latest.id,
                    latest.version,
                    &item.data,
                    &latest.text,
                    Some(author),
                )
                .await
            {
                Ok(_) => given += 1,
                Err(e) if e.kind == ModuleErrorKind::Conflict => {}
                Err(e) => return Err(e),
            }
        }
        Ok(given)
    }

    async fn fill_kind<T: OnBoard>(
        &self,
        kind: Kind,
        board_of: &HashMap<&str, &str>,
    ) -> Result<usize, ModuleError> {
        let mut filled = 0;
        for item in self.all::<T>(kind, None).await? {
            if !item.data.board().is_empty() {
                continue;
            }
            let Some(board) = board_of.get(item.data.task()).copied() else {
                continue;
            };
            let named = item.data.on(board);
            filled += self.fill(kind, &item.document, &named).await?;
        }
        Ok(filled)
    }

    /// `document` written as `value`: 1, or 0 when it changed meanwhile.
    async fn fill<T: Message + Name + Default>(
        &self,
        kind: Kind,
        document: &Document,
        value: &T,
    ) -> Result<usize, ModuleError> {
        // Written as who wrote it: the fill is the board's, not a change of
        // what they said (owner 2026-12-21: a fill wrote `board` as the author
        // of every comment it filled).
        match Typed::new(self.docs, kind.document())
            .change_as(
                &document.id,
                document.version,
                value,
                &document.text,
                document.author.as_deref(),
            )
            .await
        {
            Ok(_) => Ok(1),
            Err(e) if e.kind == ModuleErrorKind::Conflict => Ok(0),
            Err(e) => Err(e),
        }
    }
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board each comment and decision names (cf1763e8): a board's listing
//! reads them by it. One written before it was kept gets its task's board
//! once, when the module starts.

use std::collections::HashMap;

use pcx_documents::Item;
use pcx_module_api::{ModuleError, ModuleErrorKind};
use post_cortex_proto::pb::Document;
use prost::{Message, Name};

use crate::domain::{Comment, Decision, Kind, Task};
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
        match self
            .change(kind, &document.id, document.version, value, &document.text)
            .await
        {
            Ok(_) => Ok(1),
            Err(e) if e.kind == ModuleErrorKind::Conflict => Ok(0),
            Err(e) => Err(e),
        }
    }
}

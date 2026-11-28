// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What the Telegram channel needs of the world (ARCHITECTURE section 8,
//! operations): the Bot API, the board (the decisions that wait, a
//! decision, approving or declining it as a person), the host (its
//! workspaces, what stops the channel), and the chief, to talk with. The
//! module's adapters fill them; tests fill them in memory.

use async_trait::async_trait;
use pcx_module_api::ModuleError;
use post_cortex_proto::board::DecisionRecord;
use post_cortex_proto::telegram::{Button, Update};

/// The Bot API.
#[async_trait]
pub trait Bot: Send + Sync {
    /// The updates from `offset` on, waiting up to `timeout` seconds.
    ///
    /// # Errors
    /// The API refused or could not be reached.
    async fn updates(&self, offset: i64, timeout: u32) -> Result<Vec<Update>, ModuleError>;

    /// Send `text` to chat `chat` with `buttons` (one row): its id.
    ///
    /// # Errors
    /// As [`Bot::updates`].
    async fn send(&self, chat: i64, text: &str, buttons: &[Button]) -> Result<i64, ModuleError>;

    /// Replace the text of message `message` of chat `chat`, with
    /// `buttons` (one row; none: those it had go).
    ///
    /// # Errors
    /// As [`Bot::updates`].
    async fn edit(
        &self,
        chat: i64,
        message: i64,
        text: &str,
        buttons: &[Button],
    ) -> Result<(), ModuleError>;

    /// Ask `text` in chat `chat`, its readers' app opening a reply to it
    /// (`force_reply`): the question's id, which an answer replies to.
    ///
    /// # Errors
    /// As [`Bot::updates`].
    async fn ask(&self, chat: i64, text: &str) -> Result<i64, ModuleError>;

    /// Answer button press `query` with `text`, shown to who pressed it.
    ///
    /// # Errors
    /// As [`Bot::updates`].
    async fn answer(&self, query: &str, text: &str) -> Result<(), ModuleError>;
}

/// A decision as the board answers it, with its task's title.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    /// The decision.
    pub decision: DecisionRecord,
    /// Its task's title.
    pub task: String,
}

/// The board, for the channel.
#[async_trait]
pub trait Board: Send + Sync {
    /// The decisions of `workspace`, by id: which of them wait for a person
    /// the board says of each ([`Board::decision`]).
    ///
    /// # Errors
    /// Memory failed.
    async fn decisions(&self, workspace: &str) -> Result<Vec<String>, ModuleError>;

    /// Decision `id` of `workspace` at its latest version, with its task;
    /// none when it is gone.
    ///
    /// # Errors
    /// The board or memory failed.
    async fn decision(&self, workspace: &str, id: &str) -> Result<Option<Waiting>, ModuleError>;

    /// Approve decision `id` of `workspace` from its version `version`, as
    /// `person`, amended to `amended` (none: as it is).
    ///
    /// # Errors
    /// The board refused (it waits no longer, it changed) or failed.
    async fn approve(
        &self,
        workspace: &str,
        person: &str,
        id: &str,
        version: u64,
        amended: Option<&str>,
    ) -> Result<(), ModuleError>;

    /// Decline decision `id` of `workspace` from its version `version`, as
    /// `person`, because of `reason` (none: they gave none).
    ///
    /// # Errors
    /// The board refused (it waits no longer, it changed) or failed.
    async fn decline(
        &self,
        workspace: &str,
        person: &str,
        id: &str,
        version: u64,
        reason: Option<&str>,
    ) -> Result<(), ModuleError>;
}

/// A workspace of the host: its id, and the segment of its addresses in
/// the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    /// Its id.
    pub id: String,
    /// Its slug.
    pub slug: String,
}

/// The module's host, for the channel.
#[async_trait]
pub trait Host: Send + Sync {
    /// Every workspace of the host.
    ///
    /// # Errors
    /// Memory failed.
    async fn workspaces(&self) -> Result<Vec<Space>, ModuleError>;

    /// Tell the host what stops the channel from doing its work
    /// (`problem`; empty: nothing does), for its health and its page in
    /// the app (docs/host.md, a module's problem).
    ///
    /// # Errors
    /// The host was not told.
    async fn report(&self, problem: &str) -> Result<(), ModuleError>;
}

/// The chief, for a person who writes to the bot.
#[async_trait]
pub trait Chief: Send + Sync {
    /// Ask the chief `question` as `person`, going on with `conversation`
    /// (empty: a new one): its answer and the conversation.
    ///
    /// # Errors
    /// The chief refused or failed.
    async fn ask(
        &self,
        person: &str,
        question: &str,
        conversation: &str,
    ) -> Result<(String, String), ModuleError>;
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What the channel keeps while it runs: the prompts of decisions it sent
//! (a button names its decision; the prompt of each is kept here, one a
//! decision), the questions of Edit and Decline that wait for their
//! presser's reply, the next update to read, and each chat's conversation
//! with the chief. Lost when the module stops, but for the prompts of the
//! decisions that wait, which it sends again when it starts: a button of
//! an older message then finds its decision's new prompt; a reply to an
//! older question is a message to the chief, a chat starts a new
//! conversation.

use std::collections::HashMap;

use dashmap::DashMap;
use parking_lot::Mutex;

use crate::domain::Choice;

/// A decision's prompt in a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The decision's workspace.
    pub workspace: String,
    /// The decision.
    pub decision: String,
    /// Its version as its message shows it: an approval names it.
    pub version: u64,
    /// What its message says while it waits.
    pub text: String,
    /// What it decides.
    pub what: String,
    /// The chat it was sent to.
    pub chat: i64,
    /// Its message there.
    pub message: i64,
}

/// A question of Edit or Decline that waits for its presser's reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The decision whose prompt it is about.
    pub prompt: String,
    /// Edit or Decline.
    pub choice: Choice,
    /// The Telegram user who pressed: only their reply answers it.
    pub from: i64,
    /// The person they are, who decides with the reply.
    pub person: String,
}

/// The channel's state.
#[derive(Default)]
pub struct Kept {
    prompts: DashMap<String, Prompt>,
    questions: Mutex<HashMap<(i64, i64), Asked>>,
    writes: tokio::sync::Mutex<()>,
    offset: Mutex<i64>,
    talks: Mutex<HashMap<i64, String>>,
}

impl Kept {
    /// Held while one write of a decision is acted on: the board writes a
    /// decision more than once as it asks, the writes are heard together,
    /// and each would read no prompt of it yet and send one.
    pub async fn one_write(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.writes.lock().await
    }

    /// Keep `prompt`, its decision's (again: as it is now).
    pub fn keep(&self, prompt: Prompt) {
        self.prompts.insert(prompt.decision.clone(), prompt);
    }

    /// The prompt of decision `decision`; none when it has none (never
    /// sent, or settled).
    pub fn prompt(&self, decision: &str) -> Option<Prompt> {
        self.prompts.get(decision).map(|p| p.clone())
    }

    /// Take the prompt of decision `decision` (it was settled), and its
    /// questions: a reply to one is answered no more.
    pub fn settle(&self, decision: &str) -> Option<Prompt> {
        let (_, prompt) = self.prompts.remove(decision)?;
        self.questions
            .lock()
            .retain(|_, asked| asked.prompt != decision);
        Some(prompt)
    }

    /// Keep `asked`, the question sent as message `message` of chat `chat`.
    pub fn ask(&self, chat: i64, message: i64, asked: Asked) {
        self.questions.lock().insert((chat, message), asked);
    }

    /// The question message `message` of chat `chat` is; none when it is
    /// no question that waits.
    pub fn question(&self, chat: i64, message: i64) -> Option<Asked> {
        self.questions.lock().get(&(chat, message)).cloned()
    }

    /// The newest question of chat `chat` that waits for Telegram user
    /// `from`, with its message: their next message there answers it, a
    /// reply or not.
    pub fn waiting(&self, chat: i64, from: i64) -> Option<(i64, Asked)> {
        self.questions
            .lock()
            .iter()
            .filter(|((c, _), asked)| *c == chat && asked.from == from)
            .max_by_key(|((_, message), _)| *message)
            .map(|((_, message), asked)| (*message, asked.clone()))
    }

    /// Question `message` of chat `chat` answered: it waits no more.
    pub fn answered(&self, chat: i64, message: i64) {
        self.questions.lock().remove(&(chat, message));
    }

    /// The next update to read.
    pub fn offset(&self) -> i64 {
        *self.offset.lock()
    }

    /// Read from after update `id` next.
    pub fn read(&self, id: i64) {
        let mut offset = self.offset.lock();
        *offset = (*offset).max(id + 1);
    }

    /// Chat `chat`'s conversation with the chief; empty: none yet.
    pub fn talk(&self, chat: i64) -> String {
        self.talks.lock().get(&chat).cloned().unwrap_or_default()
    }

    /// Chat `chat` goes on with `conversation`.
    pub fn talking(&self, chat: i64, conversation: String) {
        self.talks.lock().insert(chat, conversation);
    }
}

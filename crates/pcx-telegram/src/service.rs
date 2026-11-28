// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The Telegram channel's service (ARCHITECTURE section 8, operations,
//! W29): a message sent to a destination; a decision that waits for a
//! person sent to the approvals chat with its buttons, and its message
//! settled when someone approves it; a person's press approving or
//! declining it as that person; a person's message a question to the
//! chief. Between the handlers (and the module's poller and events) and
//! the ports.

use pcx_module_api::{ModuleError, ModuleErrorKind};
use post_cortex_proto::telegram::{TelegramConfig, Update};

use crate::domain::{self, Choice, NO_APPROVALS, Refused};
use crate::ports::{Board, Bot, Chief, Host, Space, Waiting};
use crate::prompts::{Asked, Kept, Prompt};

fn refused(rule: Refused) -> ModuleError {
    let kind = match rule {
        Refused::UnknownChat(_) => ModuleErrorKind::NotFound,
        Refused::Setting { .. } | Refused::Empty => ModuleErrorKind::InvalidArgument,
    };
    let field = match &rule {
        Refused::Setting { field, .. } => Some(field.clone()),
        Refused::UnknownChat(_) | Refused::Empty => None,
    };
    let error = ModuleError::new(kind, rule.to_string());
    match field {
        Some(field) => error.with_field(field),
        None => error,
    }
}

/// `config` checked before the module starts.
///
/// # Errors
/// `InvalidArgument` naming the first wrong setting.
pub fn checked(config: TelegramConfig) -> Result<TelegramConfig, ModuleError> {
    domain::check(&config).map_err(refused)?;
    Ok(config)
}

/// The channel over its ports, as `config` sets it, with what it keeps.
pub struct Service<'a> {
    config: &'a TelegramConfig,
    kept: &'a Kept,
    bot: &'a dyn Bot,
    board: &'a dyn Board,
    chief: &'a dyn Chief,
    host: &'a dyn Host,
}

impl<'a> Service<'a> {
    /// The service.
    pub fn new(
        config: &'a TelegramConfig,
        kept: &'a Kept,
        bot: &'a dyn Bot,
        board: &'a dyn Board,
        chief: &'a dyn Chief,
        host: &'a dyn Host,
    ) -> Self {
        Self {
            config,
            kept,
            bot,
            board,
            chief,
            host,
        }
    }

    /// The workspaces whose waiting decisions a start sends
    /// ([`Service::resend`]).
    ///
    /// # Errors
    /// Memory failed: while the host starts, it may not serve yet.
    pub async fn workspaces(&self) -> Result<Vec<Space>, ModuleError> {
        self.host.workspaces().await
    }

    /// When the module starts (its settings changed too), in `spaces`: every decision
    /// that waits for a person sent, as [`Service::decision_written`] sends
    /// one (owner 2026-11-20: one written before the approvals chat was set
    /// was never sent). A message sent before the start keeps buttons that
    /// answer that their prompt is gone.
    ///
    /// # Errors
    /// The first workspace whose decisions were not read or sent; the
    /// others are sent still.
    pub async fn resend(&self, spaces: &[Space]) -> Result<(), ModuleError> {
        let mut failed = None;
        for space in spaces {
            let sent = async {
                for id in self.board.decisions(&space.id).await? {
                    self.decision_written(&space.id, &id).await?;
                }
                Ok::<(), ModuleError>(())
            };
            if let Err(e) = sent.await {
                failed.get_or_insert(e);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// Send `text` to the chat named `destination`: the message's id.
    ///
    /// # Errors
    /// `NotFound` for a chat it does not have; `InvalidArgument` for an
    /// empty text; the Bot API failed.
    pub async fn send(&self, destination: &str, text: &str) -> Result<String, ModuleError> {
        let chat = domain::chat(self.config, destination).map_err(refused)?;
        let text = domain::said(text).map_err(refused)?;
        Ok(self.bot.send(chat, text, &[]).await?.to_string())
    }

    /// Decision `id` of `workspace` was written: sent to the approvals
    /// chat while it waits for a person, one message a decision (written
    /// again while it waits, its message follows it: what it says, the
    /// version an approval names); its message settled once it waits no
    /// longer. With no approvals chat, the host is told that it goes to
    /// none.
    ///
    /// # Errors
    /// The board, memory, the host or the Bot API failed.
    pub async fn decision_written(&self, workspace: &str, id: &str) -> Result<(), ModuleError> {
        let _one_write = self.kept.one_write().await;
        let Some(Waiting { decision, task }) = self.board.decision(workspace, id).await? else {
            return Ok(());
        };
        if self.config.approvals.is_empty() {
            if domain::waits(&decision) {
                self.host.report(NO_APPROVALS).await?;
            }
            return Ok(());
        }
        if !domain::waits(&decision) {
            // However it ended (approved, declined, withdrawn): its message
            // says it and its buttons go.
            if let Some(prompt) = self.kept.settle(id) {
                let text = domain::over(&decision.decision.unwrap_or_default());
                self.bot
                    .edit(prompt.chat, prompt.message, &text, &[])
                    .await?;
            }
            return Ok(());
        }
        if let Some(prompt) = self.kept.prompt(id) {
            if prompt.version == decision.version {
                return Ok(());
            }
            // Written again while it waits: its one message as it is now.
            let link = self.link(workspace, &decision).await?;
            let (text, buttons) = domain::prompt(id, &decision, &task, link.as_deref());
            if text != prompt.text {
                self.bot
                    .edit(prompt.chat, prompt.message, &text, &buttons)
                    .await?;
            }
            self.kept.keep(Prompt {
                version: decision.version,
                text,
                ..prompt
            });
            return Ok(());
        }
        let chat = domain::chat(self.config, &self.config.approvals).map_err(refused)?;
        let link = self.link(workspace, &decision).await?;
        let (text, buttons) = domain::prompt(id, &decision, &task, link.as_deref());
        let message = self.bot.send(chat, &text, &buttons).await?;
        let data = decision.decision.unwrap_or_default();
        self.kept.keep(Prompt {
            workspace: workspace.to_string(),
            decision: id.to_string(),
            version: decision.version,
            text,
            what: data.what,
            chat,
            message,
        });
        Ok(())
    }

    /// The app's address of the run that asks `decision` in `workspace`;
    /// none when no run asks it or the settings name no app.
    async fn link(
        &self,
        workspace: &str,
        decision: &post_cortex_proto::board::DecisionRecord,
    ) -> Result<Option<String>, ModuleError> {
        let Some(asked) = decision.decision.as_ref().and_then(domain::asking_run) else {
            return Ok(None);
        };
        if self.config.app_url.trim().is_empty() {
            return Ok(None);
        }
        let slug = self
            .host
            .workspaces()
            .await?
            .into_iter()
            .find(|s| s.id == workspace)
            .map(|s| s.slug);
        Ok(slug.and_then(|slug| domain::run_link(&self.config.app_url, &slug, asked)))
    }

    /// Read the updates since the last read (waiting up to `timeout`
    /// seconds for one) and act on each.
    ///
    /// # Errors
    /// The Bot API failed reading them; acting on one fails only it (its
    /// person is told).
    pub async fn poll(&self, timeout: u32) -> Result<(), ModuleError> {
        for update in self.bot.updates(self.kept.offset(), timeout).await? {
            self.kept.read(update.update_id);
            self.update(update).await?;
        }
        Ok(())
    }

    async fn update(&self, update: Update) -> Result<(), ModuleError> {
        if let Some(query) = update.callback_query {
            let from = query.from.as_ref().map_or(0, |u| u.id);
            let said = self.press(from, &query.data).await;
            return self.bot.answer(&query.id, &said).await;
        }
        let Some(message) = update.message else {
            return Ok(());
        };
        let chat = message.chat.as_ref().map_or(0, |c| c.id);
        let from = message.from.as_ref().map_or(0, |u| u.id);
        // A reply to a question of Edit or Decline answers it, and so does
        // the next message of who pressed, a reply or not (owner
        // 2026-11-20: a reason written as a plain message went to the
        // chief); never a question to the chief.
        let replied = message.reply_to_message.as_ref().and_then(|question| {
            self.kept
                .question(chat, question.message_id)
                .map(|asked| (question.message_id, asked))
        });
        if let Some((question, asked)) = replied.or_else(|| self.kept.waiting(chat, from)) {
            let said = self.reply(chat, question, asked, from, &message.text).await;
            self.bot.send(chat, &said, &[]).await?;
            return Ok(());
        }
        // Only its chats, only the people it acts for, only text.
        let (true, Some(person), Ok(question)) = (
            domain::serves(self.config, chat),
            domain::person(self.config, from),
            domain::said(&message.text),
        ) else {
            return Ok(());
        };
        let answer = match self
            .chief
            .ask(person, question, &self.kept.talk(chat))
            .await
        {
            Ok((answer, conversation)) => {
                self.kept.talking(chat, conversation);
                answer
            }
            Err(e) => format!("The chief could not answer: {}", e.message),
        };
        let answer = if answer.trim().is_empty() {
            "The chief gave no answer.".to_string()
        } else {
            answer
        };
        self.bot.send(chat, &answer, &[]).await?;
        Ok(())
    }

    /// What a press of Telegram user `from` with `data` does, and what it
    /// tells them.
    async fn press(&self, from: i64, data: &str) -> String {
        let Some((choice, decision)) = domain::pressed(data) else {
            return "This button is not the channel's.".to_string();
        };
        let Some(person) = domain::person(self.config, from) else {
            return "You do not decide here: the channel acts for no one of that account."
                .to_string();
        };
        let Some(prompt) = self.kept.prompt(decision) else {
            return "This decision waits no more here; see it in the app.".to_string();
        };
        // Edit and Decline ask the presser for a reply first.
        if let Some(question) = domain::question(choice, &prompt.what, person) {
            return match self.bot.ask(prompt.chat, &question).await {
                Ok(message) => {
                    self.kept.ask(
                        prompt.chat,
                        message,
                        Asked {
                            prompt: decision.to_string(),
                            choice,
                            from,
                            person: person.to_string(),
                        },
                    );
                    "Reply to the question in the chat.".to_string()
                }
                Err(e) => format!("Not asked: {}", e.message),
            };
        }
        // The note over the chat is short; the message says how it ended.
        match self.decide(&prompt, choice, person, None).await {
            Ok(_) => domain::done(choice).to_string(),
            Err(not_done) => not_done,
        }
    }

    /// What a reply `text` of Telegram user `from` to question `message`
    /// of chat `chat` (`asked`) does, and what the chat is told: the
    /// amended text approved, or the reason of a refusal.
    async fn reply(&self, chat: i64, message: i64, asked: Asked, from: i64, text: &str) -> String {
        if from != asked.from {
            return format!("Only {} answers this question.", asked.person);
        }
        let Ok(text) = domain::said(text) else {
            return "Reply with text.".to_string();
        };
        let Some(prompt) = self.kept.prompt(&asked.prompt) else {
            self.kept.answered(chat, message);
            return "This decision waits no more here; see it in the app.".to_string();
        };
        let said = match asked.choice {
            Choice::Decline => domain::reason(text),
            Choice::Approve | Choice::Edit => Some(text),
        };
        self.kept.answered(chat, message);
        match self
            .decide(&prompt, asked.choice, &asked.person, said)
            .await
        {
            Ok(settled) => settled,
            Err(not_done) => not_done,
        }
    }

    /// `person` decides `prompt` with `choice` (`said`: an Edit's amended
    /// text, a Decline's reason), and its message says how it ended: that
    /// text, or why it was not done.
    async fn decide(
        &self,
        prompt: &Prompt,
        choice: Choice,
        person: &str,
        said: Option<&str>,
    ) -> Result<String, String> {
        let done = match choice {
            Choice::Approve | Choice::Edit => {
                self.board
                    .approve(
                        &prompt.workspace,
                        person,
                        &prompt.decision,
                        prompt.version,
                        said,
                    )
                    .await
            }
            Choice::Decline => {
                self.board
                    .decline(
                        &prompt.workspace,
                        person,
                        &prompt.decision,
                        prompt.version,
                        said,
                    )
                    .await
            }
        };
        if let Err(e) = done {
            return Err(format!("Not done: {}", e.message));
        }
        let text = domain::settled(&prompt.what, choice, person, said);
        // The decision's own write may have settled its message already.
        if self.kept.settle(&prompt.decision).is_none() {
            return Ok(text);
        }
        match self.bot.edit(prompt.chat, prompt.message, &text, &[]).await {
            Ok(()) => Ok(text),
            Err(e) => Ok(format!(
                "{text} (the message was not updated: {})",
                e.message
            )),
        }
    }
}

#[cfg(test)]
mod tests;

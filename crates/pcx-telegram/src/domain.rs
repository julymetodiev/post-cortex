// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The Telegram channel's domain (ARCHITECTURE section 8, operations,
//! W29): what its settings may be, who a Telegram user is, where a message
//! goes, what a decision waiting for a person reads as and what its
//! buttons send back. Pure: no host, no network.

use std::fmt;

use post_cortex_proto::board::{Decision, DecisionRecord, Risk};
use post_cortex_proto::telegram::{Button, TelegramConfig};

/// The module's id.
pub const MODULE_ID: &str = "telegram";

/// The Bot API's URL when the settings name none.
pub const API_URL: &str = "https://api.telegram.org";

/// The channel's problem while a decision waits for a person and its
/// settings name no approvals chat.
pub const NO_APPROVALS: &str = "a decision waits for a person and goes to no chat: set the Approvals chat in the Telegram module's settings";

/// A setting or a request the channel refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// A setting is wrong.
    Setting {
        /// The setting, as a path of field names.
        field: String,
        /// What is wrong.
        reason: String,
    },
    /// No chat of that name.
    UnknownChat(String),
    /// Nothing to send.
    Empty,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setting { field, reason } => write!(f, "{field}: {reason}"),
            Self::UnknownChat(name) => write!(f, "no chat of the channel is named {name}"),
            Self::Empty => f.write_str("a message says something"),
        }
    }
}

impl std::error::Error for Refused {}

fn setting(field: String, reason: impl Into<String>) -> Refused {
    Refused::Setting {
        field,
        reason: reason.into(),
    }
}

/// Whether `config` may run, past what the host checked against its
/// message (each chat named once, each person one it acts for): a token;
/// people each once; the approvals chat one of its chats.
///
/// # Errors
/// The first setting that is wrong.
pub fn check(config: &TelegramConfig) -> Result<(), Refused> {
    if config.bot_token.trim().is_empty() {
        return Err(setting("bot_token".to_string(), "is empty"));
    }
    let mut ids: Vec<i64> = Vec::new();
    for (i, person) in config.people.iter().enumerate() {
        if ids.contains(&person.telegram_id) {
            return Err(setting(
                format!("people.{i}.telegram_id"),
                format!("names user {} twice", person.telegram_id),
            ));
        }
        ids.push(person.telegram_id);
    }
    if !config.approvals.is_empty() && !config.chats.iter().any(|c| c.name == config.approvals) {
        return Err(setting(
            "approvals".to_string(),
            format!("{} is not one of its chats", config.approvals),
        ));
    }
    Ok(())
}

/// The id of chat `name`.
///
/// # Errors
/// No chat of that name.
pub fn chat(config: &TelegramConfig, name: &str) -> Result<i64, Refused> {
    config
        .chats
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.chat_id)
        .ok_or_else(|| Refused::UnknownChat(name.to_string()))
}

/// Whether the bot serves chat `id` (it reads only its chats).
#[must_use]
pub fn serves(config: &TelegramConfig, id: i64) -> bool {
    config.chats.iter().any(|c| c.chat_id == id)
}

/// The person Telegram user `id` is, when the module acts for them.
#[must_use]
pub fn person(config: &TelegramConfig, id: i64) -> Option<&str> {
    config
        .people
        .iter()
        .find(|p| p.telegram_id == id)
        .map(|p| p.name.as_str())
}

/// `text` to send, trimmed.
///
/// # Errors
/// It says nothing.
pub fn said(text: &str) -> Result<&str, Refused> {
    match text.trim() {
        "" => Err(Refused::Empty),
        text => Ok(text),
    }
}

/// What a person does with a decision that waits for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Approve it: its task moves again.
    Approve,
    /// Approve it amended: the person's reply is the text it decides.
    Edit,
    /// Decline it: it waits no more, and who asked it gives up; the
    /// person's reply is why.
    Decline,
}

impl Choice {
    fn letter(self) -> char {
        match self {
            Self::Approve => 'a',
            Self::Edit => 'e',
            Self::Decline => 'd',
        }
    }
}

/// What a press of a decision's button sends back: the choice and the
/// decision's id, so a button of a message sent before the module started
/// again still names its decision (owner 2026-11-21: a number of the
/// module's run named another prompt, or none, after a restart). A
/// decision's id is a UUID, 36 bytes: the data stays within the 64 a
/// button carries.
#[must_use]
pub fn callback(choice: Choice, decision: &str) -> String {
    format!("{}:{decision}", choice.letter())
}

/// The choice and the decision a button's `data` names; none for data the
/// module did not write.
#[must_use]
pub fn pressed(data: &str) -> Option<(Choice, &str)> {
    let (letter, decision) = data.split_once(':')?;
    let choice = match letter {
        "a" => Choice::Approve,
        "e" => Choice::Edit,
        "d" => Choice::Decline,
        _ => return None,
    };
    (!decision.is_empty()).then_some((choice, decision))
}

/// What a press that decided tells its presser, in the short note over the
/// chat (the Bot API takes at most 200 characters there; the message says
/// the rest).
#[must_use]
pub fn done(choice: Choice) -> &'static str {
    match choice {
        Choice::Approve => "Approved.",
        Choice::Edit => "Approved as edited.",
        Choice::Decline => "Declined.",
    }
}

/// A decision's risk for a person.
fn risk(risk: Risk) -> &'static str {
    match risk {
        Risk::Code => "code",
        Risk::Money => "money",
        Risk::Data => "data",
        Risk::Operations => "operations",
        Risk::None | Risk::Unspecified => "nothing",
    }
}

/// Whether `decision` waits for a person (the board says it in `pending`).
#[must_use]
pub fn waits(decision: &DecisionRecord) -> bool {
    decision.pending
}

/// The workflow and the run that ask `decision`; none when no run of a
/// workflow asks it.
#[must_use]
pub fn asking_run(decision: &Decision) -> Option<(&str, &str)> {
    let workflow = pcx_module_api::name::workflow_of(&decision.decided_by)?;
    Some((workflow, decision.run.as_deref()?))
}

/// The app's address of `run` of `workflow` in the workspace of `slug`,
/// under `app_url` (the organisation's address in the app); none without
/// one.
#[must_use]
pub fn run_link(app_url: &str, slug: &str, (workflow, run): (&str, &str)) -> Option<String> {
    let app = app_url.trim().trim_end_matches('/');
    (!app.is_empty()).then(|| format!("{app}/{slug}/workflows?w={workflow}&run={run}"))
}

/// The message of decision `id` that waits for a person, on task `task`,
/// and its buttons. One a workflow's run asks is its
/// question whole and one line naming the run (`link`: its address in the
/// app); another says what, why, its task, who decided and what it risks,
/// and why the policy did not approve it unless only a person may.
#[must_use]
pub fn prompt(
    id: &str,
    decision: &DecisionRecord,
    task: &str,
    link: Option<&str>,
) -> (String, Vec<Button>) {
    let data = decision.decision.clone().unwrap_or_default();
    let only_a_person = data.stakes.as_ref().and_then(|s| s.person) == Some(true);
    let text = match asking_run(&data) {
        Some((workflow, run)) => vec![
            data.what.clone(),
            String::new(),
            format!("Workflow {workflow}, run {}", link.unwrap_or(run)),
        ],
        None => {
            let mut text = vec![
                format!("Waits for you: {}", data.what),
                format!("Why: {}", data.why),
                format!("Task: {task}"),
                format!("By {}, risking {}", data.decided_by, risk(data.risk())),
            ];
            if let Some(held) = data.held_because.as_ref().filter(|_| !only_a_person) {
                text.push(format!("Not approved by the policy: {held}"));
            }
            text
        }
    };
    let button = |text: &str, choice| Button {
        text: text.to_string(),
        callback_data: callback(choice, id),
    };
    let buttons = vec![
        button("Approve", Choice::Approve),
        button("Edit", Choice::Edit),
        button("Decline", Choice::Decline),
    ];
    (text.join("\n"), buttons)
}

/// What the channel asks `person` who pressed Edit or Decline on the
/// prompt of `what`: a question their reply, or their next message in the
/// chat, answers. None for Approve, which asks nothing.
#[must_use]
pub fn question(choice: Choice, what: &str, person: &str) -> Option<String> {
    match choice {
        Choice::Approve => None,
        Choice::Edit => Some(format!(
            "{person}, reply with the text to approve instead (your next message here answers it):\n\n{what}"
        )),
        Choice::Decline => Some(format!(
            "{person}, reply with why you decline, or \"{NO_REASON}\" for none (your next message here answers it):\n\n{what}"
        )),
    }
}

/// A reply to a Decline's question that gives no reason.
pub const NO_REASON: &str = "-";

/// The reason a reply to a Decline's question gives; none for
/// [`NO_REASON`].
#[must_use]
pub fn reason(reply: &str) -> Option<&str> {
    (reply != NO_REASON).then_some(reply)
}

/// The prompt's text once `person` chose `choice` on `what` (or someone
/// approved it elsewhere: `person` is the approver), with what they `said`:
/// an Edit's amended text, a Decline's reason.
#[must_use]
pub fn settled(what: &str, choice: Choice, person: &str, said: Option<&str>) -> String {
    match (choice, said) {
        (Choice::Approve, _) | (Choice::Edit, None) => format!("Approved by {person}: {what}"),
        (Choice::Edit, Some(amended)) => format!("Approved by {person}, amended: {amended}"),
        (Choice::Decline, None) => format!("Declined by {person}: {what}"),
        (Choice::Decline, Some(why)) => format!("Declined by {person}: {what} ({why})"),
    }
}

/// What the message of `decision` says once it waits no more, however it
/// ended: approved (as it was or amended) or declined (with why), here or
/// elsewhere, or withdrawn by who asked it.
#[must_use]
pub fn over(decision: &Decision) -> String {
    let what = &decision.what;
    if let Some(person) = &decision.approved_by {
        let amended = decision.amended.as_deref();
        let choice = match amended {
            Some(_) => Choice::Edit,
            None => Choice::Approve,
        };
        settled(what, choice, person, amended)
    } else if let Some(person) = &decision.declined_by {
        settled(
            what,
            Choice::Decline,
            person,
            decision.decline_note.as_deref(),
        )
    } else if let Some(why) = &decision.withdrawn {
        format!("Withdrawn by {}: {what} ({why})", decision.decided_by)
    } else {
        format!("Waits no more: {what}")
    }
}

#[cfg(test)]
pub mod tests;

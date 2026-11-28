// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The channel's service over a bot, a board and a chief held in memory.

use async_trait::async_trait;
use parking_lot::Mutex;
use post_cortex_proto::board::{Decision, DecisionRecord, Risk};
use post_cortex_proto::telegram::{Button, CallbackQuery, Message, TelegramChat, User};

use super::*;
use crate::domain::tests::config;

mod approvals;

/// A decision decided: who, which, from what version, and what they said
/// (an amended text, a reason).
type Decided = (String, String, u64, Option<String>);

/// What the fakes were asked.
#[derive(Default)]
struct World {
    sent: Mutex<Vec<(i64, String, Vec<Button>)>>,
    edited: Mutex<Vec<(i64, i64, String, usize)>>,
    answered: Mutex<Vec<String>>,
    updates: Mutex<Vec<Update>>,
    questions: Mutex<Vec<(i64, String)>>,
    decision: Mutex<Option<Waiting>>,
    approved: Mutex<Vec<Decided>>,
    declined: Mutex<Vec<Decided>>,
    asked: Mutex<Vec<(String, String, String)>>,
    /// The decisions that wait, by workspace.
    waits: Mutex<Vec<(String, String)>>,
    /// The problems the host was told.
    reported: Mutex<Vec<String>>,
}

#[async_trait]
impl Host for World {
    async fn workspaces(&self) -> Result<Vec<crate::ports::Space>, ModuleError> {
        Ok(vec![crate::ports::Space {
            id: "ws".into(),
            slug: "post-cortex".into(),
        }])
    }
    async fn report(&self, problem: &str) -> Result<(), ModuleError> {
        self.reported.lock().push(problem.to_string());
        Ok(())
    }
}

#[async_trait]
impl Bot for World {
    async fn updates(&self, _offset: i64, _timeout: u32) -> Result<Vec<Update>, ModuleError> {
        Ok(std::mem::take(&mut *self.updates.lock()))
    }
    async fn send(&self, chat: i64, text: &str, buttons: &[Button]) -> Result<i64, ModuleError> {
        let mut sent = self.sent.lock();
        sent.push((chat, text.to_string(), buttons.to_vec()));
        Ok(i64::try_from(sent.len()).unwrap() + 100)
    }
    async fn edit(
        &self,
        chat: i64,
        message: i64,
        text: &str,
        buttons: &[Button],
    ) -> Result<(), ModuleError> {
        self.edited
            .lock()
            .push((chat, message, text.to_string(), buttons.len()));
        Ok(())
    }
    async fn ask(&self, chat: i64, text: &str) -> Result<i64, ModuleError> {
        let mut questions = self.questions.lock();
        questions.push((chat, text.to_string()));
        Ok(i64::try_from(questions.len()).unwrap() + 500)
    }
    async fn answer(&self, _query: &str, text: &str) -> Result<(), ModuleError> {
        self.answered.lock().push(text.to_string());
        Ok(())
    }
}

#[async_trait]
impl Board for World {
    async fn decisions(&self, workspace: &str) -> Result<Vec<String>, ModuleError> {
        Ok(self
            .waits
            .lock()
            .iter()
            .filter(|(ws, _)| ws == workspace)
            .map(|(_, id)| id.clone())
            .collect())
    }
    async fn decision(&self, _workspace: &str, _id: &str) -> Result<Option<Waiting>, ModuleError> {
        Ok(self.decision.lock().clone())
    }
    async fn approve(
        &self,
        _ws: &str,
        person: &str,
        id: &str,
        version: u64,
        amended: Option<&str>,
    ) -> Result<(), ModuleError> {
        self.approved.lock().push((
            person.to_string(),
            id.to_string(),
            version,
            amended.map(str::to_string),
        ));
        Ok(())
    }
    async fn decline(
        &self,
        _ws: &str,
        person: &str,
        id: &str,
        version: u64,
        reason: Option<&str>,
    ) -> Result<(), ModuleError> {
        self.declined.lock().push((
            person.to_string(),
            id.to_string(),
            version,
            reason.map(str::to_string),
        ));
        Ok(())
    }
}

#[async_trait]
impl Chief for World {
    async fn ask(
        &self,
        person: &str,
        question: &str,
        conversation: &str,
    ) -> Result<(String, String), ModuleError> {
        self.asked.lock().push((
            person.to_string(),
            question.to_string(),
            conversation.to_string(),
        ));
        Ok(("All green.".to_string(), "c-1".to_string()))
    }
}

fn waiting(pending: bool, version: u64) -> Waiting {
    Waiting {
        decision: DecisionRecord {
            id: "D-1".into(),
            version,
            pending,
            decision: Some(Decision {
                task: "t-1".into(),
                what: "Restart svc-music".into(),
                why: "it crash-loops".into(),
                decided_by: "eq-medic".into(),
                risk: Risk::Code.into(),
                approved_by: (!pending).then(|| "julius".to_string()),
                ..Decision::default()
            }),
            ..DecisionRecord::default()
        },
        task: "PodCrashLooping".into(),
    }
}

fn press(id: i64, data: &str, update: i64) -> Update {
    Update {
        update_id: update,
        callback_query: Some(CallbackQuery {
            id: "q".into(),
            from: Some(User {
                id,
                ..User::default()
            }),
            data: data.into(),
            ..CallbackQuery::default()
        }),
        ..Update::default()
    }
}

fn message(from: i64, chat: i64, text: &str, update: i64) -> Update {
    Update {
        update_id: update,
        message: Some(Message {
            from: Some(User {
                id: from,
                ..User::default()
            }),
            chat: Some(TelegramChat { id: chat }),
            text: text.into(),
            ..Message::default()
        }),
        ..Update::default()
    }
}

/// `message`, a reply to message `to` of its chat.
fn reply(from: i64, to: i64, text: &str, update: i64) -> Update {
    let mut update = message(from, -100, text, update);
    if let Some(m) = update.message.as_mut() {
        m.reply_to_message = Some(Box::new(Message {
            message_id: to,
            chat: Some(TelegramChat { id: -100 }),
            ..Message::default()
        }));
    }
    update
}

/// A config whose chat has a second person, eve (7).
fn two_people() -> TelegramConfig {
    let mut config = config();
    config.people.push(post_cortex_proto::telegram::Person {
        telegram_id: 7,
        name: "eve".into(),
    });
    if let Some(grant) = config.persons.as_mut() {
        grant.persons.push("eve".into());
    }
    config
}

#[tokio::test]
async fn a_waiting_decision_is_sent_once_and_approved_by_a_person_it_acts_for() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.decision.lock() = Some(waiting(true, 1));
    service.decision_written("ws", "D-1").await.unwrap();
    service.decision_written("ws", "D-1").await.unwrap();
    let sent = world.sent.lock().clone();
    assert_eq!(sent.len(), 1, "a version is sent once");
    assert_eq!(sent[0].0, -100, "to the approvals chat");
    let approve = sent[0].2[0].callback_data.clone();

    *world.updates.lock() = vec![press(7, &approve, 1), press(42, &approve, 2)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.approved.lock().clone(),
        [("julius".to_string(), "D-1".to_string(), 1, None)]
    );
    let answered = world.answered.lock().clone();
    assert!(
        answered[0].starts_with("You do not decide here"),
        "a stranger decides nothing"
    );
    assert_eq!(
        answered[1], "Approved.",
        "the note over the chat is short; the message says the rest"
    );
    assert_eq!(
        world.edited.lock()[0],
        (
            -100,
            101,
            "Approved by julius: Restart svc-music".to_string(),
            0
        )
    );
    assert_eq!(kept.offset(), 3, "the next read is after the last update");

    // The approval's own write settles nothing more.
    *world.decision.lock() = Some(waiting(false, 2));
    service.decision_written("ws", "D-1").await.unwrap();
    assert_eq!(world.edited.lock().len(), 1);
}

#[tokio::test]
async fn a_button_sent_before_a_restart_still_decides_its_decision() {
    // Owner 2026-11-21: after the module started again, a press of an
    // older message named a prompt number the new run did not have.
    let (config, world) = (config(), World::default());
    *world.decision.lock() = Some(waiting(true, 1));
    let before = Kept::default();
    Service::new(&config, &before, &world, &world, &world, &world)
        .decision_written("ws", "D-1")
        .await
        .unwrap();
    let approve = world.sent.lock()[0].2[0].callback_data.clone();

    // A new run keeps nothing, and sends the decision that waits again.
    let after = Kept::default();
    let service = Service::new(&config, &after, &world, &world, &world, &world);
    service.decision_written("ws", "D-1").await.unwrap();
    *world.updates.lock() = vec![press(42, &approve, 1)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.approved.lock().clone(),
        [("julius".to_string(), "D-1".to_string(), 1, None)]
    );
    assert_eq!(world.answered.lock()[0], "Approved.");
}

#[tokio::test]
async fn a_decline_asks_why_and_is_the_persons_refusal_and_an_end_elsewhere_settles_the_message() {
    let (config, kept, world) = (two_people(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.decision.lock() = Some(waiting(true, 1));
    service.decision_written("ws", "D-1").await.unwrap();
    let decline = world.sent.lock()[0].2[2].callback_data.clone();
    *world.updates.lock() = vec![press(42, &decline, 1)];
    service.poll(0).await.unwrap();
    assert!(
        world.declined.lock().is_empty(),
        "a decline waits for its reason"
    );
    let questions = world.questions.lock().clone();
    assert_eq!(questions.len(), 1);
    assert!(questions[0].1.contains("why you decline"), "{questions:?}");

    // Someone else's reply decides nothing.
    *world.updates.lock() = vec![reply(7, 501, "fine by me", 2)];
    service.poll(0).await.unwrap();
    assert!(world.declined.lock().is_empty());
    assert_eq!(
        world.sent.lock().last().unwrap().1,
        "Only julius answers this question."
    );
    assert!(
        world.asked.lock().is_empty(),
        "a reply is no question to the chief"
    );

    *world.updates.lock() = vec![reply(42, 501, "it is busy", 3)];
    service.poll(0).await.unwrap();
    assert!(world.approved.lock().is_empty());
    assert_eq!(
        world.declined.lock().clone(),
        [(
            "julius".to_string(),
            "D-1".to_string(),
            1,
            Some("it is busy".to_string())
        )]
    );
    assert_eq!(
        world.edited.lock()[0],
        (
            -100,
            101,
            "Declined by julius: Restart svc-music (it is busy)".to_string(),
            0
        )
    );
    *world.updates.lock() = vec![press(42, &decline, 4)];
    service.poll(0).await.unwrap();
    assert!(world.answered.lock()[1].starts_with("This decision waits no more here"));

    // Waiting again (revoked), then approved in the app.
    *world.decision.lock() = Some(waiting(true, 3));
    service.decision_written("ws", "D-1").await.unwrap();
    *world.decision.lock() = Some(waiting(false, 4));
    service.decision_written("ws", "D-1").await.unwrap();
    let edited = world.edited.lock().clone();
    assert_eq!(
        edited.last().unwrap().2,
        "Approved by julius: Restart svc-music"
    );

    // Asked again, then withdrawn by who asked it: its buttons go too.
    *world.decision.lock() = Some(waiting(true, 5));
    service.decision_written("ws", "D-1").await.unwrap();
    let mut withdrawn = waiting(true, 6);
    withdrawn.decision.pending = false;
    withdrawn.decision.decision.as_mut().unwrap().withdrawn = Some("its run ended".into());
    *world.decision.lock() = Some(withdrawn);
    service.decision_written("ws", "D-1").await.unwrap();
    assert_eq!(
        world.edited.lock().last().unwrap().clone(),
        (
            -100,
            105,
            "Withdrawn by eq-medic: Restart svc-music (its run ended)".to_string(),
            0
        )
    );
}

#[tokio::test]
async fn an_edit_asks_for_the_text_and_approves_the_decision_amended_to_the_reply() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.decision.lock() = Some(waiting(true, 1));
    service.decision_written("ws", "D-1").await.unwrap();
    let edit = world.sent.lock()[0].2[1].callback_data.clone();
    *world.updates.lock() = vec![press(42, &edit, 1)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.answered.lock()[0],
        "Reply to the question in the chat."
    );
    assert!(world.approved.lock().is_empty());
    *world.updates.lock() = vec![reply(42, 501, "Restart svc-music at 03:00", 2)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.approved.lock().clone(),
        [(
            "julius".to_string(),
            "D-1".to_string(),
            1,
            Some("Restart svc-music at 03:00".to_string())
        )]
    );
    assert_eq!(
        world.edited.lock()[0].2,
        "Approved by julius, amended: Restart svc-music at 03:00"
    );
    // Answered: a reply to it again is a message to the chief.
    *world.updates.lock() = vec![reply(42, 501, "and now?", 3)];
    service.poll(0).await.unwrap();
    assert_eq!(world.approved.lock().len(), 1);
    assert_eq!(world.asked.lock().len(), 1);
}

#[tokio::test]
async fn a_decline_with_a_dash_gives_no_reason() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.decision.lock() = Some(waiting(true, 1));
    service.decision_written("ws", "D-1").await.unwrap();
    let decline = world.sent.lock()[0].2[2].callback_data.clone();
    *world.updates.lock() = vec![press(42, &decline, 1), reply(42, 501, "-", 2)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.declined.lock().clone(),
        [("julius".to_string(), "D-1".to_string(), 1, None)]
    );
}

#[tokio::test]
async fn a_persons_message_in_its_chat_is_a_question_to_the_chief() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.updates.lock() = vec![
        message(42, -100, "status?", 1),
        message(7, -100, "who are you", 2),
        message(42, -5, "elsewhere", 3),
    ];
    service.poll(0).await.unwrap();
    *world.updates.lock() = vec![message(42, -100, "and now?", 4)];
    service.poll(0).await.unwrap();
    let asked = world.asked.lock().clone();
    assert_eq!(asked.len(), 2, "only its people, only its chats");
    assert_eq!(
        asked[0],
        ("julius".to_string(), "status?".to_string(), String::new())
    );
    assert_eq!(asked[1].2, "c-1", "the chat goes on with its conversation");
    let replies: Vec<String> = world.sent.lock().iter().map(|s| s.1.clone()).collect();
    assert_eq!(replies, ["All green.", "All green."]);
}

#[tokio::test]
async fn a_message_goes_to_a_destination_by_name() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    assert_eq!(service.send("ops", "Disk 95% full").await.unwrap(), "101");
    assert_eq!(
        service.send("dev", "x").await.unwrap_err().kind,
        ModuleErrorKind::NotFound
    );
    assert_eq!(
        service.send("ops", " ").await.unwrap_err().kind,
        ModuleErrorKind::InvalidArgument
    );
}

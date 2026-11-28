// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use post_cortex_proto::board::Decision;
use post_cortex_proto::module::PersonGrant;
use post_cortex_proto::telegram::{Chat, Person};

use super::*;

pub fn config() -> TelegramConfig {
    TelegramConfig {
        bot_token: "T".into(),
        chats: vec![Chat {
            name: "ops".into(),
            chat_id: -100,
        }],
        people: vec![Person {
            telegram_id: 42,
            name: "julius".into(),
        }],
        persons: Some(PersonGrant {
            persons: vec!["julius".into()],
        }),
        approvals: "ops".into(),
        api_url: String::new(),
        app_url: String::new(),
    }
}

#[test]
fn settings_name_people_once_and_the_approvals_chat_of_its_chats() {
    assert_eq!(check(&config()), Ok(()));
    let field = |change: fn(&mut TelegramConfig)| {
        let mut config = config();
        change(&mut config);
        match check(&config) {
            Err(Refused::Setting { field, .. }) => field,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(field(|c| c.bot_token.clear()), "bot_token");
    assert_eq!(
        field(|c| c.people.push(c.people[0].clone())),
        "people.1.telegram_id"
    );
    assert_eq!(field(|c| c.approvals = "elsewhere".into()), "approvals");
}

#[test]
fn chats_and_people_are_found_by_their_telegram_ids() {
    let config = config();
    assert_eq!(chat(&config, "ops"), Ok(-100));
    assert_eq!(
        chat(&config, "dev"),
        Err(Refused::UnknownChat("dev".into()))
    );
    assert!(serves(&config, -100) && !serves(&config, -5));
    assert_eq!(person(&config, 42), Some("julius"));
    assert_eq!(person(&config, 7), None);
    assert_eq!(said("  "), Err(Refused::Empty));
}

#[test]
fn a_buttons_data_names_its_choice_and_decision() {
    let id = "0193c8e2-5b7a-7c1e-9f00-4a2b3c4d5e6f";
    assert_eq!(callback(Choice::Approve, id), format!("a:{id}"));
    assert!(
        callback(Choice::Decline, id).len() <= 64,
        "a button carries at most 64 bytes"
    );
    assert_eq!(pressed(&format!("a:{id}")), Some((Choice::Approve, id)));
    assert_eq!(pressed("d:D-3"), Some((Choice::Decline, "D-3")));
    assert_eq!(pressed("e:D-4"), Some((Choice::Edit, "D-4")));
    for foreign in ["x:1", "a:", "nothing"] {
        assert_eq!(pressed(foreign), None, "{foreign}");
    }
}

#[test]
fn a_press_that_decided_is_told_in_a_short_note() {
    for choice in [Choice::Approve, Choice::Edit, Choice::Decline] {
        assert!(done(choice).chars().count() <= 200, "{choice:?}");
    }
}

#[test]
fn a_waiting_decision_reads_with_what_why_and_its_buttons() {
    let decision = DecisionRecord {
        id: "D-1".into(),
        version: 1,
        pending: true,
        decision: Some(Decision {
            task: "t".into(),
            what: "Restart svc-music".into(),
            why: "it crash-loops".into(),
            decided_by: "eq-medic".into(),
            risk: Risk::Code.into(),
            held_because: Some("the team is supervised".into()),
            ..Decision::default()
        }),
        ..DecisionRecord::default()
    };
    assert!(waits(&decision));
    let (text, buttons) = prompt("D-1", &decision, "PodCrashLooping · svc-music", None);
    assert!(text.starts_with("Waits for you: Restart svc-music"));
    assert!(text.contains("By eq-medic, risking code"));
    assert!(text.contains("Not approved by the policy: the team is supervised"));
    let data: Vec<&str> = buttons.iter().map(|b| b.callback_data.as_str()).collect();
    assert_eq!(data, ["a:D-1", "e:D-1", "d:D-1"]);
    assert_eq!(
        settled("x", Choice::Decline, "julius", None),
        "Declined by julius: x"
    );
}

/// A workflow's approval only a person gives reads as its question whole
/// and one line naming its run, linked in the app when the settings name
/// it (owner 2026-11-20: fern-comment's comment was buried under lines
/// that said nothing a person needs).
#[test]
fn a_workflows_approval_reads_as_its_question_and_its_run() {
    let decision = DecisionRecord {
        id: "D-2".into(),
        pending: true,
        decision: Some(Decision {
            what: "Comment: Thanks for the write-up!\n\nThread: example.org/t/1".into(),
            why: "Workflow fern-comment asks it in run r-9.".into(),
            decided_by: "workflow:fern-comment".into(),
            risk: Risk::Data.into(),
            held_because: Some("a person approves".into()),
            stakes: Some(post_cortex_proto::team::Stakes {
                person: Some(true),
                ..Default::default()
            }),
            run: Some("r-9".into()),
            ..Decision::default()
        }),
        ..DecisionRecord::default()
    };
    let link = run_link(
        "https://app.pcx.is/acme/",
        "post-cortex",
        ("fern-comment", "r-9"),
    );
    assert_eq!(
        link.as_deref(),
        Some("https://app.pcx.is/acme/post-cortex/workflows?w=fern-comment&run=r-9")
    );
    assert_eq!(run_link(" ", "post-cortex", ("fern-comment", "r-9")), None);
    let (text, buttons) = prompt("D-2", &decision, "Workflow fern-comment", link.as_deref());
    assert_eq!(
        text,
        "Comment: Thanks for the write-up!\n\nThread: example.org/t/1\n\nWorkflow fern-comment, run https://app.pcx.is/acme/post-cortex/workflows?w=fern-comment&run=r-9"
    );
    assert_eq!(buttons.len(), 3);
    let (unlinked, _) = prompt("D-2", &decision, "Workflow fern-comment", None);
    assert!(
        unlinked.ends_with("Workflow fern-comment, run r-9"),
        "{unlinked}"
    );

    // A decision only a person approves, of no run: no policy line.
    let mut by_hand = decision.clone();
    if let Some(d) = by_hand.decision.as_mut() {
        d.run = None;
    }
    let (text, _) = prompt("D-2", &by_hand, "Reply", None);
    assert!(text.starts_with("Waits for you: Comment:"), "{text}");
    assert!(!text.contains("Not approved by the policy"), "{text}");
}

#[test]
fn edit_and_decline_ask_for_a_reply_and_a_dash_gives_no_reason() {
    assert_eq!(question(Choice::Approve, "x", "julius"), None);
    let edit = question(Choice::Edit, "post: Great!", "julius").unwrap();
    assert!(edit.starts_with("julius, reply") && edit.ends_with("post: Great!"));
    let decline = question(Choice::Decline, "post: Great!", "julius").unwrap();
    assert!(decline.contains("why you decline"), "{decline}");
    assert!(
        decline.contains("your next message here answers it"),
        "{decline}"
    );
    assert_eq!(reason("-"), None);
    assert_eq!(reason("too long"), Some("too long"));
}

#[test]
fn an_ended_decision_says_its_amended_text_or_why_it_was_declined() {
    let amended = Decision {
        what: "post: Great!".into(),
        approved_by: Some("julius".into()),
        amended: Some("Thanks, this helped.".into()),
        ..Decision::default()
    };
    assert_eq!(
        over(&amended),
        "Approved by julius, amended: Thanks, this helped."
    );
    let declined = Decision {
        what: "post: Great!".into(),
        declined_by: Some("julius".into()),
        decline_note: Some("too long".into()),
        ..Decision::default()
    };
    assert_eq!(
        over(&declined),
        "Declined by julius: post: Great! (too long)"
    );
}

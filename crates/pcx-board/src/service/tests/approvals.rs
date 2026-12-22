// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The approvals (W24): what waits is listed, a person approves (with a
//! note, amended), declines (with why) or its author withdraws it.

use super::*;

#[tokio::test]
async fn the_approvals_list_what_waits_and_a_note_is_recorded() {
    let (docs, memory) = (documents(), Memory::default());
    let agent = Service::new(&docs, &memory, &Git, &memory, Some("agent"), None);
    let on = agent
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&agent, &on.document.id, "Clean up", None).await;
    let id = task.task.document.id.as_str();
    agent
        .decide(id, "keep it", "small", Risk::None, Stakes::default(), None)
        .await
        .unwrap();
    let risky = agent
        .decide(id, "drop it", "old", Risk::Data, Stakes::default(), None)
        .await
        .unwrap();
    assert_eq!(
        risky.data.held_because.as_deref(),
        Some("agent is in no team of the workspace: a person approves")
    );
    agent
        .comment(
            id,
            Said {
                text: "after the backup?",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap();
    let listed = agent
        .tasks(&on.document.id, None, None)
        .await
        .unwrap()
        .tasks;
    assert_eq!(
        (listed[0].comments, listed[0].held_by.as_deref()),
        (1, Some("drop it"))
    );
    let waiting = agent.decisions(None).await.unwrap();
    assert_eq!(
        waiting.len(),
        1,
        "a decision that risks nothing is not listed"
    );
    assert_eq!(
        (
            waiting[0].task_title.as_str(),
            waiting[0].board_name.as_str()
        ),
        ("Clean up", "Ops")
    );

    let person = Service::new(&docs, &memory, &Git, &memory, Some("julius"), None);
    let approved = person
        .approve(
            &risky.document.id,
            risky.document.version,
            Verdict {
                note: Some("after the backup".into()),
                amended: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        approved.data.approval_note.as_deref(),
        Some("after the backup")
    );
    let (_, record) = memory.decisions.lock().last().cloned().unwrap();
    assert_eq!(
        (
            record.what.as_str(),
            record.why.as_str(),
            record.decided_by.as_str()
        ),
        ("Approved: drop it", "after the backup", "julius")
    );
    let listed = person.decisions(Some(false)).await.unwrap();
    assert_eq!(
        listed[0].decision.data.approved_by.as_deref(),
        Some("julius")
    );
    assert!(person.decisions(Some(true)).await.unwrap().is_empty());
}

/// A workflow's decision names the run that asks it, so a channel links
/// to the run; another decider cannot name one (owner 2026-11-20).
#[tokio::test]
async fn a_workflows_decision_names_its_run_and_no_other_decider_does() {
    let (docs, memory) = (documents(), Memory::default());
    let workflow = Service::new(
        &docs,
        &memory,
        &Git,
        &memory,
        Some("workflow:fern-comment"),
        None,
    )
    .called_from(Some("workflow"));
    let on = workflow
        .create_board("Posts", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&workflow, &on.document.id, "Reply", None).await;
    let id = task.task.document.id.as_str();
    let asked = workflow
        .decide(
            id,
            "post: hi",
            "a draft",
            Risk::Data,
            Stakes::default(),
            Some("run-1"),
        )
        .await
        .unwrap();
    assert_eq!(asked.data.run.as_deref(), Some("run-1"));
    let none = workflow
        .decide(
            id,
            "post: bye",
            "a draft",
            Risk::Data,
            Stakes::default(),
            Some(""),
        )
        .await
        .unwrap();
    assert_eq!(none.data.run, None, "an empty run is none");

    // Only the host names the calling module: an author that reads as a
    // workflow's names no run.
    let agent = Service::new(
        &docs,
        &memory,
        &Git,
        &memory,
        Some("workflow:fern-comment"),
        None,
    );
    let refused = agent
        .decide(
            id,
            "post: x",
            "a draft",
            Risk::Data,
            Stakes::default(),
            Some("run-1"),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ModuleErrorKind::InvalidArgument);
}

#[tokio::test]
async fn a_withdrawn_decision_holds_nothing_and_is_not_listed() {
    let (docs, memory) = (documents(), Memory::default());
    let agent = Service::new(&docs, &memory, &Git, &memory, Some("agent"), None);
    let on = agent
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&agent, &on.document.id, "Clean up", None).await;
    let id = task.task.document.id.as_str();
    let risky = agent
        .decide(id, "drop it", "old", Risk::Data, Stakes::default(), None)
        .await
        .unwrap();
    let person = Service::new(&docs, &memory, &Git, &memory, Some("julius"), None);
    let refused = person
        .withdraw(&risky.document.id, "not mine")
        .await
        .err()
        .unwrap();
    assert_eq!(refused.kind, pcx_module_api::ModuleErrorKind::Denied);
    let withdrawn = agent
        .withdraw(&risky.document.id, "its run ended")
        .await
        .unwrap();
    assert_eq!(withdrawn.data.withdrawn.as_deref(), Some("its run ended"));
    assert!(person.decisions(None).await.unwrap().is_empty());
    let listed = agent
        .tasks(&on.document.id, None, None)
        .await
        .unwrap()
        .tasks;
    assert_eq!(listed[0].held_by, None, "it holds its task no more");
    let approve = person
        .approve(
            &risky.document.id,
            withdrawn.document.version,
            Verdict::default(),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(
        approve.kind,
        pcx_module_api::ModuleErrorKind::FailedPrecondition
    );
}

#[tokio::test]
async fn a_declined_decision_holds_nothing_is_not_listed_and_is_said_on_the_bus() {
    let (docs, memory) = (documents(), Memory::default());
    let agent = Service::new(&docs, &memory, &Git, &memory, Some("agent"), None);
    let on = agent
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&agent, &on.document.id, "Restart", None).await;
    let risky = agent
        .decide(
            task.task.document.id.as_str(),
            "restart it",
            "it loops",
            Risk::Operations,
            Stakes::default(),
            None,
        )
        .await
        .unwrap();
    let person = Service::new(&docs, &memory, &Git, &memory, Some("julius"), None);
    let amending = person
        .decline(
            &risky.document.id,
            risky.document.version,
            Verdict {
                note: None,
                amended: Some("restart the other".into()),
            },
        )
        .await
        .err()
        .unwrap();
    assert_eq!(
        amending.kind,
        pcx_module_api::ModuleErrorKind::InvalidArgument
    );
    let declined = person
        .decline(
            &risky.document.id,
            risky.document.version,
            Verdict {
                note: Some("it is busy".into()),
                amended: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(declined.data.declined_by.as_deref(), Some("julius"));
    assert_eq!(declined.data.decline_note.as_deref(), Some("it is busy"));
    assert!(person.decisions(None).await.unwrap().is_empty());
    let listed = agent
        .tasks(&on.document.id, None, None)
        .await
        .unwrap()
        .tasks;
    assert_eq!(listed[0].held_by, None, "it holds its task no more");
    assert!(
        memory
            .events
            .lock()
            .contains(&BoardEvent::DecisionDeclined {
                decision: risky.document.id.clone(),
                task: task.task.document.id.clone(),
                declined_by: "julius".into(),
                note: Some("it is busy".into()),
            })
    );
}

#[tokio::test]
async fn a_person_approves_an_amended_text_which_is_kept_recorded_and_said_on_the_bus() {
    let (docs, memory) = (documents(), Memory::default());
    let agent = Service::new(&docs, &memory, &Git, &memory, Some("agent"), None);
    let on = agent
        .create_board("Posts", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&agent, &on.document.id, "Reply", None).await;
    let risky = agent
        .decide(
            task.task.document.id.as_str(),
            "post: Great thread!",
            "a draft",
            Risk::Data,
            Stakes::default(),
            None,
        )
        .await
        .unwrap();
    let person = Service::new(&docs, &memory, &Git, &memory, Some("julius"), None);
    let approved = person
        .approve(
            &risky.document.id,
            risky.document.version,
            Verdict {
                note: None,
                amended: Some("Thanks, this helped.".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        approved.data.amended.as_deref(),
        Some("Thanks, this helped.")
    );
    let (_, record) = memory.decisions.lock().last().cloned().unwrap();
    assert_eq!(record.why, "Amended to: Thanks, this helped.");
    assert!(
        memory
            .events
            .lock()
            .contains(&BoardEvent::DecisionApproved {
                decision: risky.document.id.clone(),
                task: task.task.document.id.clone(),
                approved_by: "julius".into(),
                amended: Some("Thanks, this helped.".into()),
            })
    );
}

#[tokio::test]
async fn a_risky_decision_holds_its_task_until_a_person_approves_it() {
    let (docs, memory) = (documents(), Memory::default());
    let agent = Service::new(&docs, &memory, &Git, &memory, Some("agent"), None);
    let created = agent
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let task = agent
        .add_task(AddTaskRequest {
            board: created.document.id.clone(),
            title: "Clean up".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .task
        .task;

    let decision = agent
        .decide(
            &task.document.id,
            "drop the old table",
            "nothing reads it",
            Risk::Data,
            Stakes::default(),
            None,
        )
        .await
        .unwrap();
    let (session, record) = memory.decisions.lock()[0].clone();
    assert_eq!(session, created.data.session_id);
    assert_eq!(
        (record.task.as_str(), record.board.as_str()),
        ("Clean up", "Ops")
    );

    let held = agent
        .move_task(to(&task.document.id, task.document.version, "done"))
        .await
        .unwrap_err();
    assert_eq!(held.kind, ModuleErrorKind::FailedPrecondition);
    assert!(held.message.contains(&decision.document.id), "{held}");
    // Talking about it goes on.
    agent
        .comment(
            &task.document.id,
            Said {
                text: "is anything still reading it?",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap();
    agent
        .update_task(UpdateTaskRequest {
            task: task.document.id.clone(),
            version: task.document.version,
            text: Some("drop it after the backup".into()),
            ..Default::default()
        })
        .await
        .unwrap();

    let person = Service::new(&docs, &memory, &Git, &memory, Some("julius"), None);
    let approved = person
        .approve(
            &decision.document.id,
            decision.document.version,
            Verdict::default(),
        )
        .await
        .unwrap();
    assert_eq!(approved.data.approved_by.as_deref(), Some("julius"));
    let thread = person.thread(&task.document.id, &Whole::All).await.unwrap();
    assert_eq!(thread.comments.len(), 1);
    assert_eq!(
        thread.decisions[0].data.approved_by.as_deref(),
        Some("julius")
    );
    person
        .move_task(to(
            &task.document.id,
            thread.task.task.document.version,
            "done",
        ))
        .await
        .unwrap();
}

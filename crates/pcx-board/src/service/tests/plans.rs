// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Plans, dependencies, order, a task's assignee, canceling (W26) and
//! keys (W27).

use super::*;

use crate::domain::Stage;
use post_cortex_proto::board::{Progress, TaskIds};

#[tokio::test]
async fn a_plan_counts_its_tasks_and_a_task_waits_on_others() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let on = board
        .create_board("W24", columns(), vec![], None)
        .await
        .unwrap();
    let on = on.document.id.as_str();
    let plan = add(&board, on, "Board v2", None).await;
    let plan_id = plan.task.document.id.clone();
    let proto = add(&board, on, "proto", Some(&plan_id)).await;
    let view = add(&board, on, "view", Some(&plan_id)).await;
    // A plan's task is not a plan, and a plan has no plan.
    let nested = board
        .add_task(AddTaskRequest {
            board: on.into(),
            title: "deeper".into(),
            parent: Some(proto.task.document.id.clone()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(nested.kind, ModuleErrorKind::InvalidArgument);

    let waits = board
        .update_task(UpdateTaskRequest {
            task: view.task.document.id.clone(),
            version: view.task.document.version,
            depends_on: Some(TaskIds {
                tasks: vec![proto.task.document.id.clone()],
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!waits.standing.ready);
    let cycle = board
        .update_task(UpdateTaskRequest {
            task: proto.task.document.id.clone(),
            version: proto.task.document.version,
            depends_on: Some(TaskIds {
                tasks: vec![view.task.document.id.clone()],
            }),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(cycle.kind, ModuleErrorKind::InvalidArgument);
    assert!(cycle.message.contains("cycle"), "{cycle}");

    board
        .move_task(to(
            &proto.task.document.id,
            proto.task.document.version,
            "done",
        ))
        .await
        .unwrap();
    let listed = board.tasks(on, None, None).await.unwrap().tasks;
    let of = |id: &str| {
        listed
            .iter()
            .find(|p| p.task.document.id == id)
            .unwrap()
            .standing
            .clone()
    };
    assert_eq!(
        of(&plan_id).progress,
        Some(post_cortex_proto::board::Progress { done: 1, total: 2 })
    );
    assert!(of(&view.task.document.id).ready);
    assert_eq!(
        of(&proto.task.document.id).waited_on_by,
        [view.task.document.id.as_str()]
    );
    let plans = board.tasks(on, None, None).await.unwrap().plans;
    assert_eq!(
        plans
            .iter()
            .map(|p| p.task.document.id.as_str())
            .collect::<Vec<_>>(),
        [plan_id.as_str()]
    );
    let thread = board
        .thread(&view.task.document.id, &Whole::All)
        .await
        .unwrap();
    let ids = |placed: &[Placed]| -> Vec<String> {
        placed.iter().map(|p| p.task.document.id.clone()).collect()
    };
    assert_eq!(
        ids(&thread.related.waits_on),
        std::slice::from_ref(&proto.task.document.id)
    );
    assert_eq!(
        thread.related.plan.map(|p| p.task.document.id),
        Some(plan_id.clone())
    );
    assert_eq!(thread.related.plan_tasks.len(), 2);
    let of_plan = board.thread(&plan_id, &Whole::All).await.unwrap();
    assert_eq!(of_plan.related.plan_tasks.len(), 2, "a plan lists its own");
    // In the columns' order: todo first, done last.
    assert_eq!(
        listed.last().unwrap().task.document.id,
        proto.task.document.id
    );
}

#[tokio::test]
async fn a_move_places_the_task_before_another_and_in_another_plan() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let on = board
        .create_board("W24", columns(), vec![], None)
        .await
        .unwrap();
    let on = on.document.id.as_str();
    let first = add(&board, on, "first", None).await;
    let second = add(&board, on, "second", None).await;
    let plan = add(&board, on, "plan", None).await;
    let titles = |tasks: Vec<Placed>| -> Vec<String> {
        tasks.into_iter().map(|t| t.task.data.title).collect()
    };
    assert_eq!(
        titles(board.tasks(on, Some("todo"), None).await.unwrap().tasks),
        ["first", "second", "plan"]
    );
    let moved = board
        .move_task(MoveTaskRequest {
            before: Some(first.task.document.id.clone()),
            parent: Some(plan.task.document.id.clone()),
            ..to(
                &second.task.document.id,
                second.task.document.version,
                "todo",
            )
        })
        .await
        .unwrap();
    assert_eq!(
        moved.task.data.parent.as_deref(),
        Some(plan.task.document.id.as_str())
    );
    assert_eq!(
        titles(board.tasks(on, Some("todo"), None).await.unwrap().tasks),
        ["second", "first", "plan"]
    );
    let out = board
        .move_task(MoveTaskRequest {
            parent: Some(String::new()),
            ..to(
                &second.task.document.id,
                moved.task.document.version,
                "doing",
            )
        })
        .await
        .unwrap();
    assert_eq!(out.task.data.parent, None);
    let nowhere = board
        .move_task(MoveTaskRequest {
            before: Some(first.task.document.id.clone()),
            ..to(&out.task.document.id, out.task.document.version, "done")
        })
        .await
        .unwrap_err();
    assert_eq!(nowhere.kind, ModuleErrorKind::InvalidArgument);
}

#[tokio::test]
async fn an_empty_assignee_leaves_the_task_to_no_one() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let on = board
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let task = add(&board, &on.document.id, "Clean up", None).await.task;
    let given = board
        .update_task(UpdateTaskRequest {
            task: task.document.id.clone(),
            version: task.document.version,
            assignee: Some("dev".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .task;
    assert_eq!(given.data.assignee.as_deref(), Some("dev"));
    let freed = board
        .update_task(UpdateTaskRequest {
            task: task.document.id.clone(),
            version: given.document.version,
            assignee: Some(String::new()),
            ..Default::default()
        })
        .await
        .unwrap()
        .task;
    assert_eq!(freed.data.assignee, None);
}

#[tokio::test]
async fn a_canceled_task_is_kept_with_its_note_and_canceling_needs_close() {
    let (docs, memory) = (documents(), Memory::default());
    team(&docs).await;
    let ana = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let stages = vec![
        Stage::Open.into(),
        Stage::Done.into(),
        Stage::Canceled.into(),
    ];
    let columns = vec!["todo".into(), "done".into(), "canceled".into()];
    let on = ana
        .create_board("Ops", columns, stages, None)
        .await
        .unwrap();
    let plan = add(&ana, &on.document.id, "Launch", None).await;
    let task = add(
        &ana,
        &on.document.id,
        "Old idea",
        Some(&plan.task.document.id),
    )
    .await;
    let cancel = |version| MoveTaskRequest {
        note: Some("Superseded by the new launch".into()),
        ..to(&task.task.document.id, version, "canceled")
    };

    let bot = Service::new(&docs, &memory, &Git, &memory, Some("bot"), None);
    let refused = bot
        .move_task(cancel(task.task.document.version))
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ModuleErrorKind::Denied);
    let blank = MoveTaskRequest {
        note: Some(" ".into()),
        ..cancel(task.task.document.version)
    };
    let refused = ana.move_task(blank).await.unwrap_err();
    assert_eq!(refused.kind, ModuleErrorKind::InvalidArgument);

    let canceled = ana
        .move_task(cancel(task.task.document.version))
        .await
        .unwrap();
    assert_eq!(canceled.task.data.column, "canceled");
    let thread = ana
        .thread(&task.task.document.id, &Whole::All)
        .await
        .unwrap();
    assert_eq!(thread.comments.len(), 1, "a refused move writes no note");
    assert_eq!(
        thread.comments[0].comment.document.text,
        "Superseded by the new launch"
    );
    let of_plan = ana
        .thread(&plan.task.document.id, &Whole::All)
        .await
        .unwrap()
        .task;
    assert_eq!(
        of_plan.standing.progress,
        Some(Progress { done: 0, total: 0 }),
        "a canceled task counts in no plan"
    );

    let reopened = ana
        .move_task(to(
            &task.task.document.id,
            canceled.task.document.version,
            "todo",
        ))
        .await
        .unwrap();
    assert_eq!(reopened.task.data.column, "todo");
}

#[tokio::test]
async fn a_key_the_board_knows_answers_its_task_unchanged() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let on = board
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let keyed = |title: &str, key: &str| AddTaskRequest {
        board: on.document.id.clone(),
        title: title.into(),
        key: Some(key.into()),
        ..Default::default()
    };
    let first = board
        .add_task(keyed("Disk full", " group-1 "))
        .await
        .unwrap();
    assert!(!first.existing);
    assert_eq!(first.task.task.data.key, "group-1");
    let again = board
        .add_task(keyed("Disk full again", "group-1"))
        .await
        .unwrap();
    assert!(again.existing);
    assert_eq!(again.task.task.document.id, first.task.task.document.id);
    assert_eq!(
        again.task.task.data.title, "Disk full",
        "answered unchanged"
    );
    let other = board.add_task(keyed("Other", "group-2")).await.unwrap();
    assert!(!other.existing);
    let unkeyed = board.add_task(keyed("Blank key", "  ")).await.unwrap();
    assert_eq!(unkeyed.task.task.data.key, "");
    let long = board
        .add_task(keyed("Long", &"k".repeat(201)))
        .await
        .unwrap_err();
    assert_eq!(long.kind, ModuleErrorKind::InvalidArgument);
    assert_eq!(
        board
            .tasks(&on.document.id, None, None)
            .await
            .unwrap()
            .tasks
            .len(),
        3
    );
}

#[tokio::test]
async fn a_key_prefix_lists_only_its_tasks_with_their_own_comments() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let on = board
        .create_board("Ops", columns(), vec![], None)
        .await
        .unwrap();
    let keyed = |title: &str, key: &str| AddTaskRequest {
        board: on.document.id.clone(),
        title: title.into(),
        key: Some(key.into()),
        ..Default::default()
    };
    for (title, key) in [
        ("Disk 1", "am:abc:1"),
        ("Disk 2", "am:abc:2"),
        ("CPU", "am:def:1"),
    ] {
        let added = board.add_task(keyed(title, key)).await.unwrap();
        board
            .comment(
                &added.task.task.document.id,
                Said {
                    text: "Fires again.",
                    ..Said::default()
                },
            )
            .await
            .unwrap();
    }
    let listed = board
        .tasks(&on.document.id, None, Some("am:abc:"))
        .await
        .unwrap()
        .tasks;
    let seen: Vec<(&str, u32)> = listed
        .iter()
        .map(|p| (p.task.data.title.as_str(), p.comments))
        .collect();
    assert_eq!(seen, vec![("Disk 1", 1), ("Disk 2", 1)]);
}

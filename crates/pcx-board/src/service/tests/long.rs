// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A long task (owner 2026-12-03, docs/modules/board.md): comment heads,
//! its text changed in part, a correction, how many comments came after
//! its text, and its checklist.

use chrono::{TimeZone, Utc};
use post_cortex_proto::board::{CheckTaskRequest, Progress, TextEdit};

use super::*;

/// A board and a task on it saying `text` with `checks`, as (board id,
/// task).
async fn task_saying(board: &Service<'_>, text: &str, checks: &[&str]) -> (String, Item<Task>) {
    let created = board
        .create_board("Long", columns(), vec![], None)
        .await
        .unwrap();
    let task = board
        .add_task(AddTaskRequest {
            board: created.document.id.clone(),
            title: "Long".into(),
            text: text.into(),
            checks: checks.iter().map(ToString::to_string).collect(),
            ..Default::default()
        })
        .await
        .unwrap()
        .task
        .task;
    (created.document.id, task)
}

fn edit(old: &str, new: &str) -> TextEdit {
    TextEdit {
        old_text: old.into(),
        new_text: new.into(),
    }
}

/// A change of `task`'s text by `edits` from `version`.
fn edits(task: &str, version: u64, edits: Vec<TextEdit>) -> UpdateTaskRequest {
    UpdateTaskRequest {
        task: task.into(),
        version,
        edits,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_thread_answers_comment_heads_unless_asked_whole() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (_, task) = task_saying(&board, "the task", &[]).await;
    let id = task.document.id.as_str();
    let long = format!("Findings\n{}", "x".repeat(5000));
    let first = board
        .comment(
            id,
            Said {
                text: &long,
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    let second = board
        .comment(
            id,
            Said {
                text: "short",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    assert!(first.whole, "a new comment is answered whole");

    let heads = board.thread(id, &Whole::Named(Vec::new())).await.unwrap();
    assert_eq!(heads.comments.len(), 2);
    let head = &heads.comments[0];
    assert!(!head.whole);
    assert!(head.comment.document.text.is_empty(), "a head has no text");
    assert_eq!(head.comment.data.title, "Findings");
    assert_eq!(head.size, 5009);

    let named = board
        .thread(id, &Whole::Named(vec![second.comment.document.id.clone()]))
        .await
        .unwrap();
    assert!(!named.comments[0].whole);
    assert!(named.comments[1].whole);
    assert_eq!(named.comments[1].comment.document.text, "short");

    let all = board.thread(id, &Whole::All).await.unwrap();
    assert!(all.comments.iter().all(|c| c.whole));
    assert_eq!(all.comments[0].comment.document.text, long);

    let unknown = board
        .thread(id, &Whole::Named(vec!["nothing-of-it".into()]))
        .await
        .unwrap_err();
    assert_eq!(unknown.kind, ModuleErrorKind::NotFound);
}

#[tokio::test]
async fn a_text_changes_in_part_each_edit_found_once_or_nothing_changes() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (_, task) = task_saying(&board, "intro\nstate: open\nend aaa", &[]).await;
    let id = task.document.id.clone();

    let changed = board
        .update_task(edits(
            &id,
            1,
            vec![edit("state: open", "state: done"), edit("intro\n", "")],
        ))
        .await
        .unwrap();
    assert_eq!(
        (
            changed.task.document.text.as_str(),
            changed.text_size,
            changed.edits_applied
        ),
        ("", 19, 2),
        "a write answers short: the version, the size, the edits applied"
    );
    assert_eq!(changed.task.document.version, 2);
    let read = board.thread(&id, &Whole::All).await.unwrap();
    assert_eq!(read.task.task.document.text, "state: done\nend aaa");

    for (refused, why) in [
        (
            vec![edit("state: done", "x"), edit("missing", "y")],
            "not in it",
        ),
        (vec![edit("aa", "b")], "occurs twice, overlapping"),
        (vec![edit("", "b")], "an empty old text"),
    ] {
        let error = board.update_task(edits(&id, 2, refused)).await.unwrap_err();
        assert_eq!(error.kind, ModuleErrorKind::InvalidArgument, "{why}");
    }
    let both = board
        .update_task(UpdateTaskRequest {
            text: Some("whole".into()),
            ..edits(&id, 2, vec![edit("end", "x")])
        })
        .await
        .unwrap_err();
    assert_eq!(both.kind, ModuleErrorKind::InvalidArgument);
    let stale = board
        .update_task(edits(&id, 1, vec![edit("end", "x")]))
        .await
        .unwrap_err();
    assert_eq!(stale.kind, ModuleErrorKind::Conflict);

    let thread = board.thread(&id, &Whole::All).await.unwrap();
    assert_eq!(
        thread.task.task.document.version, 2,
        "a refused edit wrote nothing"
    );
}

#[tokio::test]
async fn a_correction_names_the_comments_it_corrects_and_keeps_them() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (board_id, task) = task_saying(&board, "the task", &[]).await;
    let id = task.document.id.as_str();
    let wrong = board
        .comment(
            id,
            Said {
                text: "it is verified",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    let wrong_id = wrong.comment.document.id.clone();
    let fixed = board
        .comment(
            id,
            Said {
                text: "it is NOT verified",
                key: None,
                answers: None,
                corrects: std::slice::from_ref(&wrong_id).to_vec(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    assert_eq!(fixed.comment.data.corrects, std::slice::from_ref(&wrong_id));

    let thread = board.thread(id, &Whole::Named(Vec::new())).await.unwrap();
    assert_eq!(thread.comments.len(), 2, "nothing is deleted");
    assert_eq!(
        thread.comments[0].corrected_by,
        std::slice::from_ref(&fixed.comment.document.id)
    );
    assert!(thread.comments[1].corrected_by.is_empty());

    let other = board
        .add_task(AddTaskRequest {
            board: board_id,
            title: "Other".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .task
        .task;
    let elsewhere = board
        .comment(
            &other.document.id,
            Said {
                text: "no",
                key: None,
                answers: None,
                corrects: vec![wrong_id],
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(
        elsewhere.kind,
        ModuleErrorKind::NotFound,
        "another task's comment"
    );
}

#[tokio::test]
async fn a_task_says_how_many_comments_came_after_its_text() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (board_id, task) = task_saying(&board, "plan", &[]).await;
    let id = task.document.id.clone();
    let since = |listing: Listing| listing.tasks[0].comments_since_text;
    assert_eq!(
        since(board.tasks(&board_id, None, None).await.unwrap()),
        Some(0)
    );

    for said in ["one", "two"] {
        board
            .comment(
                &id,
                Said {
                    text: said,
                    key: None,
                    answers: None,
                    corrects: Vec::new(),
                    attachments: Vec::new(),
                },
            )
            .await
            .unwrap();
    }
    assert_eq!(
        since(board.tasks(&board_id, None, None).await.unwrap()),
        Some(2)
    );

    let renamed = board
        .update_task(UpdateTaskRequest {
            task: id.clone(),
            version: 1,
            title: Some("Plan".into()),
            text: Some("plan".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        renamed.comments_since_text,
        Some(2),
        "the same text is not set again"
    );
    let rewritten = board
        .update_task(edits(&id, 2, vec![edit("plan", "plan v2")]))
        .await
        .unwrap();
    assert_eq!(rewritten.comments_since_text, Some(0));
    assert_eq!(rewritten.task.data.text_version, 3);
    let thread = board.thread(&id, &Whole::All).await.unwrap();
    assert_eq!(thread.text_set_at, thread.task.task.document.updated_at);
}

#[tokio::test]
async fn a_task_written_before_its_text_was_kept_is_filled_once() {
    let day = |d: u32| Utc.with_ymd_and_hms(2026, 11, d, 12, 0, 0).unwrap();
    let docs = documents().written_at(day(1));
    let memory = Memory::default();
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (board_id, task) = task_saying(&board, "old text", &[]).await;
    let id = task.document.id.clone();
    // As written before: no version of its text known.
    let typed = Typed::new(&docs, Kind::Task.document());
    let old = Task {
        text_version: 0,
        text_comments: 0,
        ..task.data.clone()
    };
    typed.change(&id, 1, &old, "old text").await.unwrap();

    let later = docs.as_author("bob").written_at(day(2));
    let bob = Service::new(&later, &memory, &Git, &memory, Some("bob"), None);
    bob.comment(
        &id,
        Said {
            text: "after it",
            key: None,
            answers: None,
            corrects: Vec::new(),
            attachments: Vec::new(),
        },
    )
    .await
    .unwrap();
    let renamed = Task {
        title: "Renamed".into(),
        ..old
    };
    typed.change(&id, 2, &renamed, "old text").await.unwrap();
    let since = |listing: Listing| listing.tasks[0].comments_since_text;
    assert_eq!(
        since(board.tasks(&board_id, None, None).await.unwrap()),
        None,
        "not known before the fill"
    );

    assert_eq!(board.fill_texts().await.unwrap(), 1);
    let filled = typed.get::<Task>(&id).await.unwrap();
    assert_eq!(
        (filled.data.text_version, filled.data.text_comments),
        (1, 0),
        "its earliest version with this text, and no comment before it"
    );
    assert_eq!(
        since(board.tasks(&board_id, None, None).await.unwrap()),
        Some(1)
    );
    assert_eq!(board.fill_texts().await.unwrap(), 0, "filled once");
}

#[tokio::test]
async fn a_checklist_is_checked_line_by_line() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (_, task) = task_saying(&board, "work", &["build", "test"]).await;
    let id = task.document.id.clone();
    let lines = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    let check = |version: u64| CheckTaskRequest {
        task: id.clone(),
        version,
        ..Default::default()
    };
    let progress = |done, total| Some(Progress { done, total });

    let checked = board
        .check_task(CheckTaskRequest {
            done: lines(&["1"]),
            ..check(1)
        })
        .await
        .unwrap();
    assert_eq!(checked.checklist, progress(1, 2));
    let first = &checked.task.data.checks[0];
    assert_eq!(
        (first.done, first.checked_by.as_deref(), first.checked_in),
        (true, Some("ana"), Some(2))
    );

    for refused in [
        CheckTaskRequest {
            done: lines(&["2"]),
            undone: lines(&["2"]),
            ..check(2)
        },
        CheckTaskRequest {
            done: lines(&["9"]),
            ..check(2)
        },
        CheckTaskRequest {
            add: lines(&[" "]),
            ..check(2)
        },
        check(2),
    ] {
        let error = board.check_task(refused).await.unwrap_err();
        assert_eq!(error.kind, ModuleErrorKind::InvalidArgument);
    }

    let changed = board
        .check_task(CheckTaskRequest {
            add: lines(&["ship"]),
            undone: lines(&["1"]),
            remove: lines(&["2"]),
            ..check(2)
        })
        .await
        .unwrap();
    let ids: Vec<&str> = changed
        .task
        .data
        .checks
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(ids, ["1", "3"]);
    assert_eq!(changed.checklist, progress(0, 2));
    assert!(
        changed
            .task
            .data
            .checks
            .iter()
            .all(|c| c.checked_in.is_none())
    );
    let read = board.thread(&id, &Whole::All).await.unwrap();
    assert_eq!(read.task.task.document.text, "work", "its text is kept");
}

mod comments;

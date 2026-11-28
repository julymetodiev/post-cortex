// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A board's listing reads the comments and decisions of its own board
//! (cf1763e8); one written before they named their board gets it at start.

use super::*;

/// A board named `name` and a task on it, as (board id, task id).
async fn board_with_task(board: &Service<'_>, name: &str) -> (String, String) {
    let created = board
        .create_board(name, columns(), vec![], None)
        .await
        .unwrap();
    let task = board
        .add_task(AddTaskRequest {
            board: created.document.id.clone(),
            title: format!("{name} task"),
            ..Default::default()
        })
        .await
        .unwrap()
        .task
        .task;
    (created.document.id, task.document.id)
}

/// How many comments the listing of `board_id` counts for its one task.
async fn counted(board: &Service<'_>, board_id: &str) -> u32 {
    board.tasks(board_id, None).await.unwrap().tasks[0].comments
}

#[tokio::test]
async fn a_listing_counts_its_boards_comments_and_an_old_one_once_filled() {
    let (docs, memory) = (documents(), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (ours, task) = board_with_task(&board, "Ours").await;
    let (theirs, other) = board_with_task(&board, "Theirs").await;

    let said = board
        .comment(&task, "first", None, Vec::new())
        .await
        .unwrap();
    assert_eq!(
        said.data.board, ours,
        "a new comment names its task's board"
    );
    board
        .comment(&other, "elsewhere", None, Vec::new())
        .await
        .unwrap();
    let decided = board
        .decide(
            &task,
            "ship it",
            "ready",
            Risk::None,
            Stakes::default(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        decided.data.board, ours,
        "a new decision names its task's board"
    );

    // Written before comments named their board: not listed until filled.
    let old = Comment {
        task: task.clone(),
        title: "old".into(),
        ..Comment::default()
    };
    Typed::new(&docs, Kind::Comment.document())
        .create(&old, "old")
        .await
        .unwrap();
    assert_eq!(counted(&board, &ours).await, 1);
    assert_eq!(
        counted(&board, &theirs).await,
        1,
        "another board's comment is not counted"
    );

    assert_eq!(board.fill_boards().await.unwrap(), 1);
    assert_eq!(counted(&board, &ours).await, 2);
    assert_eq!(counted(&board, &theirs).await, 1);
    assert_eq!(board.fill_boards().await.unwrap(), 0, "filled once");
}

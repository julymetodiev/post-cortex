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
    board.tasks(board_id, None, None).await.unwrap().tasks[0].comments
}

#[tokio::test]
async fn a_listing_counts_its_boards_comments_and_an_old_one_once_filled() {
    let (docs, memory) = (documents().as_author("ana"), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (ours, task) = board_with_task(&board, "Ours").await;
    let (theirs, other) = board_with_task(&board, "Theirs").await;

    let said = board
        .comment(
            &task,
            Said {
                text: "first",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    assert_eq!(
        said.comment.data.board, ours,
        "a new comment names its task's board"
    );
    board
        .comment(
            &other,
            Said {
                text: "elsewhere",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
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

    // Written before comments named their board: counted by its task all the
    // same, and filled once, as who wrote it.
    let old = Comment {
        task: task.clone(),
        title: "old".into(),
        ..Comment::default()
    };
    let comments = Typed::new(&docs, Kind::Comment.document());
    let old = comments.create(&old, "old").await.unwrap();
    assert_eq!(counted(&board, &ours).await, 2);
    assert_eq!(
        counted(&board, &theirs).await,
        1,
        "another board's comment is not counted"
    );

    let filler_docs = docs.as_author("board");
    let filler = Service::new(&filler_docs, &memory, &Git, &memory, Some("board"), None);
    assert_eq!(filler.fill_boards().await.unwrap(), 1);
    let filled = comments.get::<Comment>(&old.document.id).await.unwrap();
    assert_eq!(
        (
            filled.data.board.as_str(),
            filled.document.author.as_deref()
        ),
        (ours.as_str(), Some("ana")),
        "filled as who wrote it"
    );
    assert_eq!(counted(&board, &ours).await, 2);
    assert_eq!(counted(&board, &theirs).await, 1);
    assert_eq!(filler.fill_boards().await.unwrap(), 0, "filled once");
}

#[tokio::test]
async fn what_a_fill_wrote_as_the_board_is_given_back_to_its_author() {
    let (docs, memory) = (documents().as_author("ana"), Memory::default());
    let board = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (_, task) = board_with_task(&board, "Ours").await;
    let said = board
        .comment(
            &task,
            Said {
                text: "mine",
                ..Said::default()
            },
        )
        .await
        .unwrap()
        .comment
        .comment;
    // A fill before 0.7.24 wrote its version as the board.
    let filler_docs = docs.as_author("board");
    let comments = Typed::new(&filler_docs, Kind::Comment.document());
    comments
        .change(&said.document.id, 1, &said.data, "mine")
        .await
        .unwrap();

    let filler = Service::new(&filler_docs, &memory, &Git, &memory, Some("board"), None);
    assert_eq!(filler.fill_authors("board").await.unwrap(), 1);
    let given = comments.get::<Comment>(&said.document.id).await.unwrap();
    assert_eq!(
        (
            given.document.version,
            given.document.author.as_deref(),
            given.document.text.as_str()
        ),
        (3, Some("ana"), "mine")
    );
    assert_eq!(
        filler.fill_authors("board").await.unwrap(),
        0,
        "given back once"
    );
    // Its author edits it again.
    board
        .update_comment(&said.document.id, 3, "mine, edited")
        .await
        .unwrap();
}

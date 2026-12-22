// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A comment edited or deleted by its author, and added once by its key.

use super::*;

#[tokio::test]
async fn only_its_author_edits_a_comment_and_from_the_version_read() {
    let docs = documents().as_author("ana");
    let memory = Memory::default();
    let ana = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (_, task) = task_saying(&ana, "the task", &[]).await;
    let said = ana
        .comment(
            &task.document.id,
            Said {
                text: "it is verifed",
                key: None,
                answers: None,
                corrects: Vec::new(),
                attachments: Vec::new(),
            },
        )
        .await
        .unwrap()
        .comment;
    let id = said.comment.document.id.clone();

    let fixed = ana
        .update_comment(&id, 1, "It is verified\nby the e2e run")
        .await
        .unwrap();
    assert_eq!(
        (
            fixed.comment.document.version,
            fixed.comment.data.title.as_str()
        ),
        (2, "It is verified")
    );
    assert_eq!(
        fixed.comment.document.text,
        "It is verified\nby the e2e run"
    );

    let stale = ana.update_comment(&id, 1, "again").await.unwrap_err();
    assert_eq!(stale.kind, ModuleErrorKind::Conflict);
    let empty = ana.update_comment(&id, 2, "  ").await.unwrap_err();
    assert_eq!(empty.kind, ModuleErrorKind::InvalidArgument);
    let bob_docs = docs.as_author("bob");
    let bob = Service::new(&bob_docs, &memory, &Git, &memory, Some("bob"), None);
    let theirs = bob.update_comment(&id, 2, "mine now").await.unwrap_err();
    assert_eq!(theirs.kind, ModuleErrorKind::Denied);
}

#[tokio::test]
async fn a_key_the_task_knows_answers_its_comment_and_only_its_author_deletes_one() {
    let docs = documents().as_author("ana");
    let memory = Memory::default();
    let ana = Service::new(&docs, &memory, &Git, &memory, Some("ana"), None);
    let (board_id, task) = task_saying(&ana, "the task", &[]).await;
    let id = task.document.id.as_str();
    let keyed = |text, key: &str| Said {
        text,
        key: Some(key.to_string()),
        ..Said::default()
    };
    let first = ana
        .comment(id, keyed("Resolved.", " resolved:1 "))
        .await
        .unwrap();
    assert!(!first.existing);
    assert_eq!(first.comment.comment.data.key, "resolved:1");
    let again = ana
        .comment(id, keyed("Resolved again.", "resolved:1"))
        .await
        .unwrap();
    assert!(again.existing, "a retry leaves one comment");
    assert_eq!(
        (
            again.comment.comment.document.id.as_str(),
            again.comment.comment.document.text.as_str()
        ),
        (first.comment.comment.document.id.as_str(), "Resolved.")
    );
    let other = ana
        .comment(id, keyed("Fires again.", "firing:2"))
        .await
        .unwrap();
    assert!(!other.existing);
    let long = ana
        .comment(id, keyed("Long.", &"k".repeat(201)))
        .await
        .unwrap_err();
    assert_eq!(long.kind, ModuleErrorKind::InvalidArgument);
    let counted = |listing: Listing| listing.tasks[0].comments;
    assert_eq!(counted(ana.tasks(&board_id, None, None).await.unwrap()), 2);

    let gone = other.comment.comment.document.id;
    let bob_docs = docs.as_author("bob");
    let bob = Service::new(&bob_docs, &memory, &Git, &memory, Some("bob"), None);
    let theirs = bob.delete_comment(&gone, 1).await.unwrap_err();
    assert_eq!(theirs.kind, ModuleErrorKind::Denied);
    let stale = ana.delete_comment(&gone, 2).await.unwrap_err();
    assert_eq!(stale.kind, ModuleErrorKind::Conflict);
    let deleted = ana.delete_comment(&gone, 1).await.unwrap();
    assert_eq!(
        (deleted.id.as_str(), deleted.task.as_str()),
        (gone.as_str(), id)
    );
    assert_eq!(counted(ana.tasks(&board_id, None, None).await.unwrap()), 1);
    let twice = ana.delete_comment(&gone, 1).await.unwrap_err();
    assert_eq!(twice.kind, ModuleErrorKind::NotFound);
}

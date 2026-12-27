// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use super::*;
use post_cortex_core::core::card::CardScope;
use post_cortex_core::services::GetCardRequest;
use std::sync::Arc;

/// update_card stores the caller's author, else the default one.
#[tokio::test]
async fn card_author_defaults_to_the_caller() {
    let (memory, _dir) = crate::capabilities::test_support::rocksdb_memory().await;
    let memory = Arc::new(memory);
    let service = memory;
    let write = |version: u64, author: Option<&str>| {
        let mut body = serde_json::json!({
            "action": "update_card", "card": "user",
            "content": format!("v{}", version + 1), "expected_version": version,
        });
        if let Some(author) = author {
            body["author"] = serde_json::Value::String(author.to_string());
        }
        body
    };
    handle(
        &service,
        write(0, None),
        Some("claude-code".to_string()),
        None,
    )
    .await
    .unwrap();
    handle(
        &service,
        write(1, Some("julius")),
        Some("claude-code".to_string()),
        None,
    )
    .await
    .unwrap();

    let response = service
        .cards
        .get(GetCardRequest {
            scope: CardScope::User,
            history: 1,
        })
        .await
        .unwrap();
    let card = response.card.unwrap();
    assert_eq!(card.author.as_deref(), Some("julius"));
    assert_eq!(response.history[0].author.as_deref(), Some("claude-code"));
}

/// The user card of a call for a person is that person's: two persons and
/// the host each read and write their own (docs/memory.md, cards).
#[tokio::test]
async fn each_person_has_their_own_user_card() {
    let (memory, _dir) = crate::capabilities::test_support::rocksdb_memory().await;
    let (ana, bob) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    for (person, text) in [
        (Some(ana), "ana's"),
        (Some(bob), "bob's"),
        (None, "the host's"),
    ] {
        let body = serde_json::json!({
            "action": "update_card", "card": "user", "content": text, "expected_version": 0,
        });
        handle(&memory, body, None, person).await.unwrap();
    }
    for (person, text) in [
        (Some(ana), "ana's"),
        (Some(bob), "bob's"),
        (None, "the host's"),
    ] {
        let body = serde_json::json!({ "action": "get_card", "card": "user" });
        handle(&memory, body, None, person).await.unwrap();
        let card = memory
            .cards
            .get(GetCardRequest {
                scope: CardScope::user_of(person),
                history: 0,
            })
            .await
            .unwrap()
            .card
            .unwrap();
        assert_eq!(card.text, text);
    }
}

/// `card` without a value is the project card, so it needs workspace_id;
/// `user` is the user card without one. A typo in `role`, `kind` or `card`
/// is refused naming the argument.
#[tokio::test]
async fn card_role_and_kind_must_name_their_values() {
    let (memory, _dir) = crate::capabilities::test_support::rocksdb_memory().await;
    let session = memory.sessions.create(None, None).await.unwrap();
    let created = handle(
        &memory,
        serde_json::json!({ "action": "create", "name": "w", "description": "d" }),
        None,
        None,
    )
    .await
    .unwrap();
    let ws = created.data.unwrap()["workspace_id"]
        .as_str()
        .unwrap()
        .to_string();

    let err = handle(
        &memory,
        serde_json::json!({ "action": "get_card" }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.details.parameter.as_deref(), Some("workspace_id"));

    handle(
        &memory,
        serde_json::json!({ "action": "get_card", "card": "user" }),
        None,
        None,
    )
    .await
    .unwrap();

    let err = handle(
        &memory,
        serde_json::json!({ "action": "get_card", "card": "usre", "workspace_id": ws }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.details.parameter.as_deref(), Some("card"));

    let err = handle(
        &memory,
        serde_json::json!({
            "action": "add_session", "workspace_id": ws,
            "session_id": session.to_string(), "role": "admin",
        }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.details.parameter.as_deref(), Some("role"));

    let err = handle(
        &memory,
        serde_json::json!({
            "action": "dismiss_radar_item", "workspace_id": ws,
            "kind": "stale", "key": "x",
        }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(err.details.parameter.as_deref(), Some("kind"));
}

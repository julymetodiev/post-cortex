// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use super::*;
use crate::Memory;
use post_cortex_core::core::context_update::UpdateType;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

async fn memory() -> (Arc<Memory>, tempfile::TempDir) {
    let (memory, dir) = crate::capabilities::test_support::rocksdb_memory().await;
    (Arc::new(memory), dir)
}

fn item(name: &str, content: Value) -> Value {
    json!({
        "interaction_type": name,
        "content": content,
        "entities": [{"name": "cards", "entity_type": "concept"},
                     {"name": "sessions", "entity_type": "concept"}],
        "relations": [{"from_entity": "cards", "to_entity": "sessions",
                       "relation_type": "related_to", "context": "injected"}],
    })
}

fn params(session: Uuid, author: Option<&str>) -> serde_json::Value {
    let mut body = item(
        "decision_made",
        json!({"decision": "Use cards", "rationale": "always in front"}),
    );
    body["session_id"] = json!(session);
    if let Some(author) = author {
        body["author"] = serde_json::Value::String(author.to_string());
    }
    body
}

#[tokio::test]
async fn interaction_type_ignores_case_in_single_and_bulk_writes_and_dry_runs() {
    let (service, _dir) = memory().await;
    // Put the input spelling in the type-specific title field to verify
    // both the stored type and how the handler read the content map.
    let cases = [
        ("qa", UpdateType::QuestionAnswered, "question"),
        ("QA", UpdateType::QuestionAnswered, "question"),
        ("Decision_Made", UpdateType::DecisionMade, "decision"),
        ("PROBLEM_SOLVED", UpdateType::ProblemSolved, "problem"),
        ("Code_Change", UpdateType::CodeChanged, "file"),
        (
            "Requirement_Added",
            UpdateType::RequirementAdded,
            "requirement",
        ),
        ("CONCEPT_DEFINED", UpdateType::ConceptDefined, "concept"),
    ];
    let items: Vec<_> = cases
        .iter()
        .map(|(name, _, key)| item(name, json!({(*key): name})))
        .collect();
    for bulk in [false, true] {
        let sid = service.sessions.create(None, None).await.unwrap();
        let calls = if bulk {
            vec![json!({"updates": items})]
        } else {
            items.clone()
        };
        for dry_run in [true, false] {
            for mut call in calls.clone() {
                call["session_id"] = json!(sid);
                call["dry_run"] = json!(dry_run);
                let reply = handle(&service, call, None).await.unwrap();
                assert!(!reply.failed, "{}", reply.text);
            }
            let session = service.sessions.get(sid).await.unwrap();
            if dry_run {
                assert!(session.records().is_empty());
            } else {
                assert_eq!(session.records().len(), cases.len());
                for (record, (name, kind, _)) in session.records().iter().zip(&cases) {
                    assert_eq!(record.update_type, *kind, "{name}");
                    assert_eq!(record.content.title, *name, "{name}");
                }
            }
        }
    }
}

#[tokio::test]
async fn invalid_interaction_types_keep_error_order_and_bulk_atomicity() {
    let (service, _dir) = memory().await;
    let sid = service.sessions.create(None, None).await.unwrap();
    for name in ["not_a_type", "DecisionMade", "code_changed", " QA "] {
        let mut single = params(sid, None);
        single["interaction_type"] = json!(name);
        for dry_run in [true, false] {
            single["dry_run"] = json!(dry_run);
            let err = handle(&service, single.clone(), None).await.unwrap_err();
            assert_eq!(err.details.parameter.as_deref(), Some("interaction_type"));
            assert_eq!(err.details.received, Some(json!(name)));
        }
        // An invalid type takes precedence over missing content.
        single["content"] = Value::Null;
        let err = handle(&service, single, None).await.unwrap_err();
        assert_eq!(err.details.parameter.as_deref(), Some("interaction_type"));

        let mut batch = json!({"session_id": sid, "dry_run": true, "updates": [
            item("QA", json!({"question":"Why?"})),
            item(name, json!({"title":"Invalid"})),
        ]});
        let err = handle(&service, batch.clone(), None).await.unwrap_err();
        assert!(err.message.contains("updates[1]"), "{err:?}");
        assert_eq!(err.details.received, Some(json!(name)));
        batch["dry_run"] = json!(false);
        let reply = handle(&service, batch, None).await.unwrap();
        assert!(reply.failed);
        let data = reply.data.unwrap();
        assert_eq!(data["success_count"], 0);
        assert_eq!(data["results"][0]["index"], 0);
        assert!(
            data["results"][0]["error"]
                .as_str()
                .unwrap()
                .contains("not written")
        );
        assert_eq!(data["results"][1]["index"], 1);
        assert_eq!(
            data["results"][1]["error"],
            format!("Unknown interaction type: {name}")
        );
    }
    let session = service.sessions.get(sid).await.unwrap();
    assert!(session.records().is_empty());
}

/// The author is the caller's own name, else the MCP client's.
#[tokio::test]
async fn author_defaults_to_the_client_name() {
    let (service, _dir) = memory().await;
    let memory = service.clone();
    let sid = memory.sessions.create(None, None).await.unwrap();
    handle(&service, params(sid, None), Some("claude-code".to_string()))
        .await
        .unwrap();
    handle(
        &service,
        params(sid, Some("julius")),
        Some("claude-code".to_string()),
    )
    .await
    .unwrap();
    handle(&service, params(sid, None), None).await.unwrap();

    let session = memory.sessions.get(sid).await.unwrap();
    let authors: Vec<Option<&str>> = session
        .records()
        .iter()
        .map(|u| u.author.as_deref())
        .collect();
    assert_eq!(authors, [Some("claude-code"), Some("julius"), None]);
}

/// A dry run runs the same checks as a real write, through Records: a
/// relation to an undeclared entity (which the old dry run passed) and an
/// unknown session are refused, a valid write is accepted, and nothing is
/// stored in any case.
#[tokio::test]
async fn dry_run_validates_like_a_write_and_stores_nothing() {
    let (service, _dir) = memory().await;
    let sid = service.sessions.create(None, None).await.unwrap();
    let dry = |mut p: serde_json::Value| {
        p["dry_run"] = serde_json::Value::Bool(true);
        p
    };

    let mut dangling = params(sid, None);
    dangling["relations"][0]["to_entity"] = "nowhere".into();
    let err = handle(&service, dry(dangling), None).await.unwrap_err();
    assert!(err.message.contains("nowhere"), "{err:?}");

    let ghost = handle(&service, dry(params(Uuid::new_v4(), None)), None)
        .await
        .unwrap_err();
    assert!(ghost.message.contains("Session not found"), "{ghost:?}");

    handle(&service, dry(params(sid, None)), None)
        .await
        .unwrap();
    let mut batch = params(sid, None);
    let item = serde_json::json!({
        "interaction_type": batch["interaction_type"].clone(),
        "content": batch["content"].clone(),
        "entities": batch["entities"].clone(),
        "relations": batch["relations"].clone(),
    });
    batch["updates"] = serde_json::json!([item.clone(), item]);
    handle(&service, dry(batch.clone()), None).await.unwrap();
    batch["updates"][1]["relations"][0]["from_entity"] = "nowhere".into();
    let err = handle(&service, dry(batch), None).await.unwrap_err();
    assert!(err.message.contains("updates[1]"), "{err:?}");

    let session = service.sessions.get(sid).await.unwrap();
    assert!(session.records().is_empty(), "a dry run stores nothing");
}

#[test]
fn content_slots_prefer_type_keys_and_keep_other_details() {
    for (kind, title, description) in [
        (UpdateType::QuestionAnswered, "question", "answer"),
        (UpdateType::DecisionMade, "decision", "rationale"),
        (UpdateType::CodeChanged, "file_path", "changes"),
        (UpdateType::ProblemSolved, "problem", "solution"),
        (UpdateType::RequirementAdded, "requirement", "description"),
        (UpdateType::ConceptDefined, "concept", "definition"),
    ] {
        let mut fields = HashMap::from([
            ("title".into(), "fallback title".into()),
            ("description".into(), "fallback description".into()),
            ("note".into(), "extra".into()),
        ]);
        if kind == UpdateType::RequirementAdded {
            fields.insert("priority".into(), "high".into());
        }
        let fallback = content::build(kind, &fields);
        assert_eq!(fallback.title, "fallback title");
        assert_eq!(fallback.description, "fallback description");
        fields.insert(title.into(), "  chosen title ".into());
        fields.insert(description.into(), "chosen description".into());
        let result = content::build(kind, &fields);
        assert_eq!(result.title, "  chosen title ");
        assert_eq!(result.description, "chosen description");
        assert_eq!(result.details, ["note: extra"]);
    }
}

#[test]
fn code_change_skips_blank_aliases_and_excludes_all_description_keys() {
    let mut fields = HashMap::from([
        ("file_path".into(), " ".into()),
        ("file".into(), "src/a.rs".into()),
        ("description".into(), "fallback".into()),
    ]);
    let keys = ["changes", "diff", "change_type", "change"];
    for key in keys {
        fields.insert(key.into(), key.into());
    }
    for key in keys {
        let result = content::build(UpdateType::CodeChanged, &fields);
        assert_eq!(result.title, "src/a.rs");
        assert_eq!(result.description, key);
        assert_eq!(result.details, ["file_path:  "]);
        fields.insert(key.into(), "  ".into());
    }
    fields.remove("file");
    let result = content::build(UpdateType::CodeChanged, &fields);
    assert_eq!(result.title, "fallback");
    assert_eq!(result.description, "fallback");
}

#[tokio::test]
async fn published_examples_validate_singly_and_together_without_storing() {
    let catalog = crate::tools::catalog::ToolCatalog::build().unwrap();
    let tool = catalog
        .tools()
        .iter()
        .find(|t| t.name == "update_conversation_context")
        .unwrap();
    let (service, _dir) = memory().await;
    let sid = service.sessions.create(None, None).await.unwrap();
    let mut items = Vec::new();
    for mut example in tool.input_schema["examples"]
        .as_array()
        .unwrap()
        .iter()
        .cloned()
    {
        example["session_id"] = json!(sid);
        let reply = handle(&service, example.clone(), None).await.unwrap();
        assert_eq!(reply.data.unwrap()["stored"], false);
        let item = example.as_object_mut().unwrap();
        item.remove("session_id");
        item.remove("dry_run");
        items.push(example);
    }
    let mut batch = json!({"session_id": sid, "dry_run": true, "updates": items});
    let reply = handle(&service, batch.clone(), None).await.unwrap();
    let data = reply.data.unwrap();
    assert_eq!(data["records"], 6);
    assert_eq!(data["stored"], false);
    assert!(
        service
            .sessions
            .get(sid)
            .await
            .unwrap()
            .records()
            .is_empty()
    );

    let mut bad = items
        .iter()
        .find(|i| i["interaction_type"] == "decision_made")
        .unwrap()
        .clone();
    bad["content"] = json!({"question":"Q", "answer":"A"});
    batch["updates"] = json!([items[0], bad]);
    bad["session_id"] = json!(sid);
    bad["dry_run"] = json!(true);
    let err = handle(&service, bad, None).await.unwrap_err();
    assert!(
        err.message.contains("title and description are both empty"),
        "{err:?}"
    );
    let err = handle(&service, batch.clone(), None).await.unwrap_err();
    assert!(err.message.contains("updates[1]"), "{err:?}");
    batch["dry_run"] = json!(false);
    assert!(handle(&service, batch, None).await.unwrap().failed);
    let session = service.sessions.get(sid).await.unwrap();
    assert!(session.records().is_empty());
}

/// A code change's title is its `file_path`, else its `file`; when it
/// gives both, the other stays in the details, so the file view reads
/// every path it names (board task b22dfd96).
#[test]
fn a_code_change_keeps_every_file_it_names() {
    let content = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let both = content::build(
        UpdateType::CodeChanged,
        &content(&[
            ("file_path", "src/a.rs"),
            ("file", "src/b.rs"),
            ("changes", "x"),
        ]),
    );
    assert_eq!(both.title, "src/a.rs");
    assert_eq!(both.details, ["file: src/b.rs"]);
    let one = content::build(
        UpdateType::CodeChanged,
        &content(&[("file", "src/b.rs"), ("changes", "x")]),
    );
    assert_eq!(one.title, "src/b.rs");
    assert!(one.details.is_empty());
}

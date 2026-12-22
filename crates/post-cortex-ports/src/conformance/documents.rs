// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Documents: versions with optimistic concurrency and a fixed kind,
//! history, listing per workspace and kind, pages by kind and key,
//! deletion with every version, and imports.

use crate::conformance::{Case, CaseError};
use serde_json::{Value, json};
use uuid::Uuid;

use post_cortex_core::core::document::{
    Document, DocumentData, DocumentDraft, DocumentKey, DocumentKind,
};

use crate::conformance::at;
use crate::storage::{DocumentWrite, Stores};

mod pages;

use pages::paged;
pub use pages::{
    pages_by_kind_and_key_newest_first, pages_of_one_time_hold_only_their_latest_versions,
    unkeyed_documents_are_listed_until_keyed,
};

fn kind(name: &str) -> Result<DocumentKind, CaseError> {
    Ok(DocumentKind::new("board", name)?)
}

/// A message's data: its encoding has every byte value a store must keep.
fn data(title: &str) -> DocumentData {
    let mut bytes = title.as_bytes().to_vec();
    bytes.extend([0, 1, 127, 128, 255]);
    DocumentData::Message {
        type_name: "pcx.board.v1.Task".to_string(),
        bytes,
    }
}

/// Data written before W23, kept as JSON until the migration.
fn legacy(value: Value) -> DocumentData {
    match value {
        Value::Object(map) => DocumentData::Json(map),
        other => panic!("not an object: {other}"),
    }
}

fn draft(
    workspace_id: Uuid,
    id: Uuid,
    kind_name: &str,
    title: &str,
) -> Result<DocumentDraft, CaseError> {
    Ok(DocumentDraft {
        workspace_id,
        id,
        kind: kind(kind_name)?,
        data: data(title),
        title: title.to_string(),
        text: format!("{title} text"),
        author: Some("claude".into()),
        keys: Vec::new(),
    })
}

fn key(field: u32, value: u8) -> DocumentKey {
    DocumentKey::new(field, [value; 16])
}

fn keyed(draft: DocumentDraft, keys: &[DocumentKey]) -> DocumentDraft {
    DocumentDraft {
        keys: keys.to_vec(),
        ..draft
    }
}

fn written(write: DocumentWrite) -> Document {
    match write {
        DocumentWrite::Written(document) => document,
        DocumentWrite::Conflict(latest) => panic!("unexpected conflict, latest {latest:?}"),
    }
}

async fn put(stores: &Stores, draft: DocumentDraft, expected: u64) -> Result<Document, CaseError> {
    Ok(written(
        stores.documents.put_document(draft, expected).await?,
    ))
}

/// Every write is a new version; a write from a stale version is a
/// conflict carrying the latest; every version is read back as written.
pub async fn versions_and_conflicts(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    let docs = &stores.documents;
    assert_eq!(docs.get_document(ws, id, None).await?, None);

    let v1 = put(stores, draft(ws, id, "task", "one")?, 0).await?;
    assert_eq!((v1.version, v1.author.as_deref()), (1, Some("claude")));
    assert_eq!(v1.data, data("one"));
    let old = DocumentDraft {
        data: legacy(json!({"title": "old", "labels": ["a", 1, null], "nested": {"x": 1.5}})),
        ..draft(ws, Uuid::new_v4(), "task", "old")?
    };
    let kept = put(stores, old.clone(), 0).await?;
    assert_eq!(kept.data, old.data);

    match docs.put_document(draft(ws, id, "task", "late")?, 0).await? {
        DocumentWrite::Conflict(Some(latest)) => assert_eq!(latest, v1),
        other => panic!("expected a conflict, got {other:?}"),
    }

    let v2 = put(stores, draft(ws, id, "task", "two")?, 1).await?;
    assert_eq!(v2.version, 2);
    assert_eq!(docs.get_document(ws, id, None).await?, Some(v2.clone()));
    assert_eq!(docs.get_document(ws, id, Some(1)).await?, Some(v1.clone()));
    assert_eq!(docs.get_document(ws, id, Some(3)).await?, None);
    // The id is the workspace's: another workspace does not see it.
    assert_eq!(docs.get_document(Uuid::new_v4(), id, None).await?, None);

    let history = docs.document_history(ws, id, 10).await?;
    assert_eq!(history, vec![v2.clone(), v1], "newest first, all kept");
    assert_eq!(docs.document_history(ws, id, 1).await?, vec![v2]);
    Ok(())
}

/// A document keeps its kind: a write of another kind is a conflict.
pub async fn another_kind_is_a_conflict(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    let v1 = put(stores, draft(ws, id, "task", "one")?, 0).await?;
    match stores
        .documents
        .put_document(draft(ws, id, "comment", "other")?, 1)
        .await?
    {
        DocumentWrite::Conflict(Some(latest)) => assert_eq!(latest, v1),
        other => panic!("expected a conflict, got {other:?}"),
    }
    Ok(())
}

/// Of two writers racing from the same version, one wins and one gets the
/// conflict.
pub async fn one_of_two_racing_writers_wins(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    put(stores, draft(ws, id, "task", "v1")?, 0).await?;
    let (a, b) = futures::join!(
        stores
            .documents
            .put_document(draft(ws, id, "task", "a")?, 1),
        stores
            .documents
            .put_document(draft(ws, id, "task", "b")?, 1),
    );
    let results = [a?, b?];
    let wins = results
        .iter()
        .filter(|w| matches!(w, DocumentWrite::Written(_)))
        .count();
    assert_eq!(wins, 1, "{results:?}");
    let latest = stores.documents.get_document(ws, id, None).await?;
    assert_eq!(latest.map(|d| d.version), Some(2));
    Ok(())
}

fn ids(mut documents: Vec<Document>) -> Vec<(Uuid, u64)> {
    documents.sort_by_key(|d| d.id);
    documents.into_iter().map(|d| (d.id, d.version)).collect()
}

/// The latest version of each document of a workspace, of one kind or of
/// every kind.
pub async fn latest_documents_by_workspace_and_kind(stores: &Stores) -> Case {
    let (ws, other_ws) = (Uuid::new_v4(), Uuid::new_v4());
    let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    put(stores, draft(ws, a, "task", "a1")?, 0).await?;
    put(stores, draft(ws, a, "task", "a2")?, 1).await?;
    put(stores, draft(ws, b, "task", "b1")?, 0).await?;
    put(stores, draft(ws, c, "comment", "c1")?, 0).await?;
    put(stores, draft(other_ws, Uuid::new_v4(), "task", "x")?, 0).await?;

    let docs = &stores.documents;
    let mut tasks = vec![(a, 2), (b, 1)];
    tasks.sort();
    assert_eq!(
        ids(docs.latest_documents(ws, Some(&kind("task")?)).await?),
        tasks
    );
    let mut all = vec![(a, 2), (b, 1), (c, 1)];
    all.sort();
    assert_eq!(ids(docs.latest_documents(ws, None).await?), all);
    assert!(
        docs.latest_documents(ws, Some(&kind("decision")?))
            .await?
            .is_empty()
    );
    Ok(())
}

/// Deleting a document deletes every version; its id may then start again.
pub async fn delete_removes_every_version(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    put(stores, draft(ws, id, "task", "one")?, 0).await?;
    put(stores, draft(ws, id, "task", "two")?, 1).await?;
    let docs = &stores.documents;
    assert!(!docs.delete_document(Uuid::new_v4(), id).await?);
    assert!(docs.delete_document(ws, id).await?);
    assert!(!docs.delete_document(ws, id).await?);
    assert_eq!(docs.get_document(ws, id, None).await?, None);
    assert_eq!(docs.get_document(ws, id, Some(1)).await?, None);
    assert!(docs.document_history(ws, id, 10).await?.is_empty());
    assert!(docs.latest_documents(ws, None).await?.is_empty());
    let again = put(stores, draft(ws, id, "comment", "new")?, 0).await?;
    assert_eq!(again.version, 1);
    Ok(())
}

/// Deleting a workspace deletes its documents and their history.
pub async fn deleting_the_workspace_deletes_its_documents(stores: &Stores) -> Case {
    let ws = Uuid::new_v4();
    stores
        .workspaces
        .save_workspace_metadata(ws, "ws", &ws.to_string(), "", &[])
        .await?;
    let id = Uuid::new_v4();
    put(stores, draft(ws, id, "task", "one")?, 0).await?;
    let kept = put(
        stores,
        draft(Uuid::new_v4(), Uuid::new_v4(), "task", "x")?,
        0,
    )
    .await?;
    let (version, _) = draft(ws, Uuid::new_v4(), "task", "old")?.into_version(1, at(1));
    stores
        .documents
        .restore_document_versions(ws, version.id, vec![version], false, None)
        .await?;
    stores.workspaces.delete_workspace(ws).await?;
    let docs = &stores.documents;
    assert_eq!(paged(stores, ws, "task", &[], 10).await?, (vec![], vec![0]));
    assert!(docs.unkeyed_documents(ws).await?.is_empty());
    assert_eq!(docs.get_document(ws, id, None).await?, None);
    assert!(docs.document_history(ws, id, 10).await?.is_empty());
    assert!(docs.latest_documents(ws, None).await?.is_empty());
    assert_eq!(
        docs.get_document(kept.workspace_id, kept.id, None).await?,
        Some(kept)
    );
    Ok(())
}

/// An import stores versions as given; the highest is the latest; with
/// `replace` the stored versions go first.
pub async fn restore_keeps_the_versions(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    let version = |n: u64, title: &str| {
        let (mut document, _) = draft(ws, id, "task", title)?.into_version(n, at(n as i64));
        document.author = Some(format!("author {n}"));
        Ok::<_, CaseError>(document)
    };
    let docs = &stores.documents;
    docs.restore_document_versions(
        ws,
        id,
        vec![version(2, "two")?, version(1, "one")?],
        false,
        Some(vec![key(1, 2)]),
    )
    .await?;
    assert_eq!(
        docs.get_document(ws, id, None).await?,
        Some(version(2, "two")?)
    );
    assert_eq!(
        docs.document_history(ws, id, 10).await?,
        vec![version(2, "two")?, version(1, "one")?]
    );
    // The next write follows the restored latest.
    assert_eq!(
        put(stores, draft(ws, id, "task", "three")?, 2)
            .await?
            .version,
        3
    );

    docs.restore_document_versions(ws, id, vec![version(1, "only")?], true, None)
        .await?;
    assert_eq!(
        docs.document_history(ws, id, 10).await?,
        vec![version(1, "only")?]
    );
    assert_eq!(ids(docs.latest_documents(ws, None).await?), vec![(id, 1)]);
    Ok(())
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The documents of a page (docs/memory.md, document keys and pages). The
//! latest version's `document` row carries its inverted time and its keys
//! (`inv`, `keys`; [`crate::surrealdb_storage::document_index`]), held by
//! two indexes, `(workspace_id, latest, kind, inv)` and `(workspace_id,
//! latest, kind, keys.*, inv)`. A page's documents are one read of an index
//! from the cursor's time on (none: from the first), in order, one row more
//! than the page, sent in one query with the read of the page's places
//! (prod 2026-11-30, TiKV: a statement sent on its own costs 25-50 ms); what
//! that read does not return is read by its record id. A statement reads a
//! list of record ids one after another (prod 2026-11-30, TiKV: 100
//! documents in 250-1460 ms).
//!
//! The read has a limit, not an upper bound: SurrealDB 3.3.5 scans an index
//! with an upper bound on to the end of the kind and filters it (prod
//! 2026-11-30, TiKV: 44-127 ms for 100), and stops after a limit (21-41 ms,
//! 15-35 ms with a key). The limit is the page's and one, the cursor's own
//! document being read again: what the read does
//! not return (an unkeyed document in a page with keys, which has no `keys`;
//! rows of the index that are not the page's and push a member past the
//! limit: a document with the first key and not the others, documents at
//! the first place's time before the cursor; a version written since its
//! place was read) is rare, and its reads by record id are bounded by the
//! page.

use std::collections::{HashMap, HashSet};

use surrealdb::types::RecordId;
use uuid::Uuid;

use post_cortex_core::core::document::Document;
use post_cortex_ports::error::corrupt;
use post_cortex_ports::storage::LatestQuery;

use crate::document_order::inverted;
use crate::port_error::Result;
use crate::surrealdb_storage::SurrealDBStorage;
use crate::surrealdb_storage::document_index::Matched;
use crate::surrealdb_storage::documents::{DocumentRecord, row_key};
use crate::surrealdb_storage::limit::Limit;

/// The latest versions of a kind from an inverted time on, through
/// `(workspace_id, latest, kind, inv)`; its [`Limit`] follows.
const FROM: &str = "SELECT * OMIT id FROM document WHERE workspace_id = $workspace_id \
     AND latest = true AND kind = $kind AND inv >= $first ORDER BY inv";

/// The same with key `$key`, through `(workspace_id, latest, kind, keys.*,
/// inv)`: written `keys.* CONTAINS`, the one form both SurrealDB 3.3.5 and
/// the embedded 4.0.1 read through that index.
const KEYED_FROM: &str = "SELECT * OMIT id FROM document WHERE workspace_id = $workspace_id \
     AND latest = true AND kind = $kind AND keys.* CONTAINS $key \
     AND inv >= $first ORDER BY inv";

/// The index read of a page, sent with the read of its places
/// ([`SurrealDBStorage::matching`]): from the cursor's time on (none: from
/// the first), one row more than the page, since the cursor's own document
/// is read again.
pub struct PageRead {
    /// [`FROM`], or [`KEYED_FROM`] for a query with keys (its `$key` is the
    /// first key, the one `matching` starts from).
    pub statement: &'static str,
    /// `$first`.
    pub first: i64,
    /// Its limit.
    pub limit: Limit,
}

impl PageRead {
    /// The read of `query`'s page.
    ///
    /// # Errors
    /// A cursor whose time has no order.
    pub fn of(query: &LatestQuery<'_>) -> Result<Self> {
        let first = match &query.after {
            Some(cursor) => inverted(cursor.at, &cursor.id.to_string())?,
            None => 0,
        };
        Ok(Self {
            statement: if query.keys.is_empty() {
                FROM
            } else {
                KEYED_FROM
            },
            first,
            limit: Limit::of(query.limit.saturating_add(1)),
        })
    }
}

impl SurrealDBStorage {
    /// The documents of `page`, places of `query` in their order, in that
    /// order, from `rows`, what the page's index read answered. It holds
    /// others too (another key's, or a version written since): only the
    /// page's versions are kept, and a member it does not hold is read by
    /// its record id.
    pub async fn page_documents(
        &self,
        query: &LatestQuery<'_>,
        page: &[Matched],
        rows: Vec<DocumentRecord>,
    ) -> Result<Vec<Document>> {
        let members: HashSet<(Uuid, u64)> = page.iter().map(|(_, id, v)| (*id, *v)).collect();
        let mut found = HashMap::new();
        for row in rows {
            let document = row.into_document()?;
            if members.contains(&(document.id, document.version)) {
                found.insert(document.id, document);
            }
        }
        let missing: Vec<RecordId> = page
            .iter()
            .filter(|(_, id, _)| !found.contains_key(id))
            .map(|(_, id, version)| {
                RecordId::new("document", row_key(query.workspace_id, *id, *version))
            })
            .collect();
        if !missing.is_empty() {
            let rows: Vec<DocumentRecord> = self
                .records("SELECT * OMIT id FROM $records", missing)
                .await?;
            for row in rows {
                let document = row.into_document()?;
                found.insert(document.id, document);
            }
        }
        page.iter()
            .map(|(_, id, version)| {
                found.remove(id).ok_or_else(|| {
                    corrupt(
                        "document order",
                        row_key(query.workspace_id, *id, *version),
                        "names a version that is not stored",
                    )
                    .into()
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use post_cortex_core::core::document::{
        DocumentData, DocumentDraft, DocumentKey, DocumentKind,
    };
    use post_cortex_ports::storage::DocumentStore;

    use crate::surrealdb_storage::page_indexes::{IndexState, page_index_states};

    /// Wait until `index` of `document` is built: data version 6 builds it in
    /// the background, and the planner reads it only once it is ready.
    async fn built(storage: &SurrealDBStorage, index: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let states = page_index_states(&storage.db()).await.unwrap();
            match states.iter().find(|(name, _)| *name == index) {
                Some((_, IndexState::Ready)) => return,
                Some((_, IndexState::Building { .. })) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "{index} not built after 30 s: {states:?}"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                _ => panic!("{index} is not being built: {states:?}"),
            }
        }
    }

    /// Each read is one scan of its index from the first place, in its
    /// order, with no filter and no sort, and stops at the limit.
    #[tokio::test]
    async fn a_page_is_one_read_of_its_index() {
        let storage = SurrealDBStorage::new("mem://", None, None, None, None)
            .await
            .unwrap();
        let ws = Uuid::new_v4();
        let kind: DocumentKind = "board/task".parse().unwrap();
        let key = DocumentKey::new(1, [7; 16]);
        for _ in 0..3 {
            let draft = DocumentDraft {
                workspace_id: ws,
                id: Uuid::new_v4(),
                kind: kind.clone(),
                data: DocumentData::Message {
                    type_name: "pcx.board.v1.Task".into(),
                    bytes: vec![10, 1, b'a'],
                },
                title: "t".into(),
                text: String::new(),
                author: None,
                keys: vec![key],
            };
            storage.put_document(draft, 0).await.unwrap();
        }
        for (statement, index) in [
            (FROM, "idx_document_page"),
            (KEYED_FROM, "idx_document_page_key"),
        ] {
            built(&storage, index).await;
            let statement = format!("{statement} {}", Limit::of(2).clause());
            let mut response = storage
                .db()
                .query(format!("{statement} EXPLAIN; {statement}"))
                .bind(("workspace_id", ws.to_string()))
                .bind(("kind", kind.to_string()))
                .bind(("key", key.to_string()))
                .bind(("first", 0_i64))
                .bind(("limit", Limit::of(2).rows()))
                .await
                .unwrap()
                .check()
                .unwrap();
            let plan: surrealdb::types::Value = response.take(0).unwrap();
            let plan = plan.into_json_value().to_string();
            assert_eq!(
                plan.matches("\"operator\":\"IndexScan\"").count(),
                1,
                "{plan}"
            );
            assert!(plan.contains(&format!("\"index\":\"{index}\"")), "{plan}");
            assert!(plan.contains("MoreThanEqual 0"), "{plan}");
            assert!(!plan.contains("Filter") && !plan.contains("Sort"), "{plan}");
            let rows: Vec<DocumentRecord> = response.take(1).unwrap();
            assert_eq!(rows.len(), 2);
        }
    }
}

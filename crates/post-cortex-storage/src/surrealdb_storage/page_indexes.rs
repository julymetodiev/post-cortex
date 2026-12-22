// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The two indexes a page reads its documents through (docs/memory.md,
//! document keys and pages; [`crate::surrealdb_storage::document_page`]):
//! their definitions, which data version 6 builds in the background, and
//! their state at start. A build that ends badly stays so until someone runs
//! `REBUILD INDEX`; pages are then read through another index, as slowly as
//! before them, so the start warns about it and does not rebuild: the cause
//! of the failure is unknown, an operator's decision. A build that only
//! stopped (the database restarted during it) is another matter: nothing
//! failed, and the start has it started again ([`report_page_indexes`]).

use std::time::{Duration, Instant};

use surrealdb::Surreal;
use surrealdb::engine::any::Any;
use surrealdb::types::SurrealValue;
use tracing::{debug, warn};

use crate::port_error::Result;

/// An index of `document` a page reads through.
pub struct PageIndex {
    /// Its name.
    pub name: &'static str,
    /// The fields it holds, as `DEFINE INDEX` names them.
    fields: &'static str,
}

impl PageIndex {
    /// Its definition, built in the background with `CONCURRENTLY`, in
    /// place with nothing.
    pub fn define(&self, build: &str) -> String {
        format!(
            "DEFINE INDEX IF NOT EXISTS {} ON document FIELDS {} {build};",
            self.name, self.fields
        )
    }
}

/// The page indexes: by time, and by key and time.
pub const PAGE_INDEXES: [PageIndex; 2] = [
    PageIndex {
        name: "idx_document_page",
        fields: "workspace_id, latest, kind, inv",
    },
    PageIndex {
        name: "idx_document_page_key",
        fields: "workspace_id, latest, kind, keys.*, inv",
    },
];

/// The state of a page index.
#[derive(Debug)]
pub enum IndexState {
    /// Built: the planner reads it.
    Ready,
    /// Being built (`started`, `cleaning`, `indexing`): the planner reads
    /// another index meanwhile.
    Building {
        /// The status `INFO FOR INDEX` reports.
        status: String,
        /// The rows it counts as built so far.
        built: i64,
    },
    /// Its build ended without it (`error`, `aborted`), with the engine's
    /// message if it gives one.
    Failed {
        /// The status `INFO FOR INDEX` reports.
        status: String,
        /// The engine's message.
        error: Option<String>,
    },
    /// Not defined.
    Missing,
    /// A status this build does not know.
    Unknown(String),
    /// `INFO FOR INDEX` answered nothing.
    Unanswered,
    /// `INFO FOR INDEX` failed, or answered what does not parse.
    Unreadable(surrealdb::Error),
}

/// What `INFO FOR INDEX` answers.
#[derive(SurrealValue)]
struct IndexInfo {
    building: Building,
}

/// Its `building` part: the fields read here.
#[derive(SurrealValue)]
struct Building {
    status: String,
    error: Option<String>,
    /// The rows built from the table as it was when the build began.
    initial: Option<i64>,
    /// The rows written since, waiting for it.
    pending: Option<i64>,
}

/// The state of each page index, in [`PAGE_INDEXES`]' order: one query.
pub async fn page_index_states(db: &Surreal<Any>) -> Result<Vec<(&'static str, IndexState)>> {
    let [page, keyed] = &PAGE_INDEXES;
    let mut response = db
        .query(format!(
            "RETURN object::keys((INFO FOR TABLE document).indexes); \
             INFO FOR INDEX {} ON document; INFO FOR INDEX {} ON document;",
            page.name, keyed.name
        ))
        .await?;
    let defined: Vec<String> = response.take(0)?;
    let mut states = Vec::new();
    for (statement, index) in PAGE_INDEXES.iter().enumerate() {
        let state = if !defined.iter().any(|name| name == index.name) {
            IndexState::Missing
        } else {
            match response.take::<Option<IndexInfo>>(statement + 1) {
                Ok(Some(info)) => state_of(info.building),
                Ok(None) => IndexState::Unanswered,
                Err(e) => IndexState::Unreadable(e),
            }
        };
        states.push((index.name, state));
    }
    Ok(states)
}

fn state_of(building: Building) -> IndexState {
    match building.status.as_str() {
        "ready" => IndexState::Ready,
        "started" | "cleaning" | "indexing" => IndexState::Building {
            status: building.status,
            built: building.initial.unwrap_or(0) + building.pending.unwrap_or(0),
        },
        "error" | "aborted" => IndexState::Failed {
            status: building.status,
            error: building.error,
        },
        _ => IndexState::Unknown(building.status),
    }
}

/// How a build that stopped is told from one that runs.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// How often a build's count is read.
    pub look_every: Duration,
    /// A build whose count stayed the same this long is taken for stopped.
    pub stalled_after: Duration,
}

/// Looked at every 10 s; stopped after 2 minutes without a row more (a
/// rebuild's cleaning of the old entries showed none for 16 s over 300 000
/// rows, 2026-11-30).
pub const PATIENCE: Patience = Patience {
    look_every: Duration::from_secs(10),
    stalled_after: Duration::from_secs(120),
};

/// The count of a build as last seen, and since when it is that.
struct Progress {
    built: i64,
    since: Instant,
}

impl Progress {
    /// Whether the build, now at `built`, made no progress for
    /// `stalled_after`; a count that moved starts the wait again.
    fn stalled(&mut self, built: i64, now: Instant, stalled_after: Duration) -> bool {
        if built != self.built {
            *self = Self { built, since: now };
        }
        now.duration_since(self.since) >= stalled_after
    }
}

/// Watch the build of page index `index` of database `name` until it is
/// ready, and start it again when it stopped. SurrealDB 3.3 does not go on
/// with a build its restart cut: the index stays `indexing`, with the same
/// count, for good, and pages are read through another index. Whether a
/// build runs is told by its count, which every node of the database reads
/// the same, never by a refused rebuild: a node refuses one only while the
/// build runs in itself (prod 2026-11-30).
async fn rebuild_when_stalled(db: Surreal<Any>, name: String, index: &'static str, by: Patience) {
    let mut progress: Option<Progress> = None;
    loop {
        let state = match page_index_states(&db).await {
            Ok(states) => states.into_iter().find(|(known, _)| *known == index),
            Err(e) => {
                warn!(database = %name, index, error = %e,
                    "SurrealDB: the build of page index {index} is no longer watched: its state did not read");
                return;
            }
        };
        let Some((_, IndexState::Building { built, .. })) = state else {
            debug!(database = %name, index, state = ?state, "SurrealDB: page index no longer building");
            return;
        };
        let now = Instant::now();
        let seen = progress.get_or_insert(Progress { built, since: now });
        if seen.stalled(built, now, by.stalled_after) {
            warn!(database = %name, index, built,
                "SurrealDB: the build of page index {index} stopped at {built} rows; it is started again");
            let rebuilt = db
                .query(format!("REBUILD INDEX {index} ON document CONCURRENTLY;"))
                .await
                .and_then(surrealdb::IndexedResults::check);
            if let Err(e) = rebuilt {
                warn!(database = %name, index, error = %e,
                    "SurrealDB: page index {index} was not started again");
            }
            progress = None;
        }
        tokio::time::sleep(by.look_every).await;
    }
}

/// Warn about each page index of database `name` that is missing, whose
/// build ended badly, or whose state does not read, and watch one that is
/// being built ([`rebuild_when_stalled`]). Never fails the start.
pub async fn report_page_indexes(db: &Surreal<Any>, name: &str) {
    let states = match page_index_states(db).await {
        Ok(states) => states,
        Err(e) => {
            warn!(
                database = %name,
                error = %e,
                "SurrealDB: the state of the page indexes did not read; pages may be read \
                 through another index"
            );
            return;
        }
    };
    for (index, state) in states {
        match state {
            IndexState::Ready => {}
            IndexState::Building { status, built } => {
                debug!(database = %name, index, status = %status, built, "SurrealDB: page index building");
                tokio::spawn(rebuild_when_stalled(
                    db.clone(),
                    name.to_string(),
                    index,
                    PATIENCE,
                ));
            }
            IndexState::Failed { status, error } => warn!(
                database = %name,
                index,
                status = %status,
                error = error.as_deref().unwrap_or("none given"),
                "SurrealDB: the build of page index {index} ended {status}; pages are read \
                 through another index until `REBUILD INDEX {index} ON document` is run"
            ),
            IndexState::Missing => warn!(
                database = %name,
                index,
                "SurrealDB: page index {index} is missing at data version 6; pages are read \
                 through another index until it is defined again"
            ),
            IndexState::Unknown(status) => warn!(
                database = %name,
                index,
                status = %status,
                "SurrealDB: page index {index} reports a status this build does not know; \
                 if it is not built, pages are read through another index until \
                 `REBUILD INDEX {index} ON document` is run"
            ),
            IndexState::Unanswered => warn!(
                database = %name,
                index,
                "SurrealDB: INFO FOR INDEX {index} answered nothing; pages may be read \
                 through another index until `REBUILD INDEX {index} ON document` is run"
            ),
            IndexState::Unreadable(e) => warn!(
                database = %name,
                index,
                error = %e,
                "SurrealDB: the state of page index {index} did not read; pages may be read \
                 through another index until `REBUILD INDEX {index} ON document` is run"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surrealdb_storage::SurrealDBStorage;

    /// The states of a fresh store's page indexes.
    async fn states(storage: &SurrealDBStorage) -> Vec<(&'static str, IndexState)> {
        page_index_states(&storage.db()).await.unwrap()
    }

    /// A build whose count stays the same is stopped once it has for the
    /// time given; a count that moves starts the wait again.
    #[test]
    fn a_build_without_progress_is_stopped_after_the_wait() {
        let wait = Duration::from_secs(120);
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut progress = Progress {
            built: 10_266,
            since: start,
        };
        assert!(!progress.stalled(10_266, at(119), wait));
        assert!(progress.stalled(10_266, at(120), wait));
        assert!(!progress.stalled(21_032, at(130), wait), "it moved");
        assert!(!progress.stalled(21_032, at(249), wait));
        assert!(progress.stalled(21_032, at(250), wait));
    }

    /// The watch of an index that is ready ends at once and changes nothing.
    /// (The embedded engine cannot be restarted during a build: the build a
    /// restart cut, and its rebuild, were tried on a server, 2026-11-30.)
    #[tokio::test]
    async fn the_watch_of_a_ready_index_ends_at_once() {
        let storage = SurrealDBStorage::new("mem://", None, None, None, None)
            .await
            .unwrap();
        let quick = Patience {
            look_every: Duration::from_millis(5),
            stalled_after: Duration::from_millis(5),
        };
        tokio::time::timeout(
            Duration::from_secs(5),
            rebuild_when_stalled(
                storage.db().as_ref().clone(),
                "t".into(),
                "idx_document_page",
                quick,
            ),
        )
        .await
        .expect("a ready index ends its watch at once");
        assert!(
            states(&storage)
                .await
                .iter()
                .all(|(_, s)| matches!(s, IndexState::Ready))
        );
    }

    /// A fresh store's page indexes are ready; one removed is missing.
    #[tokio::test]
    async fn a_missing_page_index_is_reported() {
        let storage = SurrealDBStorage::new("mem://", None, None, None, None)
            .await
            .unwrap();
        let ready = states(&storage).await;
        assert!(
            ready.iter().all(|(_, s)| matches!(s, IndexState::Ready)),
            "{ready:?}"
        );
        storage
            .db()
            .query("REMOVE INDEX idx_document_page_key ON document;")
            .await
            .unwrap()
            .check()
            .unwrap();
        let after = states(&storage).await;
        assert!(
            matches!(
                after.as_slice(),
                [
                    ("idx_document_page", IndexState::Ready),
                    ("idx_document_page_key", IndexState::Missing)
                ]
            ),
            "{after:?}"
        );
    }

    /// A build that fails (a unique index over two equal values, the one
    /// failure the embedded engine gives at will) reads as failed, with the
    /// engine's message.
    #[tokio::test]
    async fn a_failed_page_index_build_is_reported() {
        let storage = SurrealDBStorage::new("mem://", None, None, None, None)
            .await
            .unwrap();
        storage
            .db()
            .query(
                "FOR $id IN ['a', 'b'] { CREATE type::record('document', $id) CONTENT { \
                     workspace_id: 'w', doc_id: $id, kind: 'k', version: 1, data: '', \
                     title: '', text: '', updated_at: '', latest: true } }; \
                 REMOVE INDEX idx_document_page ON document; \
                 DEFINE INDEX idx_document_page ON document FIELDS workspace_id UNIQUE CONCURRENTLY;",
            )
            .await
            .unwrap()
            .check()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let now = states(&storage).await;
            match now.first() {
                Some((_, IndexState::Building { .. })) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "still building after 30 s"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                Some((_, IndexState::Failed { status, error })) => {
                    assert_eq!(status, "error");
                    assert!(error.is_some(), "{now:?}");
                    return;
                }
                _ => panic!("{now:?}"),
            }
        }
    }
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What the operations of the table do to memory and the fields that
//! scope them: the effects and scopes its rows name.

use crate::tools::operations::{Count, Counter, Effect, RERANKED, Rerank, ScopeFields, Tally};

/// Reads only.
pub const READ: Effect = Effect::Read;

/// A search that never reranks.
pub const SEARCH: Effect = Effect::Search { rerank: None };

/// A search whose `mode` decides the reranker.
pub const SEARCH_RERANKS: Effect = Effect::Search {
    rerank: Some(Rerank {
        field: "mode",
        values: &["local", "accurate"],
        fallback: "fast",
        answered: RERANKED,
        withheld: "rerank_withheld",
    }),
};

/// A view search whose `mode` decides the reranker.
pub const VIEW_SEARCH: Effect = Effect::Search {
    rerank: Some(Rerank {
        field: "mode",
        values: &["SEARCH_MODE_LOCAL", "SEARCH_MODE_ACCURATE"],
        fallback: "SEARCH_MODE_FAST",
        answered: RERANKED,
        withheld: "rerank_withheld",
    }),
};

/// A committed import adds the records, workspaces and messages its answer
/// counts; a preview writes nothing.
pub const IMPORT: Effect = Effect::Write {
    counts: &[
        tally(Counter::Records, Count::Answer("updates_imported")),
        tally(Counter::Workspaces, Count::Answer("workspaces_imported")),
        tally(Counter::Messages, Count::Answer("messages_imported")),
    ],
    commit: Some("settings.commit"),
};

/// A started import adds what its staged preview counts (the archive's
/// records, workspaces and messages after its filters), which its job
/// carries in `result` until it ends (docs/memory.md, transfer jobs).
pub const IMPORT_START: Effect = write(&[
    tally(Counter::Records, Count::Answer("result.updates")),
    tally(Counter::Workspaces, Count::Answer("result.workspaces")),
    tally(Counter::Messages, Count::Answer("result.messages")),
]);

pub const fn tally(counter: Counter, by: Count) -> Tally {
    Tally { counter, by }
}

/// A put of a blob adds the bytes its answer says it wrote (owner
/// 2026-12-13: the cloud's storage counts them).
pub const BLOB_BYTES: &[Tally] = &[tally(Counter::BlobBytes, Count::Answer("stored_bytes"))];

pub const fn write(counts: &'static [Tally]) -> Effect {
    Effect::Write {
        counts,
        commit: None,
    }
}

pub const fn delete(counts: &'static [Tally]) -> Effect {
    Effect::Delete { counts }
}

pub const fn scope(
    sessions: &'static [&'static str],
    workspaces: &'static [&'static str],
) -> ScopeFields {
    ScopeFields {
        sessions,
        workspaces,
    }
}

/// The whole instance.
pub const NONE: ScopeFields = scope(&[], &[]);
pub const SESSION: ScopeFields = scope(&["session_id"], &[]);
pub const WORKSPACE: ScopeFields = scope(&[], &["workspace_id"]);
pub const SESSION_WORKSPACE: ScopeFields = scope(&["session_id"], &["workspace_id"]);
/// A project key placed in a workspace (or the whole instance).
pub const PROJECT: ScopeFields = scope(&[], &["workspace"]);
pub const EXPORT: ScopeFields = scope(&["session_ids"], &["workspace_id"]);
/// The scope of a hook event's envelope (`pcx.module.v1`).
pub const ENVELOPE: ScopeFields = scope(&["scope.session_id"], &["scope.workspace_id"]);
/// The `scope` message of a `pcx.views.v1` request.
pub const VIEW_SCOPE: ScopeFields = scope(&["scope.session_id"], &["scope.workspace_id"]);
/// A record list: the view scope, or one session of it.
pub const RECORDS_SCOPE: ScopeFields =
    scope(&["scope.session_id", "session_id"], &["scope.workspace_id"]);

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Transfer jobs (docs/memory.md, transfer jobs): an export or an import
//! run as a job of a memory instance, one at a time, to its end whatever
//! happens to the call that started it. Plain data: what a job is, where
//! it is, and what it left (an export's file, an import's result), as the
//! `TransferStore` port keeps them.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::archive::{
    ArchiveHeader, ArchiveSize, CompressionType, ExportScope, ImportPreview, ImportResult,
};

/// What a transfer job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferKind {
    /// An export into a file kept 24 hours.
    Export,
    /// An import of a staged archive.
    Import,
}

/// How far a pass of a job is: `done` of `total` sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Sessions counted or written so far.
    pub done: usize,
    /// Of all the sessions.
    pub total: usize,
}

/// Where a transfer job is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    /// Waiting for the job before it.
    Queued,
    /// An export counting its sessions.
    Counting(Progress),
    /// Writing: an export its archive, an import the stores.
    Writing(Progress),
    /// An import bringing memory in step and embedding imported messages.
    Settling,
    /// Ended well, with what it left.
    Done(Box<TransferOutcome>),
    /// Ended with an error: its message.
    Failed(String),
}

impl TransferState {
    /// It ended (done or failed).
    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_))
    }
}

/// What a done job left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferOutcome {
    /// An export's file.
    Exported(ExportFile),
    /// An import's preview (with the import's settings) and result.
    Imported(ImportReport),
}

/// What an export's archive holds and its size.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSummary {
    /// The archive's format version.
    pub format_version: String,
    /// Sessions.
    pub sessions: usize,
    /// Workspaces.
    pub workspaces: usize,
    /// Records.
    pub updates: usize,
    /// Checkpoints.
    pub checkpoints: usize,
    /// Vectors.
    pub embeddings: usize,
    /// Captured messages.
    pub messages: usize,
    /// Card versions.
    pub cards: usize,
    /// Document versions.
    pub documents: usize,
    /// Bytes written (after compression).
    pub total_bytes: u64,
    /// Its compression.
    pub compression: CompressionType,
}

impl ExportSummary {
    /// The summary of an archive with `header`, written as `size`.
    pub fn of(header: &ArchiveHeader, size: ArchiveSize) -> Self {
        let counts = &header.metadata;
        Self {
            format_version: header.format_version.clone(),
            sessions: counts.session_count,
            workspaces: counts.workspace_count,
            updates: counts.update_count,
            checkpoints: counts.checkpoint_count,
            embeddings: counts.embedding_count,
            messages: counts.message_count,
            cards: counts.card_count,
            documents: counts.document_count,
            total_bytes: size.written_bytes,
            compression: counts.compression,
        }
    }
}

/// A done export's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportFile {
    /// Its file name, `post-cortex-<scope>-<UTC time>.json[.gz|.zst]`.
    pub filename: String,
    /// What it holds and its size.
    pub summary: ExportSummary,
    /// Until when it is kept.
    pub expires_at: DateTime<Utc>,
}

/// A done import: what the archive held, compared with the target under the
/// import's settings, and what was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    /// The preview pass, before anything was written.
    pub preview: ImportPreview,
    /// What was written.
    pub result: ImportResult,
}

/// An export or an import running as a job of a memory instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferJob {
    /// Its id.
    pub id: Uuid,
    /// Export or import.
    pub kind: TransferKind,
    /// What it covers (an import: the archive's).
    pub scope: ExportScope,
    /// The person it is for (`x-pcx-person`); none: a call for no person
    /// (a local daemon, a key's agent).
    pub person: Option<Uuid>,
    /// When it was started.
    pub started_at: DateTime<Utc>,
    /// When it ended.
    pub finished_at: Option<DateTime<Utc>>,
    /// Where it is.
    pub state: TransferState,
    /// An import's staged preview (what the archive holds) until it ends,
    /// which a gateway counts as the import's writes; none for an export.
    pub preview: Option<ImportPreview>,
}

/// An uploaded archive kept, with its preview, until it is imported or
/// expires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedImport {
    /// Its id.
    pub id: Uuid,
    /// The person who uploaded it; none: a call for no person.
    pub person: Option<Uuid>,
    /// What the archive covers (its export's scope).
    pub scope: ExportScope,
    /// What importing it would do, with the default settings.
    pub preview: ImportPreview,
    /// When it was uploaded.
    pub staged_at: DateTime<Utc>,
    /// Until when it is kept.
    pub expires_at: DateTime<Utc>,
    /// The import job started from it, once one is.
    pub job: Option<Uuid>,
}

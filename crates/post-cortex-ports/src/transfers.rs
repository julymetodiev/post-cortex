// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The transfer port (docs/memory.md, transfer jobs: `TransferStore`): the
//! records of a memory instance's transfer jobs and staged imports, and
//! their files (a done export's archive, a staged import's archive). An
//! object store, not a storage backend's: its adapter
//! (`post-cortex-blobs`, `ObjectTransfers`) keeps them under the prefix
//! `transfers/` of a local directory, an S3 bucket or memory.
//!
//! A file is put from a local file and read as a stream, never whole in
//! memory. Each id (a job's, a staged import's) has at most one file.

use std::path::Path;
use std::pin::Pin;

use async_trait::async_trait;
use futures::Stream;
use post_cortex_core::archive::{StagedImport, TransferJob};
use uuid::Uuid;

use crate::error::Result;

/// The bytes of a kept file, in chunks, in order.
pub type FileStream = Pin<Box<dyn Stream<Item = Result<Vec<u8>>> + Send>>;

/// The transfer jobs of a memory instance, its staged imports and their
/// files.
#[async_trait]
pub trait TransferStore: Send + Sync {
    /// Keep `job`, replacing the record of its id.
    async fn put_job(&self, job: &TransferJob) -> Result<()>;

    /// Job `id`; none when there is none.
    async fn job(&self, id: Uuid) -> Result<Option<TransferJob>>;

    /// Every job kept, in no particular order.
    async fn jobs(&self) -> Result<Vec<TransferJob>>;

    /// Keep `staged`, replacing the record of its id.
    async fn put_staged(&self, staged: &StagedImport) -> Result<()>;

    /// Staged import `id`; none when there is none.
    async fn staged(&self, id: Uuid) -> Result<Option<StagedImport>>;

    /// Every staged import kept, in no particular order.
    async fn staged_imports(&self) -> Result<Vec<StagedImport>>;

    /// Keep the local file at `from` as the file of `id`, replacing one it
    /// had, read and sent in parts. Its size in bytes.
    async fn put_file(&self, id: Uuid, from: &Path) -> Result<u64>;

    /// The file of `id`; none when it has none.
    async fn read_file(&self, id: Uuid) -> Result<Option<FileStream>>;

    /// Delete the record of `id` (a job's or a staged import's) and its
    /// file. Whether there was anything to delete.
    async fn delete(&self, id: Uuid) -> Result<bool>;
}

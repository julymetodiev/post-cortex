// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The blob port (ARCHITECTURE section 5, `BlobStore`; W24): bytes by
//! their SHA-256, per workspace (key `<workspace>/<sha256>`), apart from
//! the store of records and documents, so a storage backend keeps no
//! bytes. Its adapter is S3 (`post-cortex-blobs`).

use async_trait::async_trait;
use post_cortex_core::core::blob::{BlobId, BlobInfo};
use uuid::Uuid;

use crate::error::Result;

/// A blob of a workspace: what it is, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blob {
    /// What it is.
    pub info: BlobInfo,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// What a put kept: the stored blob's info, and whether its bytes were
/// written now (false: the workspace had them; the cloud's storage count
/// adds only what was written).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// The stored blob's info (the first put's, when it was there).
    pub info: BlobInfo,
    /// Whether its bytes were written now.
    pub stored: bool,
}

impl Stored {
    /// The bytes written now: its size, or 0 when the workspace had it.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        if self.stored { self.info.size } else { 0 }
    }
}

/// The blobs of workspaces.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Keep `blob` in `workspace_id`; one the workspace has already is not
    /// written again. What is kept, and whether it was written now.
    async fn put_blob(&self, workspace_id: Uuid, blob: Blob) -> Result<Stored>;

    /// Blob `id` of `workspace_id`, none when it has none.
    async fn get_blob(&self, workspace_id: Uuid, id: &BlobId) -> Result<Option<Blob>>;

    /// What blob `id` of `workspace_id` is, none when it has none.
    async fn stat_blob(&self, workspace_id: Uuid, id: &BlobId) -> Result<Option<BlobInfo>>;

    /// Every blob of `workspace_id`, in no particular order.
    async fn list_blobs(&self, workspace_id: Uuid) -> Result<Vec<BlobInfo>>;

    /// Delete blob `id` of `workspace_id`. Whether it existed.
    async fn delete_blob(&self, workspace_id: Uuid, id: &BlobId) -> Result<bool>;
}

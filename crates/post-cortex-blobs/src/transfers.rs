// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The transfer adapter (docs/memory.md, transfer jobs: `TransferStore`):
//! the records and files of a memory instance's transfer jobs as objects
//! under the prefix `transfers/` of an object store: a local directory (the
//! daemon's data directory), an S3 bucket under a cloud tenant's prefix, or
//! memory for tests.
//!
//! - `transfers/jobs/<id>.json`: a job's record, as JSON;
//! - `transfers/staged/<id>.json`: a staged import's record, as JSON;
//! - `transfers/files/<id>`: the file of either.
//!
//! A file is put in parts (a multipart upload of [`PART_BYTES`] parts, at
//! most [`PARTS_IN_FLIGHT`] at a time) and read in chunks of
//! [`CHUNK_BYTES`]: never whole in memory.

use std::path::Path as LocalPath;
use std::sync::Arc;

use async_trait::async_trait;
use futures::{StreamExt, TryStreamExt};
use object_store::chunked::ChunkedStore;
use object_store::local::LocalFileSystem;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::prefix::PrefixStore;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload, WriteMultipart};
use post_cortex_core::archive::{StagedImport, TransferJob};
use post_cortex_ports::error::corrupt;
use post_cortex_ports::{FileStream, PortError, TransferStore};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::{OpenError, S3Config, s3_store};

/// The prefix of everything a transfer store keeps.
const PREFIX: &str = "transfers";
/// The jobs' records.
const JOBS: &str = "jobs";
/// The staged imports' records.
const STAGED: &str = "staged";
/// The files.
const FILES: &str = "files";

/// Bytes of a file sent per part of its upload.
const PART_BYTES: usize = 8 << 20;
/// Parts of one upload sent at once.
const PARTS_IN_FLIGHT: usize = 2;
/// Bytes of a file per chunk read.
const CHUNK_BYTES: usize = 1 << 20;

/// Transfer jobs, staged imports and their files as the objects of an
/// object store.
pub struct ObjectTransfers {
    store: Arc<dyn ObjectStore>,
}

impl ObjectTransfers {
    /// The transfers in the S3 bucket `config` names, under its prefix.
    ///
    /// # Errors
    /// The configuration does not make a client.
    pub fn s3(config: &S3Config) -> Result<Self, OpenError> {
        Ok(Self::over(s3_store(config)?))
    }

    /// The transfers in the local directory `directory`
    /// (`<directory>/transfers`), made when missing.
    ///
    /// # Errors
    /// The directory cannot be made or opened.
    pub fn local(directory: &LocalPath) -> Result<Self, OpenError> {
        let directory_error = |reason: String| OpenError::Directory {
            directory: directory.display().to_string(),
            reason,
        };
        std::fs::create_dir_all(directory).map_err(|e| directory_error(e.to_string()))?;
        let local = LocalFileSystem::new_with_prefix(directory)
            .map_err(|e| directory_error(e.to_string()))?
            .with_automatic_cleanup(true);
        Ok(Self::over(Arc::new(local)))
    }

    /// Transfers kept in memory, for tests and for a process that runs no
    /// transfer job.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::over(Arc::new(InMemory::new()))
    }

    fn over(store: Arc<dyn ObjectStore>) -> Self {
        Self {
            store: Arc::new(ChunkedStore::new(
                Arc::new(PrefixStore::new(store, PREFIX)),
                CHUNK_BYTES,
            )),
        }
    }

    /// The JSON record at `path`; none when there is none.
    async fn record<T: DeserializeOwned>(
        &self,
        kind: &'static str,
        path: &Path,
    ) -> Result<Option<T>, PortError> {
        let found = match self.store.get(path).await {
            Ok(found) => found,
            Err(object_store::Error::NotFound { .. }) => return Ok(None),
            Err(e) => return Err(unavailable(&e)),
        };
        let bytes = found.bytes().await.map_err(|e| unavailable(&e))?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| corrupt(kind, path, e))
    }

    /// Every JSON record under `folder`.
    async fn records<T: DeserializeOwned>(
        &self,
        kind: &'static str,
        folder: &str,
    ) -> Result<Vec<T>, PortError> {
        let objects: Vec<_> = self
            .store
            .list(Some(&Path::from(folder)))
            .try_collect()
            .await
            .map_err(|e| unavailable(&e))?;
        let mut records = Vec::with_capacity(objects.len());
        for object in objects {
            // One deleted since the listing is no longer kept.
            if let Some(record) = self.record(kind, &object.location).await? {
                records.push(record);
            }
        }
        Ok(records)
    }

    /// Keep `record` as JSON at `path`.
    async fn put_record<T: Serialize>(
        &self,
        kind: &'static str,
        path: &Path,
        record: &T,
    ) -> Result<(), PortError> {
        let json = serde_json::to_vec(record).map_err(|e| corrupt(kind, path, e))?;
        self.store
            .put(path, PutPayload::from(json))
            .await
            .map_err(|e| unavailable(&e))?;
        Ok(())
    }

    /// Delete the object at `path`. Whether it existed.
    async fn delete_object(&self, path: &Path) -> Result<bool, PortError> {
        match self.store.head(path).await {
            Ok(_) => {}
            Err(object_store::Error::NotFound { .. }) => return Ok(false),
            Err(e) => return Err(unavailable(&e)),
        }
        match self.store.delete(path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(true),
            Err(e) => Err(unavailable(&e)),
        }
    }
}

fn job_path(id: Uuid) -> Path {
    Path::from(format!("{JOBS}/{id}.json"))
}

fn staged_path(id: Uuid) -> Path {
    Path::from(format!("{STAGED}/{id}.json"))
}

fn file_path(id: Uuid) -> Path {
    Path::from(format!("{FILES}/{id}"))
}

fn unavailable(e: &object_store::Error) -> PortError {
    PortError::unavailable(format!("transfer store: {e}"))
}

/// Upload the local file `local` through `upload`, part by part. Its size.
async fn upload(local: &LocalPath, upload: &mut WriteMultipart) -> Result<u64, PortError> {
    let local_error =
        |e: std::io::Error| PortError::unavailable(format!("file {}: {e}", local.display()));
    let mut file = tokio::fs::File::open(local).await.map_err(local_error)?;
    let mut part = vec![0; PART_BYTES];
    let mut size = 0;
    loop {
        let read = file.read(&mut part).await.map_err(local_error)?;
        if read == 0 {
            return Ok(size);
        }
        upload
            .wait_for_capacity(PARTS_IN_FLIGHT)
            .await
            .map_err(|e| unavailable(&e))?;
        upload.write(&part[..read]);
        size += read as u64;
    }
}

#[async_trait]
impl TransferStore for ObjectTransfers {
    async fn put_job(&self, job: &TransferJob) -> Result<(), PortError> {
        self.put_record("transfer job", &job_path(job.id), job)
            .await
    }

    async fn job(&self, id: Uuid) -> Result<Option<TransferJob>, PortError> {
        self.record("transfer job", &job_path(id)).await
    }

    async fn jobs(&self) -> Result<Vec<TransferJob>, PortError> {
        self.records("transfer job", JOBS).await
    }

    async fn put_staged(&self, staged: &StagedImport) -> Result<(), PortError> {
        self.put_record("staged import", &staged_path(staged.id), staged)
            .await
    }

    async fn staged(&self, id: Uuid) -> Result<Option<StagedImport>, PortError> {
        self.record("staged import", &staged_path(id)).await
    }

    async fn staged_imports(&self) -> Result<Vec<StagedImport>, PortError> {
        self.records("staged import", STAGED).await
    }

    async fn put_file(&self, id: Uuid, from: &LocalPath) -> Result<u64, PortError> {
        let started = self
            .store
            .put_multipart(&file_path(id))
            .await
            .map_err(|e| unavailable(&e))?;
        let mut writer = WriteMultipart::new_with_chunk_size(started, PART_BYTES);
        match upload(from, &mut writer).await {
            Ok(size) => {
                writer.finish().await.map_err(|e| unavailable(&e))?;
                Ok(size)
            }
            Err(e) => match writer.abort().await {
                Ok(()) => Err(e),
                Err(abort) => Err(PortError::unavailable(format!(
                    "{e}; the upload was not aborted: {abort}"
                ))),
            },
        }
    }

    async fn read_file(&self, id: Uuid) -> Result<Option<FileStream>, PortError> {
        match self.store.get(&file_path(id)).await {
            Ok(found) => Ok(Some(Box::pin(found.into_stream().map(|chunk| {
                chunk
                    .map(|bytes| bytes.to_vec())
                    .map_err(|e| unavailable(&e))
            })))),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(unavailable(&e)),
        }
    }

    async fn delete(&self, id: Uuid) -> Result<bool, PortError> {
        let file = self.delete_object(&file_path(id)).await?;
        let job = self.delete_object(&job_path(id)).await?;
        let staged = self.delete_object(&staged_path(id)).await?;
        Ok(file || job || staged)
    }
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Blobs over `pcx.v1` (`PutBlob`, `GetBlob`, `StatBlob`; W24), the one
//! mapping both the gRPC service and the browser transfer
//! ([`crate::browser::transfer::blobs`]) use. The checks are the Blobs
//! capability's; these translate the wire types.

use post_cortex_core::core::blob::{BlobId, BlobInfo as Info, BlobPart};
use post_cortex_memory::Memory;
use post_cortex_ports::Blob;
use post_cortex_proto::blocks::ToolImage;
use post_cortex_proto::pb;
use post_cortex_proto::pb::blob_part::Part;
use tonic::Status;

use crate::grpc::status;
use crate::views::request::uuid;

/// What a blob is, on the wire (`stored_bytes` 0: only a put's answer
/// sets it).
#[must_use]
pub fn info(blob: &Info) -> pb::BlobInfo {
    pb::BlobInfo {
        sha256: blob.id.to_string(),
        size: blob.size,
        media_type: blob.kind.media_type.to_string(),
        width: blob.kind.width,
        height: blob.kind.height,
        stored_bytes: 0,
    }
}

fn id(raw: &str) -> Result<BlobId, Status> {
    raw.parse()
        .map_err(|e| Status::invalid_argument(format!("sha256: {e}")))
}

/// Keep `bytes`, a file named `name`, in workspace `workspace_id`.
///
/// # Errors
/// A workspace id that is none; what the capability refuses.
pub async fn put(
    memory: &Memory,
    workspace_id: &str,
    bytes: Vec<u8>,
    declared: &str,
    name: &str,
) -> Result<pb::BlobInfo, Status> {
    let put = memory
        .blobs
        .put(uuid(workspace_id, "workspace_id")?, bytes, declared, name)
        .await
        .map_err(status)?;
    Ok(pb::BlobInfo {
        stored_bytes: put.bytes(),
        ..info(&put.info)
    })
}

/// A part of blob `sha256` of workspace `workspace_id` from `offset`, of
/// at most `limit` (0: the default), for an agent (`ReadBlob`).
///
/// # Errors
/// An id that is none; no such blob; an offset past its end; the
/// capability failed.
pub async fn read(
    memory: &Memory,
    workspace_id: &str,
    sha256: &str,
    offset: u64,
    limit: u32,
) -> Result<pb::BlobPart, Status> {
    let offset = usize::try_from(offset)
        .map_err(|_| Status::invalid_argument(format!("offset {offset} is past any blob")))?;
    let limit = (limit > 0).then_some(limit as usize);
    let (blob, part) = memory
        .blobs
        .read(
            uuid(workspace_id, "workspace_id")?,
            &id(sha256)?,
            offset,
            limit,
        )
        .await
        .map_err(status)?;
    let whole = |n: usize| n as u64;
    let mut answer = pb::BlobPart {
        info: Some(info(&blob.info)),
        part: None,
        offset: 0,
        next: None,
        total: blob.info.size,
    };
    match part {
        BlobPart::Image => {
            answer.part = Some(Part::Image(ToolImage {
                workspace_id: workspace_id.to_string(),
                sha256: blob.info.id.to_string(),
                media_type: blob.info.kind.media_type.to_string(),
                data: blob.bytes,
            }));
        }
        BlobPart::Text {
            text,
            offset,
            next,
            total,
        } => {
            answer.part = Some(Part::Text(text));
            (answer.offset, answer.next, answer.total) =
                (whole(offset), next.map(whole), whole(total));
        }
        BlobPart::Bytes {
            bytes,
            offset,
            next,
            total,
        } => {
            answer.part = Some(Part::Data(bytes));
            (answer.offset, answer.next, answer.total) =
                (whole(offset), next.map(whole), whole(total));
        }
    }
    Ok(answer)
}

/// Keep `bytes`, a file named `name`, in workspace `workspace_id` as an
/// attachment (`AttachBlob`).
///
/// # Errors
/// A workspace id that is none; what the capability refuses (no name).
pub async fn attach(
    memory: &Memory,
    workspace_id: &str,
    name: &str,
    bytes: Vec<u8>,
) -> Result<pb::AttachedBlob, Status> {
    let put = memory
        .blobs
        .attach(uuid(workspace_id, "workspace_id")?, bytes, name)
        .await
        .map_err(status)?;
    Ok(pb::AttachedBlob {
        attachment: Some(pb::Attachment {
            sha256: put.info.id.to_string(),
            name: name.to_string(),
            media_type: put.info.kind.media_type.to_string(),
            size: put.info.size,
            width: put.info.kind.width,
            height: put.info.kind.height,
        }),
        stored_bytes: put.bytes(),
    })
}

/// Blob `sha256` of workspace `workspace_id`.
///
/// # Errors
/// An id that is none; no such blob; the capability failed.
pub async fn get(memory: &Memory, workspace_id: &str, sha256: &str) -> Result<Blob, Status> {
    memory
        .blobs
        .get(uuid(workspace_id, "workspace_id")?, &id(sha256)?)
        .await
        .map_err(status)
}

/// What blob `sha256` of workspace `workspace_id` is.
///
/// # Errors
/// An id that is none; no such blob; the capability failed.
pub async fn stat(
    memory: &Memory,
    workspace_id: &str,
    sha256: &str,
) -> Result<pb::BlobInfo, Status> {
    let found = memory
        .blobs
        .stat(uuid(workspace_id, "workspace_id")?, &id(sha256)?)
        .await
        .map_err(status)?;
    Ok(info(&found))
}

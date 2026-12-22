// Copyright (c) 2026 Julius ML
// MIT License

//! Tools `attachment_read` and `attachment_put` (owner 2026-12-13;
//! docs/memory.md, Blobs): an agent reads a file attached to a task or a
//! comment in parts (an image whole, as an image), and attaches a file it
//! made.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use pcx_module_api::ToolImage;
use post_cortex_core::core::blob::{BlobId, BlobPart as Part};
use serde_json::Value;

use crate::Memory;
use crate::tools::args::{AttachmentPutRequest, AttachmentReadRequest};
use crate::tools::handlers::Outcome;
use crate::tools::parse::arguments;
use crate::tools::responses::{AttachedBlob, AttachmentJson, BlobPart};
use crate::tools::{Failure, check, reply};

fn sha256(raw: &str) -> Result<BlobId, Failure> {
    raw.parse::<BlobId>()
        .map_err(|e| Failure::invalid(e.to_string()))
}

/// `attachment_read`.
pub async fn read(memory: &Memory, params: Value) -> Outcome {
    let req: AttachmentReadRequest = arguments(params, &[])?;
    let workspace_id = check::workspace_id(&req.workspace_id)?;
    let id = sha256(&req.sha256)?;
    let offset = usize::try_from(req.offset.unwrap_or(0))
        .map_err(|e| Failure::invalid(format!("offset: {e}")).parameter("offset"))?;
    let limit = req.limit.map(|n| n as usize);
    let (blob, part) = memory
        .blobs
        .read(workspace_id, &id, offset, limit)
        .await
        .map_err(Failure::from)?;
    let size = blob.info.size;
    let media_type = blob.info.kind.media_type.to_string();
    let whole = |n: usize| n as u64;
    let mut answer = BlobPart {
        sha256: id.to_string(),
        media_type: media_type.clone(),
        size,
        image: false,
        text: None,
        base64: None,
        offset: 0,
        next: None,
        total: size,
    };
    let mut images = Vec::new();
    let message = match part {
        Part::Image => {
            answer.image = true;
            images.push(ToolImage {
                workspace_id: workspace_id.to_string(),
                sha256: id.to_string(),
                media_type: media_type.clone(),
                data: blob.bytes,
            });
            format!("The image {id} ({media_type}, {size} bytes), shown whole")
        }
        Part::Text {
            text,
            offset,
            next,
            total,
        } => {
            (answer.offset, answer.next, answer.total) =
                (whole(offset), next.map(whole), whole(total));
            answer.text = Some(text);
            format!("Characters {offset} on of {total} of {id} ({media_type})")
        }
        Part::Bytes {
            bytes,
            offset,
            next,
            total,
        } => {
            (answer.offset, answer.next, answer.total) =
                (whole(offset), next.map(whole), whole(total));
            answer.base64 = Some(STANDARD.encode(&bytes));
            format!("Bytes {offset} on of {total} of {id} ({media_type}), in base64")
        }
    };
    let mut output = reply::with(message, &answer)?;
    output.images = images;
    Ok(output)
}

/// `attachment_put`.
pub async fn put(memory: &Memory, params: Value) -> Outcome {
    let req: AttachmentPutRequest = arguments(params, &[])?;
    let workspace_id = check::workspace_id(&req.workspace_id)?;
    let name = req.name.trim();
    let bytes = match (req.text, req.base64) {
        (Some(text), None) => text.into_bytes(),
        (None, Some(encoded)) => STANDARD
            .decode(encoded.trim())
            .map_err(|e| Failure::invalid(format!("its base64 does not decode: {e}")))?,
        _ => {
            return Err(Failure::invalid(
                "attachment_put needs the file's text or its base64, exactly one",
            )
            .parameter("text"));
        }
    };
    let put = memory
        .blobs
        .attach(workspace_id, bytes, name)
        .await
        .map_err(Failure::from)?;
    let attachment = AttachmentJson {
        sha256: put.info.id.to_string(),
        name: name.to_string(),
        media_type: put.info.kind.media_type.to_string(),
        size: put.info.size,
        width: put.info.kind.width,
        height: put.info.kind.height,
    };
    reply::with(
        format!(
            "Attached {name} ({}, {} bytes): name it in attachments of task_add, task_update or comment",
            attachment.media_type, attachment.size
        ),
        &AttachedBlob {
            attachment,
            stored_bytes: put.bytes(),
        },
    )
}

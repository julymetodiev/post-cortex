// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Blobs for browsers (W24): a file uploaded as a raw body, and a
//! single-use link to download one (an `<img>` sends no `Authorization`).
//! Each maps onto the Blobs capability as the `PutBlob` and `GetBlob` RPCs
//! do. A link of an image is served `inline`; of any other file, as an
//! `attachment` the browser saves, never shows (owner 2026-12-13: a file of
//! HTML or SVG never runs in the app's origin).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use post_cortex_core::core::blob::MAX_BLOB_BYTES;
use post_cortex_proto::pb;
use serde::Deserialize;
use serde_json::json;
use tonic::Status;

use crate::browser::transfer::BrowserTransfer;
use crate::grpc::http_failure;

/// Largest JSON body of `POST /v1/blobs/link`.
const MAX_LINK_REQUEST_BYTES: usize = 4 * 1024;

/// The bytes a file name keeps as they are in `filename*` (RFC 8187's
/// `attr-char`); every other is percent-encoded.
const FILENAME: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

/// The first chunk a `POST /v1/blobs` query makes (`workspace_id=`, and
/// `name=`, the file's name, which may be left out): the workspace and the
/// name, no bytes.
///
/// # Errors
/// No workspace, or another parameter.
pub fn upload_chunk(query: Option<&str>) -> Result<pb::PutBlobChunk, Status> {
    let mut workspace = None;
    let mut name = String::new();
    for (key, value) in form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match key.as_ref() {
            "workspace_id" => workspace = Some(value.into_owned()),
            "name" => name = value.into_owned(),
            other => {
                return Err(Status::invalid_argument(format!(
                    "unknown upload parameter '{other}'"
                )));
            }
        }
    }
    Ok(pb::PutBlobChunk {
        workspace_id: workspace
            .ok_or_else(|| Status::invalid_argument("the upload names no workspace_id"))?,
        data: Vec::new(),
        // An upload over HTTP is a file, known by its bytes or its name.
        media_type: String::new(),
        name,
    })
}

/// The JSON body of `POST /v1/blobs/link`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkBody {
    workspace_id: String,
    sha256: String,
    #[serde(default)]
    name: String,
}

/// What a blob link downloads: the blob, and the name its file is saved
/// as (empty: none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobLink {
    /// The blob.
    pub blob: pb::BlobRequest,
    /// The file's name, as its attachment names it; empty: none.
    pub name: String,
}

/// The blob a `POST /v1/blobs/link` body names, with the name of its file.
///
/// # Errors
/// The body is not `{"workspace_id", "sha256"}` with an optional `"name"`.
pub fn link_request(body: &[u8]) -> Result<BlobLink, Status> {
    let body: LinkBody = serde_json::from_slice(body)
        .map_err(|e| Status::invalid_argument(format!("not a blob link request: {e}")))?;
    Ok(BlobLink {
        blob: pb::BlobRequest {
            workspace_id: body.workspace_id,
            sha256: body.sha256,
        },
        name: body.name,
    })
}

/// `POST /v1/blobs?workspace_id=&name=`: the raw body kept as a file.
pub async fn upload(
    State(transfer): State<Arc<BrowserTransfer>>,
    RawQuery(query): RawQuery,
    body: Body,
) -> Response {
    let first = match upload_chunk(query.as_deref()) {
        Ok(first) => first,
        Err(s) => return http_failure(&s),
    };
    // One byte over the limit is enough for the capability to refuse.
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BLOB_BYTES + 1).await else {
        return http_failure(&Status::invalid_argument(format!(
            "the file is over {MAX_BLOB_BYTES} bytes"
        )));
    };
    match crate::blobs::put(
        &transfer.memory,
        &first.workspace_id,
        bytes.to_vec(),
        &first.media_type,
        &first.name,
    )
    .await
    {
        Ok(info) => axum::Json(json!({
            "sha256": info.sha256,
            "size": info.size,
            "media_type": info.media_type,
            "width": info.width,
            "height": info.height,
            "stored_bytes": info.stored_bytes,
        }))
        .into_response(),
        Err(s) => http_failure(&s),
    }
}

/// `POST /v1/blobs/link`: a single-use link to a blob.
pub async fn link(State(transfer): State<Arc<BrowserTransfer>>, body: Body) -> Response {
    let Ok(body) = axum::body::to_bytes(body, MAX_LINK_REQUEST_BYTES).await else {
        return http_failure(&Status::invalid_argument("blob link request too large"));
    };
    let named = match link_request(&body) {
        Ok(named) => named,
        Err(s) => return http_failure(&s),
    };
    match transfer.blobs.issue(named) {
        Ok(ticket) => axum::Json(json!({
            "url": transfer.link("blobs", &ticket),
            "expires_in": transfer.blobs.ttl().as_secs(),
        }))
        .into_response(),
        Err(s) => http_failure(&s),
    }
}

/// The `Content-Disposition` of a blob of `image` or not, saved as `name`:
/// an image `inline`, any other file an `attachment`; its name, when it has
/// one, as RFC 8187's `filename*`.
#[must_use]
fn disposition(image: bool, name: &str) -> HeaderValue {
    let kind = if image { "inline" } else { "attachment" };
    if name.is_empty() {
        return HeaderValue::from_static(kind);
    }
    let encoded = utf8_percent_encode(name, FILENAME);
    match HeaderValue::from_str(&format!("{kind}; filename*=UTF-8''{encoded}")) {
        Ok(value) => value,
        Err(e) => {
            tracing::warn!("blob file name not sent: {e}");
            HeaderValue::from_static(kind)
        }
    }
}

/// `GET /v1/blobs/{ticket}`: the file of a link, once.
pub async fn download(
    State(transfer): State<Arc<BrowserTransfer>>,
    Path(ticket): Path<String>,
) -> Response {
    let Some(named) = transfer.blobs.take(&ticket) else {
        return (
            StatusCode::NOT_FOUND,
            "this file link expired or was already used; ask for a new one\n",
        )
            .into_response();
    };
    let blob = match crate::blobs::get(
        &transfer.memory,
        &named.blob.workspace_id,
        &named.blob.sha256,
    )
    .await
    {
        Ok(blob) => blob,
        Err(s) => return http_failure(&s),
    };
    let media_type = blob.info.kind.media_type;
    let mut response = Response::new(Body::from(blob.bytes));
    let headers = response.headers_mut();
    match HeaderValue::from_str(media_type.as_str()) {
        Ok(value) => {
            headers.insert(header::CONTENT_TYPE, value);
        }
        Err(e) => tracing::warn!("blob media type not sent: {e}"),
    }
    headers.insert(
        header::CONTENT_DISPOSITION,
        disposition(media_type.is_image(), &named.name),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_inline_and_any_other_file_an_attachment_of_its_name() {
        assert_eq!(
            disposition(false, "отчёт 1.pdf"),
            "attachment; filename*=UTF-8''%D0%BE%D1%82%D1%87%D1%91%D1%82%201.pdf"
        );
        assert_eq!(disposition(true, ""), "inline");
        assert_eq!(disposition(false, ""), "attachment");
    }
}

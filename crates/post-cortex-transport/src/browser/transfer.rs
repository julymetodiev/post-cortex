// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Export and import for browsers: plain HTTP over the transfer jobs
//! (docs/memory.md, transfer jobs) and the same mapping as their RPCs
//! ([`crate::transfer::jobs`]). gRPC-Web cannot stream a request from a
//! browser, and a download a page assembles in memory breaks on large
//! archives. Every call is for the request's person (`x-pcx-person`), who
//! sees only their own jobs. So:
//!
//! - **Export**: `POST /v1/export` with the `ExportRequest` as JSON
//!   (`{"scope", "session_ids", "workspace_id", "include_checkpoints",
//!   "compression", "no_messages"}`, empty: everything) starts the job and
//!   answers it (a *job*, below). Once it is `done`,
//!   `POST /v1/transfers/{id}/link` answers a single-use download link
//!   (`{"url": "{link_base}/export/<ticket>", "filename", "expires_in"}`);
//!   `GET` of the link streams the file as an attachment, so the browser
//!   saves it itself. A navigation carries no `Authorization`, so the link
//!   is its credential (`Tickets`: [`downloads`] is served without the
//!   token; [`routes`] with it).
//! - **Import**: `POST /v1/import` with the archive as the raw body,
//!   spooled as it arrives (never held whole; the instance's
//!   `max_import_bytes`), kept an hour as a staged import, answers
//!   `{"id", "preview": *import*, "expires_at"}` (the preview with the
//!   default settings). `POST /v1/import/{id}?skip_existing=&overwrite=&cards_newer=&session_id=&workspace_id=`
//!   (an empty body) starts its import and answers the job; an unknown or
//!   already started id is `404`. An import that neither skips nor
//!   overwrites writes what does not conflict with what is here and lists
//!   each conflict in its result's `errors`, as every way in does.
//! - **Jobs**: `GET /v1/transfers` answers `{"jobs": [*job*, ...]}`, newest
//!   first; `GET /v1/transfers/{id}` a job.
//! - **Blobs** (W24, [`blobs`]): `POST /v1/blobs?workspace_id=&name=` with
//!   a file as the raw body answers what it is (`BlobInfo` as JSON);
//!   `POST /v1/blobs/link` with `{"workspace_id", "sha256", "name"}`
//!   (`name` optional) answers a single-use link (`{"url":
//!   "/v1/blobs/<ticket>", "expires_in"}`) whose `GET` is the file, an image
//!   inline and any other as an attachment.
//!
//! A *job* is `{"id", "kind": "export"|"import", "scope":
//! "all"|"workspace"|"session", "workspace_id" ("" without one), "state":
//! "queued"|"counting"|"writing"|"settling"|"done"|"failed", "done",
//! "total" (sessions counted or written of all), "started_at",
//! "finished_at" (null until it ends), "error" ("" unless failed), "file"
//! (a done export's: `{"filename", "expires_at", "format_version",
//! "sessions", "workspaces", "updates", "checkpoints", "embeddings",
//! "total_bytes", "compression", "messages", "cards", "documents"}`, else
//! null), "result" (a done import's *import*, else null)}`. An *import* is
//! the `ImportResponse` as JSON with the proto's field names
//! ([`import_json`]). Times are RFC 3339, numbers JSON integers.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures::StreamExt;
use post_cortex_core::archive::CompressionType;
use post_cortex_memory::Memory;
use post_cortex_proto::pb;
use serde::Deserialize;
use serde_json::{Value, json};
use tonic::Status;
use uuid::Uuid;

use crate::browser::tickets::Tickets;
use crate::grpc::http_failure;
use crate::transfer::jobs;

/// Largest JSON body of `POST /v1/export`.
const MAX_EXPORT_REQUEST_BYTES: usize = 64 * 1024;

/// How long a download link is valid by default.
pub const DEFAULT_LINK_TTL: Duration = Duration::from_secs(300);

/// What an export link downloads: a done export of a person, within the
/// reach of the call that asked for the link.
struct Ticket {
    job: String,
    person: Option<Uuid>,
    reach: Option<Vec<Uuid>>,
}

/// The person and the reach of a request to read the transfer jobs.
///
/// # Errors
/// `400` for a person or a reach that is no id.
fn reader(headers: &HeaderMap) -> Result<Reader, (StatusCode, String)> {
    let person = crate::person::of_headers(headers)?;
    let reach = crate::reach::of_headers(headers)
        .map_err(|s| (StatusCode::BAD_REQUEST, s.message().to_string()))?;
    Ok((person, reach))
}

/// The person and the reach of a call.
type Reader = (Option<Uuid>, Option<Vec<Uuid>>);

/// Where download links point by default: `/v1/export/<ticket>`.
pub const DEFAULT_LINK_BASE: &str = "/v1";

/// Browser transfer over one memory instance, with its pending links.
pub struct BrowserTransfer {
    memory: Arc<Memory>,
    /// The release an export's archive names (the binary's).
    release: &'static str,
    exports: Tickets<Ticket>,
    blobs: Tickets<blobs::BlobLink>,
    link_base: String,
}

impl BrowserTransfer {
    /// Transfer over `memory` of the release `release`; links are valid for
    /// `ttl` and point under `link_base` (`<link_base>/export/<ticket>`:
    /// [`DEFAULT_LINK_BASE`] for an instance a browser reaches directly, the
    /// path a gateway routes to the instance otherwise).
    pub fn new(
        memory: Arc<Memory>,
        release: &'static str,
        ttl: Duration,
        link_base: String,
    ) -> Arc<Self> {
        Arc::new(Self {
            memory,
            release,
            exports: Tickets::new(ttl),
            blobs: Tickets::new(ttl),
            link_base,
        })
    }

    /// The link of `ticket` under `kind` (`export`, `blobs`).
    fn link(&self, kind: &str, ticket: &str) -> String {
        format!("{}/{kind}/{ticket}", self.link_base.trim_end_matches('/'))
    }
}

/// The transfer and blob routes (see the module docs), to serve behind the
/// token.
pub fn routes(transfer: Arc<BrowserTransfer>) -> Router {
    Router::new()
        .route("/v1/import", post(stage))
        .route("/v1/import/{staged}", post(start_import))
        .route("/v1/export", post(start_export))
        .route("/v1/transfers", get(list))
        .route("/v1/transfers/{id}", get(job))
        .route("/v1/transfers/{id}/link", post(export_link))
        .route("/v1/blobs", post(blobs::upload))
        .route("/v1/blobs/link", post(blobs::link))
        .with_state(transfer)
}

/// `GET /v1/export/{ticket}` and `GET /v1/blobs/{ticket}`: the link is the
/// credential.
pub fn downloads(transfer: Arc<BrowserTransfer>) -> Router {
    Router::new()
        .route("/v1/export/{ticket}", get(download))
        .route("/v1/blobs/{ticket}", get(blobs::download))
        .with_state(transfer)
}

/// `true`/`1` or `false`/`0`.
fn flag(key: &str, value: &str) -> Result<bool, Status> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        other => Err(Status::invalid_argument(format!(
            "{key} must be true or false, got '{other}'"
        ))),
    }
}

/// The import settings of a `POST /v1/import/{staged}` query (the import
/// is committed: starting it is the commit).
///
/// # Errors
/// An unknown parameter, or a flag that is not true or false.
pub fn import_settings(query: Option<&str>) -> Result<pb::ImportSettings, Status> {
    let mut settings = pb::ImportSettings {
        commit: true,
        ..pb::ImportSettings::default()
    };
    for (key, value) in form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match key.as_ref() {
            "skip_existing" => settings.skip_existing = flag(&key, &value)?,
            "overwrite" => settings.overwrite = flag(&key, &value)?,
            "cards_newer" => settings.cards_newer = flag(&key, &value)?,
            "session_id" => settings.session_ids.push(value.into_owned()),
            "workspace_id" => settings.workspace_ids.push(value.into_owned()),
            other => {
                return Err(Status::invalid_argument(format!(
                    "unknown import parameter '{other}'"
                )));
            }
        }
    }
    Ok(settings)
}

/// A `POST /v1/import` query: none (the archive is staged; its import's
/// settings go with `POST /v1/import/{staged}`).
///
/// # Errors
/// Any parameter.
pub fn stage_query(query: Option<&str>) -> Result<(), Status> {
    match form_urlencoded::parse(query.unwrap_or_default().as_bytes()).next() {
        None => Ok(()),
        Some((key, _)) => Err(Status::invalid_argument(format!(
            "POST /v1/import takes no parameter, got '{key}': its import's settings go with \
             POST /v1/import/{{staged}}"
        ))),
    }
}

/// The JSON body of `POST /v1/export`: the fields of `ExportRequest`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportBody {
    #[serde(default)]
    scope: String,
    #[serde(default)]
    session_ids: Vec<String>,
    #[serde(default)]
    workspace_id: String,
    #[serde(default)]
    include_checkpoints: bool,
    #[serde(default)]
    compression: String,
    #[serde(default)]
    no_messages: bool,
}

/// The export request of a `POST /v1/export` body (empty: everything),
/// checked as the `StartExport` RPC checks it.
///
/// # Errors
/// The body is not the JSON of an export request, or the request is
/// invalid.
pub fn export_request(body: &[u8]) -> Result<pb::ExportRequest, Status> {
    let body: ExportBody = if body.is_empty() {
        ExportBody::default()
    } else {
        serde_json::from_slice(body)
            .map_err(|e| Status::invalid_argument(format!("not an export request: {e}")))?
    };
    let request = pb::ExportRequest {
        scope: body.scope,
        session_ids: body.session_ids,
        workspace_id: body.workspace_id,
        include_checkpoints: body.include_checkpoints,
        compression: body.compression,
        no_messages: body.no_messages,
    };
    crate::transfer::export_parts(&request)?;
    Ok(request)
}

/// `POST /v1/import`: the raw body staged.
async fn stage(
    State(transfer): State<Arc<BrowserTransfer>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let person = match crate::person::of_headers(&headers) {
        Ok(person) => person,
        Err(refused) => return refused.into_response(),
    };
    if let Err(s) = stage_query(query.as_deref()) {
        return http_failure(&s);
    }
    let chunks = body.into_data_stream().map(|data| {
        data.map(|data| pb::ImportChunk {
            data: data.to_vec(),
            settings: None,
        })
        .map_err(|e| Status::invalid_argument(format!("upload interrupted: {e}")))
    });
    match jobs::stage_import(&transfer.memory, person, Box::pin(chunks)).await {
        Ok(staged) => axum::Json(staged_json(staged)).into_response(),
        Err(s) => http_failure(&s),
    }
}

/// `POST /v1/import/{staged}`: its import started.
async fn start_import(
    State(transfer): State<Arc<BrowserTransfer>>,
    Path(staged): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let person = match crate::person::of_headers(&headers) {
        Ok(person) => person,
        Err(refused) => return refused.into_response(),
    };
    let request = match import_settings(query.as_deref()) {
        Ok(settings) => pb::StartImportRequest {
            staged_id: staged,
            settings: Some(settings),
        },
        Err(s) => return http_failure(&s),
    };
    match jobs::start_import(&transfer.memory, person, &request).await {
        Ok(job) => axum::Json(job_json(&job)).into_response(),
        Err(s) => http_failure(&s),
    }
}

/// `POST /v1/export`: the export started.
async fn start_export(
    State(transfer): State<Arc<BrowserTransfer>>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let person = match crate::person::of_headers(&headers) {
        Ok(person) => person,
        Err(refused) => return refused.into_response(),
    };
    let Ok(body) = axum::body::to_bytes(body, MAX_EXPORT_REQUEST_BYTES).await else {
        return http_failure(&Status::invalid_argument("export request too large"));
    };
    let request = match export_request(&body) {
        Ok(request) => request,
        Err(s) => return http_failure(&s),
    };
    match jobs::start_export(&transfer.memory, person, &request, transfer.release).await {
        Ok(job) => axum::Json(job_json(&job)).into_response(),
        Err(s) => http_failure(&s),
    }
}

/// `GET /v1/transfers`.
async fn list(State(transfer): State<Arc<BrowserTransfer>>, headers: HeaderMap) -> Response {
    let (person, reach) = match reader(&headers) {
        Ok(reader) => reader,
        Err(refused) => return refused.into_response(),
    };
    match jobs::jobs(&transfer.memory, person, reach.as_deref()).await {
        Ok(listed) => {
            let listed: Vec<Value> = listed.iter().map(job_json).collect();
            axum::Json(json!({ "jobs": listed })).into_response()
        }
        Err(s) => http_failure(&s),
    }
}

/// `GET /v1/transfers/{id}`.
async fn job(
    State(transfer): State<Arc<BrowserTransfer>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (person, reach) = match reader(&headers) {
        Ok(reader) => reader,
        Err(refused) => return refused.into_response(),
    };
    match jobs::job(&transfer.memory, person, reach.as_deref(), &id).await {
        Ok(job) => axum::Json(job_json(&job)).into_response(),
        Err(s) => http_failure(&s),
    }
}

/// `POST /v1/transfers/{id}/link`: a single-use link to a done export.
async fn export_link(
    State(transfer): State<Arc<BrowserTransfer>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (person, reach) = match reader(&headers) {
        Ok(reader) => reader,
        Err(refused) => return refused.into_response(),
    };
    // The export is read now, so a link is only of a file that is kept.
    let file = match jobs::read_export(&transfer.memory, person, reach.as_deref(), &id).await {
        Ok((file, _unread)) => file,
        Err(s) => return http_failure(&s),
    };
    match transfer.exports.issue(Ticket {
        job: id,
        person,
        reach,
    }) {
        Ok(ticket) => axum::Json(json!({
            "url": transfer.link("export", &ticket),
            "filename": file.filename,
            "expires_in": transfer.exports.ttl().as_secs(),
        }))
        .into_response(),
        Err(s) => http_failure(&s),
    }
}

/// The media type of an archive of `compression`.
fn content_type(compression: CompressionType) -> &'static str {
    match compression {
        CompressionType::Gzip => "application/gzip",
        CompressionType::Zstd => "application/zstd",
        CompressionType::None => "application/json",
    }
}

/// `GET <link_base>/export/{ticket}`: the export's file, once.
async fn download(
    State(transfer): State<Arc<BrowserTransfer>>,
    Path(ticket): Path<String>,
) -> Response {
    let Some(ticket) = transfer.exports.take(&ticket) else {
        return (
            StatusCode::NOT_FOUND,
            "this export link expired or was already used; ask for a new one\n",
        )
            .into_response();
    };
    let (file, stream) = match jobs::read_export(
        &transfer.memory,
        ticket.person,
        ticket.reach.as_deref(),
        &ticket.job,
    )
    .await
    {
        Ok(read) => read,
        Err(s) => return http_failure(&s),
    };
    // A failure while reading aborts the body: the browser marks the
    // download failed instead of saving a cut file.
    let body = stream.map(|chunk| {
        chunk
            .map(Bytes::from)
            .map_err(|e| std::io::Error::other(e.to_string()))
    });
    let mut response = Response::new(Body::from_stream(body));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(file.summary.compression)),
    );
    match HeaderValue::from_str(&format!("attachment; filename=\"{}\"", file.filename)) {
        Ok(value) => {
            headers.insert(header::CONTENT_DISPOSITION, value);
        }
        Err(e) => tracing::warn!("export file name not sent: {e}"),
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

pub mod blobs;
mod json;

pub use json::{import_json, job_json, staged_json};

#[cfg(test)]
mod tests;

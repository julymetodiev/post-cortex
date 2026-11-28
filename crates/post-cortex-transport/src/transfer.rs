// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Archive export and import over `pcx.v1`, the one mapping both the gRPC
//! service and the browser transfer ([`crate::browser::transfer`]) use.
//! Every export and import is a transfer job of the Transfer capability
//! (docs/memory.md, transfer jobs): the streaming `Export` and `Import`
//! start one and wait for it, then stream the file or answer the result;
//! the job RPCs are [`jobs`]. An import's chunks are spooled as they arrive.
//! The work is the capability's; these translate the wire types.

use std::pin::Pin;

use futures::{Stream, StreamExt};
use post_cortex_core::archive::{
    CardHead, CompressionType, ExportFile, ExportOptions, ExportScope, ExportSummary,
    ImportOptions, ImportPreview, ImportReport,
};
use post_cortex_memory::Memory;
use post_cortex_memory::capabilities::{ArchiveFile, TransferError};
use post_cortex_ports::FileStream;
use post_cortex_proto::pb;
use tonic::Status;
use uuid::Uuid;

use crate::grpc::status;
use crate::views::request::uuid;
use crate::views::response::n;

pub mod jobs;

/// The chunks of an export.
pub type ExportStream = Pin<Box<dyn Stream<Item = Result<pb::ExportChunk, Status>> + Send>>;

/// The scope and options of an export request (the instance's own model).
///
/// # Errors
/// `InvalidArgument` for an unknown scope or compression, a bad id, or a
/// session scope without sessions.
pub fn export_parts(req: &pb::ExportRequest) -> Result<(ExportScope, ExportOptions), Status> {
    let scope = match req.scope.trim().to_ascii_lowercase().as_str() {
        "" | "all" => ExportScope::All,
        "session" | "sessions" => {
            if req.session_ids.is_empty() {
                return Err(Status::invalid_argument(
                    "scope 'session' needs session_ids",
                ));
            }
            ExportScope::Sessions(
                req.session_ids
                    .iter()
                    .map(|id| uuid(id, "session_ids"))
                    .collect::<Result<_, _>>()?,
            )
        }
        "workspace" => ExportScope::Workspace(uuid(&req.workspace_id, "workspace_id")?),
        other => {
            return Err(Status::invalid_argument(format!(
                "scope must be all, session or workspace, got '{other}'"
            )));
        }
    };
    let compression = match req.compression.trim() {
        "" => CompressionType::None,
        raw => raw.to_lowercase().parse::<CompressionType>().map_err(|_| {
            Status::invalid_argument(format!(
                "compression must be none, gzip or zstd, got '{raw}'"
            ))
        })?,
    };
    let options = ExportOptions {
        compression,
        include_checkpoints: req.include_checkpoints,
        pretty: false,
        include_messages: !req.no_messages,
        embedding_model: None,
    };
    Ok((scope, options))
}

/// The options of an import's settings (the instance's own model).
///
/// # Errors
/// `InvalidArgument` for a bad id, or both `skip_existing` and `overwrite`.
pub fn import_options(settings: &pb::ImportSettings) -> Result<ImportOptions, Status> {
    if settings.skip_existing && settings.overwrite {
        return Err(Status::invalid_argument(
            "skip_existing and overwrite are exclusive",
        ));
    }
    let ids = |raw: &[String], what: &str| -> Result<Option<Vec<Uuid>>, Status> {
        if raw.is_empty() {
            return Ok(None);
        }
        raw.iter()
            .map(|id| uuid(id, what))
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    };
    Ok(ImportOptions {
        session_filter: ids(&settings.session_ids, "session_ids")?,
        workspace_filter: ids(&settings.workspace_ids, "workspace_ids")?,
        skip_existing: settings.skip_existing,
        overwrite: settings.overwrite,
        cards_newer: settings.cards_newer,
        embedding_model: None,
    })
}

/// What an archive holds and its size, on the wire.
pub fn summary(summary: &ExportSummary) -> pb::ExportSummary {
    pb::ExportSummary {
        format_version: summary.format_version.clone(),
        sessions: n(summary.sessions),
        workspaces: n(summary.workspaces),
        updates: n(summary.updates),
        checkpoints: n(summary.checkpoints),
        embeddings: n(summary.embeddings),
        total_bytes: summary.total_bytes,
        compression: summary.compression.name().to_string(),
        messages: n(summary.messages),
        cards: n(summary.cards),
        documents: n(summary.documents),
    }
}

/// The chunks of a done export's `file` read from `stream`; the last
/// carries the summary and no data.
fn chunks(file: &ExportFile, stream: FileStream) -> ExportStream {
    let last = pb::ExportChunk {
        data: Vec::new(),
        last: true,
        summary: Some(summary(&file.summary)),
    };
    let data = stream.map(|chunk| {
        chunk
            .map(|data| pb::ExportChunk {
                data,
                last: false,
                summary: None,
            })
            .map_err(|e| status(TransferError::Port(e)))
    });
    Box::pin(data.chain(futures::stream::once(async { Ok(last) })))
}

/// The export of `req` for `person` by the release `release` (the
/// server's): run as a job to its end (an unknown scope fails here, before
/// any chunk), then its file in chunks.
///
/// # Errors
/// The request is invalid, or the export failed.
pub async fn export(
    memory: &Memory,
    person: Option<Uuid>,
    req: &pb::ExportRequest,
    release: &str,
) -> Result<ExportStream, Status> {
    let (scope, options) = export_parts(req)?;
    let (file, stream) = memory
        .transfer
        .export_now(person, scope, options, release)
        .await
        .map_err(status)?;
    Ok(chunks(&file, stream))
}

/// The preview of an import on the wire (`committed`: of a done import).
pub fn preview_response(preview: ImportPreview, committed: bool) -> pb::ImportResponse {
    let head = |h: &CardHead| pb::ImportCardHead {
        version: h.version,
        updated_at_unix: h.updated_at.timestamp(),
        first_line: h.first_line.clone(),
    };
    pb::ImportResponse {
        committed,
        format_version: preview.format_version,
        sessions: n(preview.sessions),
        workspaces: n(preview.workspaces),
        updates: n(preview.updates),
        checkpoints: n(preview.checkpoints),
        embeddings: n(preview.embeddings),
        messages: n(preview.messages),
        messages_new: n(preview.messages_new),
        cards: n(preview.cards),
        documents: n(preview.documents),
        warnings: preview.warnings,
        conflicts: preview
            .conflicts
            .into_iter()
            .map(|c| pb::ImportConflict {
                kind: c.kind.as_str().to_string(),
                id: c.id.to_string(),
                name: c.name,
                resolution: c.resolution.as_str().to_string(),
                target: c.card.as_ref().map(|h| head(&h.target)),
                archive: c.card.as_ref().map(|h| head(&h.archive)),
            })
            .collect(),
        ..Default::default()
    }
}

/// A done import on the wire: its preview and what it wrote.
pub fn imported(report: ImportReport) -> pb::ImportResponse {
    let result = report.result;
    pb::ImportResponse {
        sessions_imported: n(result.sessions_imported),
        sessions_skipped: n(result.sessions_skipped),
        workspaces_imported: n(result.workspaces_imported),
        workspaces_skipped: n(result.workspaces_skipped),
        updates_imported: n(result.updates_imported),
        checkpoints_imported: n(result.checkpoints_imported),
        embeddings_imported: n(result.embeddings_imported),
        messages_imported: n(result.messages_imported),
        messages_skipped: n(result.messages_skipped),
        cards_imported: n(result.cards_imported),
        cards_skipped: n(result.cards_skipped),
        documents_imported: n(result.documents_imported),
        documents_skipped: n(result.documents_skipped),
        errors: result.errors,
        ..preview_response(report.preview, true)
    }
}

/// Spool the `chunks` of an archive: the settings of the first, and the
/// archive.
///
/// # Errors
/// A chunk failed, or the archive is too large or empty.
async fn spool<S>(
    memory: &Memory,
    mut chunks: S,
) -> Result<(pb::ImportSettings, ArchiveFile), Status>
where
    S: Stream<Item = Result<pb::ImportChunk, Status>> + Unpin,
{
    let mut settings: Option<pb::ImportSettings> = None;
    let mut spool = memory.transfer.spool().map_err(status)?;
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk?;
        if settings.is_none() {
            settings = Some(chunk.settings.unwrap_or_default());
        }
        spool.append(&chunk.data).await.map_err(status)?;
    }
    let archive = spool.finish().await.map_err(status)?;
    Ok((settings.unwrap_or_default(), archive))
}

/// Spool the `chunks` of an import for `person` (the settings on the
/// first), then preview it or (with `settings.commit`) import it as a job
/// and wait for its end. A preview stages nothing.
///
/// # Errors
/// The settings are invalid, the archive is too large, empty or not
/// readable, or the import failed.
pub async fn import<S>(
    memory: &Memory,
    person: Option<Uuid>,
    chunks: S,
) -> Result<pb::ImportResponse, Status>
where
    S: Stream<Item = Result<pb::ImportChunk, Status>> + Unpin,
{
    let (settings, archive) = spool(memory, chunks).await?;
    let options = import_options(&settings)?;
    if !settings.commit {
        let preview = memory
            .transfer
            .preview_import(&archive, &options)
            .await
            .map_err(status)?;
        return Ok(preview_response(preview, false));
    }
    memory
        .transfer
        .import_now(person, &archive, options)
        .await
        .map(imported)
        .map_err(status)
}

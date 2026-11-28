// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The transfer job RPCs of `pcx.v1` (docs/memory.md, the calls):
//! `StartExport`, `StageImport`, `StartImport`, `GetTransfer`,
//! `ListTransfers` and `ReadExport`, each one Transfer method for the call's
//! person, and the jobs on the wire. The browser transfer calls the same
//! functions and writes their answers as JSON.

use futures::Stream;
use post_cortex_core::archive::{
    ExportFile, StagedImport, TransferJob, TransferKind, TransferOutcome, TransferState,
};
use post_cortex_memory::Memory;
use post_cortex_ports::FileStream;
use post_cortex_proto::pb;
use tonic::Status;
use uuid::Uuid;

use crate::grpc::status;
use crate::transfer::{
    ExportStream, chunks, export_parts, import_options, imported, preview_response, spool, summary,
};
use crate::views::request::uuid;
use crate::views::response::{n, timestamp};

/// Start the export of `req` for `person` by the release `release`.
///
/// # Errors
/// The request is invalid, its workspace does not exist, or the job cannot
/// be kept.
pub async fn start_export(
    memory: &Memory,
    person: Option<Uuid>,
    req: &pb::ExportRequest,
    release: &str,
) -> Result<TransferJob, Status> {
    let (scope, options) = export_parts(req)?;
    memory
        .transfer
        .start_export(person, scope, options, release)
        .await
        .map_err(status)
}

/// Spool the archive of `chunks` (the settings of the first are ignored)
/// and keep it as a staged import of `person`.
///
/// # Errors
/// The archive is too large, empty or not readable, its vectors are
/// another model's, or the store failed.
pub async fn stage_import<S>(
    memory: &Memory,
    person: Option<Uuid>,
    chunks: S,
) -> Result<StagedImport, Status>
where
    S: Stream<Item = Result<pb::ImportChunk, Status>> + Unpin,
{
    let (_settings, archive) = spool(memory, chunks).await?;
    memory
        .transfer
        .stage_import(person, &archive)
        .await
        .map_err(status)
}

/// Start the import of the staged import `req` names for `person`.
///
/// # Errors
/// A bad id or settings, no such staged import of the caller's (or one
/// already started), or the store failed.
pub async fn start_import(
    memory: &Memory,
    person: Option<Uuid>,
    req: &pb::StartImportRequest,
) -> Result<TransferJob, Status> {
    let staged = uuid(&req.staged_id, "staged_id")?;
    let options = match &req.settings {
        Some(settings) => import_options(settings)?,
        None => import_options(&pb::ImportSettings::default())?,
    };
    memory
        .transfer
        .start_import(person, staged, options)
        .await
        .map_err(status)
}

/// Job `id` of `person` within the call's `reach`.
///
/// # Errors
/// A bad id, no such job of the caller's, or the store failed.
pub async fn job(
    memory: &Memory,
    person: Option<Uuid>,
    reach: Option<&[Uuid]>,
    id: &str,
) -> Result<TransferJob, Status> {
    let id = uuid(id, "id")?;
    memory
        .transfer
        .transfer(person, reach, id)
        .await
        .map_err(status)
}

/// The jobs of `person` still kept within `reach`, newest first.
///
/// # Errors
/// The store failed.
pub async fn jobs(
    memory: &Memory,
    person: Option<Uuid>,
    reach: Option<&[Uuid]>,
) -> Result<Vec<TransferJob>, Status> {
    memory
        .transfer
        .transfers(person, reach)
        .await
        .map_err(status)
}

/// The file of the done export `id` of `person` within `reach`.
///
/// # Errors
/// A bad id, no such done export of the caller's, its file no longer kept,
/// or the store failed.
pub async fn read_export(
    memory: &Memory,
    person: Option<Uuid>,
    reach: Option<&[Uuid]>,
    id: &str,
) -> Result<(ExportFile, FileStream), Status> {
    let id = uuid(id, "id")?;
    memory
        .transfer
        .read_export(person, reach, id)
        .await
        .map_err(status)
}

/// `ReadExport`: the file of the done export `req` names, in chunks; the
/// last carries the summary.
///
/// # Errors
/// As [`read_export`].
pub async fn read_export_chunks(
    memory: &Memory,
    person: Option<Uuid>,
    reach: Option<&[Uuid]>,
    req: &pb::ReadExportRequest,
) -> Result<ExportStream, Status> {
    let (file, stream) = read_export(memory, person, reach, &req.id).await?;
    Ok(chunks(&file, stream))
}

/// A job on the wire.
pub fn transfer_job(job: TransferJob) -> pb::TransferJob {
    let kind = match job.kind {
        TransferKind::Export => pb::TransferKind::Export,
        TransferKind::Import => pb::TransferKind::Import,
    };
    let workspace_id = match &job.scope {
        post_cortex_core::archive::ExportScope::Workspace(id) => id.to_string(),
        _ => String::new(),
    };
    let mut wire = pb::TransferJob {
        id: job.id.to_string(),
        kind: kind as i32,
        scope: job.scope.name().to_string(),
        workspace_id,
        started_at: Some(timestamp(job.started_at)),
        finished_at: job.finished_at.map(timestamp),
        // A started import's staged preview until it ends (a done one: its
        // result, below).
        result: job.preview.map(|preview| preview_response(preview, false)),
        ..pb::TransferJob::default()
    };
    let state = match job.state {
        TransferState::Queued => pb::TransferState::Queued,
        TransferState::Counting(progress) => {
            (wire.done, wire.total) = (n(progress.done), n(progress.total));
            pb::TransferState::Counting
        }
        TransferState::Writing(progress) => {
            (wire.done, wire.total) = (n(progress.done), n(progress.total));
            pb::TransferState::Writing
        }
        TransferState::Settling => pb::TransferState::Settling,
        TransferState::Done(outcome) => {
            match *outcome {
                TransferOutcome::Exported(file) => wire.file = Some(export_file(&file)),
                TransferOutcome::Imported(report) => wire.result = Some(imported(report)),
            }
            pb::TransferState::Done
        }
        TransferState::Failed(why) => {
            wire.error = why;
            pb::TransferState::Failed
        }
    };
    wire.state = state as i32;
    wire
}

/// A done export's file on the wire.
pub fn export_file(file: &ExportFile) -> pb::ExportFile {
    pb::ExportFile {
        filename: file.filename.clone(),
        summary: Some(summary(&file.summary)),
        expires_at: Some(timestamp(file.expires_at)),
    }
}

/// A staged import on the wire.
pub fn staged_import(staged: StagedImport) -> pb::StagedImport {
    pb::StagedImport {
        id: staged.id.to_string(),
        preview: Some(preview_response(staged.preview, false)),
        expires_at: Some(timestamp(staged.expires_at)),
    }
}

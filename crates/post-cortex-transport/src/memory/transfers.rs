// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The transfer RPCs of `pcx.v1` (`Export`, `Import` and the job RPCs) for
//! the call's person (`x-pcx-person`), over [`crate::transfer`].

use post_cortex_memory::Memory;
use post_cortex_proto::pb;
use tonic::{Request, Response, Status, Streaming};

use crate::person::of_metadata;
use crate::reach;
use crate::transfer::{self, ExportStream, jobs};

/// `Export`: a job waited for, then its file.
pub async fn export(
    memory: &Memory,
    release: &str,
    request: Request<pb::ExportRequest>,
) -> Result<Response<ExportStream>, Status> {
    let person = of_metadata(request.metadata())?;
    transfer::export(memory, person, request.get_ref(), release)
        .await
        .map(Response::new)
}

/// `Import`: a preview, or a job waited for.
pub async fn import(
    memory: &Memory,
    request: Request<Streaming<pb::ImportChunk>>,
) -> Result<Response<pb::ImportResponse>, Status> {
    let person = of_metadata(request.metadata())?;
    transfer::import(memory, person, request.into_inner())
        .await
        .map(Response::new)
}

/// `StartExport`.
pub async fn start_export(
    memory: &Memory,
    release: &str,
    request: Request<pb::ExportRequest>,
) -> Result<Response<pb::TransferJob>, Status> {
    let person = of_metadata(request.metadata())?;
    jobs::start_export(memory, person, request.get_ref(), release)
        .await
        .map(|job| Response::new(jobs::transfer_job(job)))
}

/// `StageImport`.
pub async fn stage_import(
    memory: &Memory,
    request: Request<Streaming<pb::ImportChunk>>,
) -> Result<Response<pb::StagedImport>, Status> {
    let person = of_metadata(request.metadata())?;
    jobs::stage_import(memory, person, request.into_inner())
        .await
        .map(|staged| Response::new(jobs::staged_import(staged)))
}

/// `StartImport`.
pub async fn start_import(
    memory: &Memory,
    request: Request<pb::StartImportRequest>,
) -> Result<Response<pb::TransferJob>, Status> {
    let person = of_metadata(request.metadata())?;
    jobs::start_import(memory, person, request.get_ref())
        .await
        .map(|job| Response::new(jobs::transfer_job(job)))
}

/// `GetTransfer`.
pub async fn get(
    memory: &Memory,
    request: Request<pb::GetTransferRequest>,
) -> Result<Response<pb::TransferJob>, Status> {
    let person = of_metadata(request.metadata())?;
    let reach = reach::of_metadata(request.metadata())?;
    jobs::job(memory, person, reach.as_deref(), &request.get_ref().id)
        .await
        .map(|job| Response::new(jobs::transfer_job(job)))
}

/// `ListTransfers`.
pub async fn list(
    memory: &Memory,
    request: Request<pb::ListTransfersRequest>,
) -> Result<Response<pb::ListTransfersResponse>, Status> {
    let person = of_metadata(request.metadata())?;
    let reach = reach::of_metadata(request.metadata())?;
    let listed = jobs::jobs(memory, person, reach.as_deref()).await?;
    Ok(Response::new(pb::ListTransfersResponse {
        jobs: listed.into_iter().map(jobs::transfer_job).collect(),
    }))
}

/// `ReadExport`.
pub async fn read_export(
    memory: &Memory,
    request: Request<pb::ReadExportRequest>,
) -> Result<Response<ExportStream>, Status> {
    let person = of_metadata(request.metadata())?;
    let reach = reach::of_metadata(request.metadata())?;
    jobs::read_export_chunks(memory, person, reach.as_deref(), request.get_ref())
        .await
        .map(Response::new)
}

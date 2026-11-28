// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Every workspace of the host, for a module's own work across them (the
//! jobs due, the work a stop cut short, the runs left open, the decisions
//! that wait): memory's `pcx.v1` workspaces over the host channel (W23).

use pcx_module_api::grpc::GrpcChannel;
use pcx_module_api::{ModuleError, Scope};
use post_cortex_proto::pb::post_cortex_client::PostCortexClient;
use post_cortex_proto::pb::{ListWorkspacesRequest, WorkspaceInfo};

/// Every workspace, asked as `scope`'s author within its deadline, naming
/// no workspace.
///
/// # Errors
/// Memory refused or failed.
pub async fn workspaces(
    channel: &GrpcChannel,
    scope: &Scope,
) -> Result<Vec<WorkspaceInfo>, ModuleError> {
    let every = Scope {
        workspace_id: None,
        ..scope.clone()
    };
    let listed = PostCortexClient::new(channel.clone())
        .list_workspaces(every.request(ListWorkspacesRequest::default())?)
        .await?
        .into_inner();
    Ok(listed.workspaces)
}

/// The id of every workspace, as [`workspaces`] lists them.
///
/// # Errors
/// Memory refused or failed.
pub async fn every_workspace(
    channel: &GrpcChannel,
    scope: &Scope,
) -> Result<Vec<String>, ModuleError> {
    Ok(workspaces(channel, scope)
        .await?
        .into_iter()
        .map(|workspace| workspace.workspace_id)
        .collect())
}

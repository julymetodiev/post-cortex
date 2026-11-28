// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Serving the daemon's gRPC routes.

use tracing::info;

/// Serve `routes` (the daemon's gRPC routes, [`crate::compose::grpc_routes`]:
/// `pcx.v1` over the capability services shared with MCP and REST, the
/// host's `pcx.module.v1` and the app's `pcx.views.v1`, behind the same
/// token) on `addr` until `shutdown` is cancelled; requests in flight then
/// finish.
///
/// # Errors
/// The address could not be bound or the server failed.
pub async fn start_grpc_server(
    routes: tonic::service::Routes,
    addr: std::net::SocketAddr,
    shutdown: tokio_util::sync::CancellationToken,
) -> Result<(), String> {
    info!("Starting gRPC server on {}", addr);
    tonic::transport::Server::builder()
        .add_routes(routes)
        .serve_with_shutdown(addr, shutdown.cancelled_owned())
        .await
        .map_err(|e| format!("gRPC server: {e}"))
}

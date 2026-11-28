// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The reach a call carries (`x-pcx-reach`, docs/connect.md 4a), read from
//! an HTTP request's headers or a gRPC call's metadata.

use pcx_module_api::metadata;
use tonic::Status;
use uuid::Uuid;

/// The reach an HTTP request carries; `None`: every workspace.
///
/// # Errors
/// `InvalidArgument` for a reach that is not workspace ids.
pub fn of_headers(headers: &http::HeaderMap) -> Result<Option<Vec<Uuid>>, Status> {
    of_value(headers.get(metadata::REACH).map(http::HeaderValue::to_str))
}

/// The reach a gRPC call carries; `None`: every workspace.
///
/// # Errors
/// `InvalidArgument` for a reach that is not workspace ids.
pub fn of_metadata(map: &tonic::metadata::MetadataMap) -> Result<Option<Vec<Uuid>>, Status> {
    of_value(
        map.get(metadata::REACH)
            .map(|value| value.to_str().map_err(|_| ())),
    )
}

/// The reach of a header's value, as text when it is.
fn of_value<E>(value: Option<Result<&str, E>>) -> Result<Option<Vec<Uuid>>, Status> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.map_err(|_| Status::invalid_argument("the call's reach is not text"))?;
    post_cortex_memory::reach::workspaces(&metadata::reach_of(value))
        .map(Some)
        .map_err(|e| Status::invalid_argument(e.to_string()))
}

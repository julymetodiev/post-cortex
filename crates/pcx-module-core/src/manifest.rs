// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a manifest says of the API and the modules it uses.

use crate::{ApiVersion, DocumentKind, Effect, Rpc, Visibility};

/// The module API version this crate implements.
pub const API_VERSION: ApiVersion = ApiVersion { major: 1, minor: 0 };

/// Whether a module built against `module` runs on a host speaking
/// `host`: the same major, and a minor the host knows.
#[must_use]
pub fn compatible(host: &ApiVersion, module: &ApiVersion) -> bool {
    host.major == module.major && module.minor <= host.minor
}

/// The entry of `Manifest.uses` that uses every module that runs (the
/// workflow module, docs/modules/workflow.md): what each call reaches is
/// still bounded by its grants and the host's checks.
pub const EVERY_MODULE: &str = "*";

/// Whether `uses`, a manifest's `uses`, names module `module` (or every
/// module).
#[must_use]
pub fn uses(uses: &[String], module: &str) -> bool {
    uses.iter().any(|u| u == module || u == EVERY_MODULE)
}

/// The gRPC path of `method` of `service`.
#[must_use]
pub fn rpc_path(service: &str, method: &str) -> String {
    format!("/{service}/{method}")
}

/// RPC `method` of `service` as a manifest names it: its tool (empty:
/// none), who may call it and what calling it does.
#[must_use]
pub fn rpc(service: &str, method: &str, tool: &str, visibility: Visibility, effect: Effect) -> Rpc {
    Rpc {
        method: rpc_path(service, method),
        tool: tool.to_string(),
        visibility: visibility.to_wire(),
        effect: effect.into(),
    }
}

/// Document kind `name` as a manifest declares it: its data's message
/// `r#type`, its title field, and whether search finds it (`None`: as the
/// host does by default).
#[must_use]
pub fn document_kind(
    name: &str,
    title_field: &str,
    searchable: Option<bool>,
    r#type: String,
) -> DocumentKind {
    DocumentKind {
        name: name.to_string(),
        title_field: title_field.to_string(),
        searchable,
        r#type,
    }
}

/// Every RPC of `service`, each `(method, tool, visibility, effect)` as
/// [`rpc`] takes them.
#[must_use]
pub fn rpcs(service: &str, rpcs: &[(&str, &str, Visibility, Effect)]) -> Vec<Rpc> {
    rpcs.iter()
        .map(|&(method, tool, visibility, effect)| rpc(service, method, tool, visibility, effect))
        .collect()
}

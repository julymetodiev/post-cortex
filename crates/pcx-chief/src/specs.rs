// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The chief's RPCs as tools (W23): `Ask` for any caller, the rest for
//! its view only.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The chief's service.
pub const SERVICE: &str = "pcx.chief.v1.Chief";

/// Each RPC of the service, its tool name, and whether only the view
/// calls it.
const RPCS: [(&str, &str, Visibility, Effect); 5] = [
    ("Ask", "chief_ask", Visibility::Both, Effect::External),
    ("GetRights", "chief_rights", Visibility::App, Effect::Read),
    ("ListTalks", "chief_talks", Visibility::App, Effect::Read),
    (
        "ListActions",
        "chief_actions",
        Visibility::App,
        Effect::Read,
    ),
    ("GetAction", "chief_action", Visibility::App, Effect::Read),
];

/// The gRPC path of `method` of the service.
pub fn path(method: &str) -> String {
    pcx_module_api::rpc_path(SERVICE, method)
}

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

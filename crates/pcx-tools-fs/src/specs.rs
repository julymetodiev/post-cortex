// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The RPCs of `tools-fs` as tools (W23), for agents and people alike.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The module's service.
pub const SERVICE: &str = "pcx.tools.fs.v1.Files";

/// Each RPC of the service and its tool name.
const RPCS: [(&str, &str, Visibility, Effect); 6] = [
    ("Read", "read", Visibility::Both, Effect::Read),
    ("Write", "write", Visibility::Both, Effect::Write),
    ("Edit", "edit", Visibility::Both, Effect::Write),
    ("ListDir", "list_dir", Visibility::Both, Effect::Read),
    ("Glob", "glob", Visibility::Both, Effect::Read),
    ("Grep", "grep", Visibility::Both, Effect::Read),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

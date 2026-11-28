// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The skills' RPCs as tools (W23), for agents and people alike.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The skills' service.
pub const SERVICE: &str = "pcx.skills.v1.Skills";

/// Each RPC of the service and its tool name.
const RPCS: [(&str, &str, Visibility, Effect); 4] = [
    ("AddSkill", "skill_add", Visibility::Both, Effect::Write),
    (
        "UpdateSkill",
        "skill_update",
        Visibility::Both,
        Effect::Write,
    ),
    ("ListSkills", "skill_list", Visibility::Both, Effect::Read),
    ("GetSkill", "skill_get", Visibility::Both, Effect::Read),
];

/// The gRPC path of `method` of the service.
pub fn path(method: &str) -> String {
    pcx_module_api::rpc_path(SERVICE, method)
}

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

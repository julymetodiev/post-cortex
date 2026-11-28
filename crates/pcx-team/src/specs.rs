// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The team's RPCs as tools (W23). Who is a member, with what authority,
//! and the trust a team has are a person's to say, so no agent raises its
//! own: those RPCs are for a person only.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The team's service.
pub const SERVICE: &str = "pcx.team.v1.Teams";

/// Each RPC of the service, its tool name, and whether only a person
/// calls it.
const RPCS: [(&str, &str, Visibility, Effect); 11] = [
    (
        "GetAutonomy",
        "autonomy_get",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "SetAutonomy",
        "autonomy_set",
        Visibility::App,
        Effect::Write,
    ),
    (
        "PauseAutonomy",
        "autonomy_pause",
        Visibility::App,
        Effect::Write,
    ),
    ("CreateTeam", "team_create", Visibility::App, Effect::Write),
    ("ListTeams", "team_list", Visibility::Both, Effect::Read),
    ("AddAgent", "agent_add", Visibility::App, Effect::Write),
    (
        "UpdateAgent",
        "agent_update",
        Visibility::App,
        Effect::Write,
    ),
    ("AddMember", "member_add", Visibility::App, Effect::Write),
    (
        "RemoveMember",
        "member_remove",
        Visibility::App,
        Effect::Write,
    ),
    ("ListWork", "work_list", Visibility::Both, Effect::Read),
    ("StopWork", "work_stop", Visibility::App, Effect::Write),
];

/// The gRPC path of `method` of the service.
pub fn path(method: &str) -> String {
    pcx_module_api::rpc_path(SERVICE, method)
}

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

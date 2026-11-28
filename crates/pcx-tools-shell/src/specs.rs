// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The RPCs of `tools-shell` as tools (W23), for agents and people alike.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The module's service.
pub const SERVICE: &str = "pcx.tools.shell.v1.Shell";

/// Each RPC of the service and its tool name.
const RPCS: [(&str, &str, Visibility, Effect); 6] = [
    ("Bash", "bash", Visibility::Both, Effect::External),
    (
        "TmuxStart",
        "tmux_start",
        Visibility::Both,
        Effect::External,
    ),
    ("TmuxRead", "tmux_read", Visibility::Both, Effect::Read),
    ("TmuxSend", "tmux_send", Visibility::Both, Effect::External),
    ("TmuxList", "tmux_list", Visibility::Both, Effect::Read),
    ("TmuxKill", "tmux_kill", Visibility::Both, Effect::External),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

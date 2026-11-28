// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The RPCs of `tools-git` as tools (W23), for agents and people alike.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The module's service.
pub const SERVICE: &str = "pcx.tools.git.v1.Git";

/// Each RPC of the service and its tool name.
const RPCS: [(&str, &str, Visibility, Effect); 10] = [
    ("Status", "git_status", Visibility::Both, Effect::Read),
    ("Diff", "git_diff", Visibility::Both, Effect::Read),
    ("Log", "git_log", Visibility::Both, Effect::Read),
    ("Branches", "git_branches", Visibility::Both, Effect::Read),
    (
        "CreateBranch",
        "git_branch",
        Visibility::Both,
        Effect::Write,
    ),
    ("Switch", "git_switch", Visibility::Both, Effect::Write),
    ("Commit", "git_commit", Visibility::Both, Effect::Write),
    (
        "BranchCommits",
        "git_branch_commits",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "AddWorktree",
        "git_worktree_add",
        Visibility::Both,
        Effect::Write,
    ),
    // It changes a remote outside pcx.
    ("Push", "git_push", Visibility::Both, Effect::External),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

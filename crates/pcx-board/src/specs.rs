// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board's RPCs as tools (W23): changing a board, and approving,
//! declining, revoking and listing the decisions to approve, are a
//! person's only.

use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;

/// The board's service.
pub const SERVICE: &str = "pcx.board.v1.Boards";

/// Each RPC of the service, its tool name, and whether only a person
/// calls it.
const RPCS: [(&str, &str, Visibility, Effect); 18] = [
    (
        "CreateBoard",
        "board_create",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "UpdateBoard",
        "board_update",
        Visibility::App,
        Effect::Write,
    ),
    ("ListBoards", "board_list", Visibility::Both, Effect::Read),
    ("AddTask", "task_add", Visibility::Both, Effect::Write),
    ("UpdateTask", "task_update", Visibility::Both, Effect::Write),
    ("MoveTask", "task_move", Visibility::Both, Effect::Write),
    ("ListTasks", "task_list", Visibility::Both, Effect::Read),
    ("GetTask", "task_get", Visibility::Both, Effect::Read),
    ("CheckTask", "task_check", Visibility::Both, Effect::Write),
    ("AddComment", "comment", Visibility::Both, Effect::Write),
    (
        "UpdateComment",
        "comment_update",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "DeleteComment",
        "comment_delete",
        Visibility::Both,
        Effect::Write,
    ),
    ("Decide", "decide", Visibility::Both, Effect::Write),
    (
        "ApproveDecision",
        "approve_decision",
        Visibility::App,
        Effect::Write,
    ),
    (
        "RevokeApproval",
        "revoke_approval",
        Visibility::App,
        Effect::Write,
    ),
    (
        "DeclineDecision",
        "decline_decision",
        Visibility::App,
        Effect::Write,
    ),
    (
        "WithdrawDecision",
        "withdraw_decision",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "ListDecisions",
        "decision_list",
        Visibility::App,
        Effect::Read,
    ),
];

/// The gRPC path of `method` of the service.
pub fn path(method: &str) -> String {
    pcx_module_api::rpc_path(SERVICE, method)
}

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

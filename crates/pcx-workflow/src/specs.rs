// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The workflow module's RPCs as tools (docs/modules/workflow.md, tools),
//! the events it emits, and its document kinds as its manifest declares
//! them.

use pcx_module_api::DocumentKind;
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::{EmittedEvent, Rpc};
use post_cortex_proto::workflow::{Run, RunEnded, StateEntry, Step, Workflow};
use prost::Name;

use crate::domain::{RUN_KIND, STATE_KIND, STEP_KIND, WORKFLOW_KIND};
use crate::service::engine::events;

/// The module's service.
pub const SERVICE: &str = "pcx.workflow.v1.Workflows";

/// Each RPC of the service, its tool name and its effect: a run may do
/// anything its grants allow (`external`), the writes are `write`, a dry
/// run only reads. The last two only the app calls, not tools (the
/// editor): a run followed as it goes, and a data block previewed over a
/// run's steps.
const RPCS: [(&str, &str, Visibility, Effect); 15] = [
    (
        "CreateWorkflow",
        "workflow_create",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "UpdateWorkflow",
        "workflow_update",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "DeleteWorkflow",
        "workflow_delete",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "ValidateWorkflow",
        "workflow_validate",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "ListWorkflows",
        "workflow_list",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "ListTools",
        "workflow_tools",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "ListTemplates",
        "workflow_templates",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "InstallTemplate",
        "workflow_install",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "RunWorkflow",
        "workflow_run",
        Visibility::Both,
        Effect::External,
    ),
    (
        "DryRunWorkflow",
        "workflow_dry_run",
        Visibility::Both,
        Effect::Read,
    ),
    ("ListRuns", "workflow_runs", Visibility::Both, Effect::Read),
    ("GetRun", "workflow_run_get", Visibility::Both, Effect::Read),
    (
        "CancelRun",
        "workflow_cancel",
        Visibility::Both,
        Effect::Write,
    ),
    ("WatchRun", "", Visibility::App, Effect::Read),
    ("PreviewBlock", "", Visibility::App, Effect::Read),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

/// The events it emits.
pub fn emits() -> Vec<EmittedEvent> {
    [
        (events::SUCCEEDED, "A run of a workflow succeeded."),
        (
            events::FAILED,
            "A run of a workflow failed or was cancelled.",
        ),
        (events::FAILING, "Three runs of a workflow failed in a row."),
    ]
    .map(|(name, description)| EmittedEvent {
        name: name.to_string(),
        r#type: RunEnded::full_name(),
        description: description.to_string(),
    })
    .to_vec()
}

/// Its kinds: a workflow titled by its name and searched; its runs, their
/// steps and its store kept out of search.
pub fn document_kinds() -> Vec<DocumentKind> {
    let kind = pcx_module_api::document_kind;
    vec![
        kind(WORKFLOW_KIND, "name", None, Workflow::full_name()),
        kind(RUN_KIND, "workflow", Some(false), Run::full_name()),
        kind(STEP_KIND, "block", Some(false), Step::full_name()),
        kind(STATE_KIND, "key", Some(false), StateEntry::full_name()),
    ]
}

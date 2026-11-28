// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The scheduler's RPCs as tools (W28), for agents and people alike, and
//! its document kinds as its manifest declares them.

use pcx_module_api::DocumentKind;
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::module::Rpc;
use post_cortex_proto::scheduler::{Job, Run};
use prost::Name;

use crate::domain::Kind;

/// The scheduler's service.
pub const SERVICE: &str = "pcx.scheduler.v1.Scheduler";

/// Each RPC of the service and its tool name.
const RPCS: [(&str, &str, Visibility, Effect); 7] = [
    ("AddJob", "job_add", Visibility::Both, Effect::Write),
    ("UpdateJob", "job_update", Visibility::Both, Effect::Write),
    ("ListJobs", "job_list", Visibility::Both, Effect::Read),
    ("RemoveJob", "job_remove", Visibility::Both, Effect::Write),
    ("RunJob", "job_run", Visibility::Both, Effect::External),
    ("ListRuns", "run_list", Visibility::Both, Effect::Read),
    ("JobHealth", "job_health", Visibility::Both, Effect::Read),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

/// Its kinds: a job titled by its name, a run by its job's name.
pub fn document_kinds() -> Vec<DocumentKind> {
    Kind::ALL
        .iter()
        .map(|kind| DocumentKind {
            name: kind.name().to_string(),
            title_field: "name".to_string(),
            searchable: None,
            r#type: match kind {
                Kind::Job => Job::full_name(),
                Kind::Run => Run::full_name(),
            },
        })
        .collect()
}

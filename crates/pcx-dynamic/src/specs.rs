// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The `dynamic` module's RPCs as tools, its document kind, its events.

use pcx_module_api::DocumentKind;
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::dynamic::{DynamicModule, VersionApproved, VersionRemoved};
use post_cortex_proto::module::{EmittedEvent, Rpc};
use prost::Name;

use crate::domain::{KIND_NAME, MODULE_ID};

/// The module's service.
pub const SERVICE: &str = "pcx.dynamic.v1.Dynamic";

/// The event of a version approved.
pub const VERSION_APPROVED: &str = "dynamic.version_approved";
/// The event of a module removed.
pub const VERSION_REMOVED: &str = "dynamic.version_removed";

/// Each RPC, its tool (none: no agent calls it), whether only its view calls
/// that tool, and its effect. An agent reads with `Get` and writes with
/// `Install`.
const RPCS: [(&str, &str, Visibility, Effect); 7] = [
    (
        "Install",
        "dynamic_install",
        Visibility::Both,
        Effect::External,
    ),
    ("List", "dynamic_list", Visibility::Both, Effect::Read),
    ("Get", "dynamic_get", Visibility::Both, Effect::Read),
    ("Edit", "dynamic_edit", Visibility::App, Effect::External),
    ("Files", "dynamic_files", Visibility::App, Effect::Read),
    ("Remove", "dynamic_remove", Visibility::Both, Effect::Write),
    ("ListApproved", "", Visibility::Both, Effect::Read),
];

/// An RPC's path.
#[must_use]
pub fn path(method: &str) -> String {
    pcx_module_api::rpc_path(SERVICE, method)
}

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

/// Its kind: a module titled by its id, found by search.
pub fn document_kinds() -> Vec<DocumentKind> {
    vec![DocumentKind {
        name: KIND_NAME.to_string(),
        title_field: "id".to_string(),
        searchable: None,
        r#type: DynamicModule::full_name(),
    }]
}

/// The events it emits.
pub fn emits() -> Vec<EmittedEvent> {
    vec![
        EmittedEvent {
            name: VERSION_APPROVED.to_string(),
            r#type: VersionApproved::full_name(),
            description: format!("A {MODULE_ID} module's version was approved."),
        },
        EmittedEvent {
            name: VERSION_REMOVED.to_string(),
            r#type: VersionRemoved::full_name(),
            description: format!("A {MODULE_ID} module was removed."),
        },
    ]
}

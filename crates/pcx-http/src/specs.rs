// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The http module's RPCs as tools (docs/modules/http.md, tools), and its
//! log's and presets' document kinds as its manifest declares them.

use pcx_module_api::DocumentKind;
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::http::{Call, Preset};
use post_cortex_proto::module::Rpc;
use prost::Name;

use crate::domain::{CALL_KIND, PRESET_KIND};

/// The module's service.
pub const SERVICE: &str = "pcx.http.v1.Http";

/// Each RPC of the service, its tool name, its effect, and whether only a
/// person calls it (the panel's test button).
const RPCS: [(&str, &str, Visibility, Effect); 9] = [
    ("Get", "http_get", Visibility::Both, Effect::Read),
    (
        "Request",
        "http_request",
        Visibility::Both,
        Effect::External,
    ),
    (
        "ListConnections",
        "http_connections",
        Visibility::Both,
        Effect::Read,
    ),
    ("TestConnection", "http_test", Visibility::App, Effect::Read),
    (
        "ListPresets",
        "http_presets_list",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "GetPreset",
        "http_presets_get",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "SavePreset",
        "http_presets_save",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "DeletePreset",
        "http_presets_delete",
        Visibility::Both,
        Effect::Write,
    ),
    ("ListLog", "http_log", Visibility::Both, Effect::Read),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

/// Its kinds: a call titled by its method and host, kept out of search; a
/// preset titled by its name.
pub fn document_kinds() -> Vec<DocumentKind> {
    vec![
        DocumentKind {
            name: CALL_KIND.to_string(),
            title_field: "title".to_string(),
            searchable: Some(false),
            r#type: Call::full_name(),
        },
        DocumentKind {
            name: PRESET_KIND.to_string(),
            title_field: "name".to_string(),
            searchable: None,
            r#type: Preset::full_name(),
        },
    ]
}

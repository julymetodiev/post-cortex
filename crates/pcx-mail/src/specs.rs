// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The mail module's RPCs as tools (docs/modules/mail.md), and its log's
//! document kind as its manifest declares it.

use pcx_module_api::DocumentKind;
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::mail::{Sent, Template};
use post_cortex_proto::module::Rpc;
use prost::Name;

use crate::domain::SENT_KIND;
use crate::domain::template::TEMPLATE_KIND;

/// The module's service.
pub const SERVICE: &str = "pcx.mail.v1.Mail";

/// Each RPC of the service, its tool name, its effect, and whether only a
/// person calls it (the panel's test button).
const RPCS: [(&str, &str, Visibility, Effect); 7] = [
    ("Send", "mail_send", Visibility::Both, Effect::External),
    ("Test", "mail_test", Visibility::App, Effect::External),
    ("ListLog", "mail_log", Visibility::Both, Effect::Read),
    (
        "ListTemplates",
        "mail_templates_list",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "GetTemplate",
        "mail_templates_get",
        Visibility::Both,
        Effect::Read,
    ),
    (
        "SaveTemplate",
        "mail_templates_save",
        Visibility::Both,
        Effect::Write,
    ),
    (
        "PreviewTemplate",
        "mail_templates_preview",
        Visibility::Both,
        Effect::Read,
    ),
];

/// Every RPC of the module, as its manifest names it.
pub fn rpcs() -> Vec<Rpc> {
    pcx_module_api::rpcs(SERVICE, &RPCS)
}

/// Its kinds: a send titled by its subject, kept out of search; a
/// template titled by its name.
pub fn document_kinds() -> Vec<DocumentKind> {
    vec![
        DocumentKind {
            name: SENT_KIND.to_string(),
            title_field: "subject".to_string(),
            searchable: Some(false),
            r#type: Sent::full_name(),
        },
        DocumentKind {
            name: TEMPLATE_KIND.to_string(),
            title_field: "name".to_string(),
            searchable: None,
            r#type: Template::full_name(),
        },
    ]
}

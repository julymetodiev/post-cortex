// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What the manifest declares: the chief's document kinds (each one's
//! message of `pcx.chief.v1` and its title field, W23).

use pcx_module_api::DocumentKind;
use prost::Name;

use crate::domain::{Action, Day, Kind, Talk};

/// `kind` as the manifest declares it: its data's message and its title
/// field.
fn declared(kind: Kind) -> DocumentKind {
    let (r#type, title_field) = match kind {
        Kind::Talk => (Talk::full_name(), "asked_by"),
        Kind::Action => (Action::full_name(), "tool"),
        Kind::Day => (Day::full_name(), "date"),
    };
    pcx_module_api::document_kind(kind.name(), title_field, None, r#type)
}

/// Every kind, as the manifest declares it.
pub fn document_kinds() -> Vec<DocumentKind> {
    Kind::ALL.map(declared).to_vec()
}

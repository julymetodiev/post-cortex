// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The team's document kinds as its manifest declares them: each kind's
//! message of `pcx.team.v1` and its title field (W23).

use pcx_module_api::DocumentKind;
use prost::Name;

use crate::autonomy::Autonomy;
use crate::domain::{Agent, Kind, Team, Work};

/// `kind` as the manifest declares it: its data's message and its title
/// field.
fn declared(kind: Kind) -> DocumentKind {
    let (r#type, title_field) = match kind {
        Kind::Team => (Team::full_name(), "name"),
        Kind::Agent => (Agent::full_name(), "name"),
        Kind::Autonomy => (Autonomy::full_name(), "team"),
        Kind::Work => (Work::full_name(), "agent"),
    };
    pcx_module_api::document_kind(kind.name(), title_field, None, r#type)
}

/// Every kind, as the manifest declares it.
pub fn document_kinds() -> Vec<DocumentKind> {
    Kind::ALL.map(declared).to_vec()
}

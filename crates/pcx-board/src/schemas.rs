// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board's document kinds as its manifest declares them: each kind's
//! message of `pcx.board.v1` and its title field (W23).

use pcx_module_api::DocumentKind;
use prost::Name;

use crate::domain::{Board, Comment, Decision, Kind, Task};

/// `kind` as the manifest declares it: its data's message and its title
/// field.
fn declared(kind: Kind) -> DocumentKind {
    let (r#type, title_field) = match kind {
        Kind::Board => (Board::full_name(), "name"),
        Kind::Task => (Task::full_name(), "title"),
        Kind::Comment => (Comment::full_name(), "title"),
        Kind::Decision => (Decision::full_name(), "what"),
    };
    pcx_module_api::document_kind(kind.name(), title_field, None, r#type)
}

/// Every kind, as the manifest declares it.
pub fn document_kinds() -> Vec<DocumentKind> {
    Kind::ALL.map(declared).to_vec()
}

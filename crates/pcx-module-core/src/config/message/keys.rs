// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a configuration's texts name, as its check reads them: a
//! workspace's or a board's id, and the keys of a list's elements.

use std::collections::HashSet;

use prost_reflect::{FieldDescriptor, Value as Field};

use crate::config::ConfigError;
use crate::name::is_slug;

/// Whether `id` is a workspace id: a 36-char UUID.
pub fn uuid_text(id: &str) -> bool {
    id.len() == 36 && uuid::Uuid::try_parse(id).is_ok()
}

/// Check the keys of a list's `elements`: each names its element (1 to
/// 64 of a-z, 0-9, '-') and no two are the same.
///
/// # Errors
/// The first key at fault, at `named[<i>].<key>`.
pub fn check_keys(
    elements: &[Field],
    key: &FieldDescriptor,
    named: &str,
) -> Result<(), ConfigError> {
    let mut seen = HashSet::new();
    for (i, element) in elements.iter().enumerate() {
        let Field::Message(element) = element else {
            continue;
        };
        let name = element.get_field(key);
        let field = format!("{named}[{i}].{}", key.name());
        let Some(name) = name.as_str().filter(|n| is_slug(n)) else {
            return Err(ConfigError {
                field,
                reason: "names its element: 1 to 64 of a-z, 0-9 and '-'".to_string(),
            });
        };
        if !seen.insert(name.to_string()) {
            return Err(ConfigError {
                field,
                reason: format!("{name} names two elements"),
            });
        }
    }
    Ok(())
}

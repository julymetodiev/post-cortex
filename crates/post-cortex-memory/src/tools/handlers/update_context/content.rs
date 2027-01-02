// Copyright (c) 2025, 2026 Julius ML
// MIT License

//! The write tool's `content` map into a record's typed content.

use std::collections::HashMap;

use post_cortex_core::core::context_update::{UpdateContent, UpdateType};

/// Read the content keys for a parsed interaction type.
pub fn build(interaction_type: UpdateType, content: &HashMap<String, String>) -> UpdateContent {
    let (titles, descriptions) = crate::tools::args::content_keys(interaction_type);
    let first = |keys: &[&'static str]| {
        keys.iter()
            .copied()
            .find(|key| content.get(*key).is_some_and(|v| !v.trim().is_empty()))
    };
    let title = first(titles);
    let description = first(descriptions);
    let keep_detail = |key: &str| {
        match (interaction_type, key) {
            // Keep the other path even when both were supplied.
            (UpdateType::CodeChanged, "file" | "file_path") => Some(key) != title,
            (UpdateType::RequirementAdded, "priority") => false,
            _ => !titles.contains(&key) && !descriptions.contains(&key),
        }
    };
    UpdateContent {
        title: title.map(|key| content[key].clone()).unwrap_or_default(),
        description: description
            .map(|key| content[key].clone())
            .unwrap_or_default(),
        details: content
            .iter()
            .filter(|(key, _)| keep_detail(key))
            .map(|(key, value)| format!("{key}: {value}"))
            .collect(),
        examples: vec![],
        implications: vec![],
    }
}

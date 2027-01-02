// Copyright (c) 2025, 2026 Julius ML
// MIT License

//! The write tool's `content` map into a record's typed content.

use std::collections::HashMap;

use post_cortex_core::core::context_update::{UpdateContent, UpdateType};

/// Read the content keys for a parsed interaction type.
pub fn build(interaction_type: UpdateType, content: &HashMap<String, String>) -> UpdateContent {
    let extract_extras = |exclude_keys: &[&str]| -> Vec<String> {
        content
            .iter()
            .filter(|(k, _)| !exclude_keys.contains(&k.as_str()))
            .map(|(k, v)| format!("{}: {}", k, v))
            .collect()
    };

    let resolve_slot = |preferred: &[&str], fallback_keys: &[&str]| -> String {
        for k in preferred.iter().chain(fallback_keys.iter()) {
            if let Some(v) = content.get(*k)
                && !v.trim().is_empty()
            {
                return v.clone();
            }
        }
        String::new()
    };

    let (title, description, details) = match interaction_type {
        UpdateType::QuestionAnswered => {
            let title = resolve_slot(&["question"], &["title"]);
            let description = resolve_slot(&["answer"], &["description"]);
            let details = extract_extras(&["question", "answer", "title", "description"]);
            (title, description, details)
        }
        UpdateType::CodeChanged => {
            let title = resolve_slot(&["file_path", "file"], &["title", "description"]);
            let description = resolve_slot(
                &["changes", "diff", "change_type", "change"],
                &["description"],
            );
            // The `file` key the title came from; the other, when both are
            // given, stays in the details, so no path it names is lost.
            let title_key = ["file_path", "file"]
                .into_iter()
                .find(|k| content.get(*k).is_some_and(|v| !v.trim().is_empty()));
            let used: Vec<&str> = title_key
                .into_iter()
                .chain([
                    "title",
                    "description",
                    "changes",
                    "diff",
                    "change_type",
                    "change",
                ])
                .collect();
            let details = extract_extras(&used);
            (title, description, details)
        }
        UpdateType::ProblemSolved => {
            let title = resolve_slot(&["problem"], &["title"]);
            let description = resolve_slot(&["solution"], &["description"]);
            let details = extract_extras(&["problem", "solution", "title", "description"]);
            (title, description, details)
        }
        UpdateType::DecisionMade => {
            let title = resolve_slot(&["decision"], &["title"]);
            let description = resolve_slot(&["rationale"], &["description"]);
            let details = extract_extras(&["decision", "rationale", "title", "description"]);
            (title, description, details)
        }
        UpdateType::RequirementAdded => {
            let title = resolve_slot(&["requirement"], &["title"]);
            let description = resolve_slot(&["description"], &[]);
            let details = extract_extras(&["requirement", "priority", "title", "description"]);
            (title, description, details)
        }
        UpdateType::ConceptDefined => {
            let title = resolve_slot(&["concept"], &["title"]);
            let description = resolve_slot(&["definition"], &["description"]);
            let details = extract_extras(&["concept", "definition", "title", "description"]);
            (title, description, details)
        }
    };

    UpdateContent {
        title,
        description,
        details,
        examples: vec![],
        implications: vec![],
    }
}

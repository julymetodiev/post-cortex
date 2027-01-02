// Copyright (c) 2025, 2026 Julius ML
// MIT License

//! Arguments of the `update_conversation_context` tool. The schemars attributes are the tool's
//! published input schema, pinned by the daemon's `tools_list.json`.

use crate::tools::wire::WireName;
use post_cortex_core::core::context_update::{RelationType, UpdateType};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The names `check::interaction_type` accepts for single and bulk writes.
fn interaction_types() -> Vec<&'static str> {
    crate::tools::wire::list::<UpdateType>()
}

/// Title and description keys in read order. The examples use the first
/// key of each list, while the handler also accepts the fallbacks.
pub fn content_keys(kind: UpdateType) -> (&'static [&'static str], &'static [&'static str]) {
    match kind {
        UpdateType::QuestionAnswered => (&["question", "title"], &["answer", "description"]),
        UpdateType::ProblemSolved => (&["problem", "title"], &["solution", "description"]),
        UpdateType::CodeChanged => (
            &["file_path", "file", "title", "description"],
            &["changes", "diff", "change_type", "change", "description"],
        ),
        UpdateType::DecisionMade => (&["decision", "title"], &["rationale", "description"]),
        UpdateType::ConceptDefined => (&["concept", "title"], &["definition", "description"]),
        UpdateType::RequirementAdded => (&["requirement", "title"], &["description"]),
    }
}

fn write_examples() -> Vec<serde_json::Value> {
    UpdateType::ALL
        .iter()
        .map(|&kind| {
            let (titles, descriptions) = content_keys(kind);
            let (title, description) = match kind {
                UpdateType::QuestionAnswered => ("Where are summaries cached?", "In memory"),
                UpdateType::ProblemSolved => ("Stale summaries", "Evict the entry on write"),
                UpdateType::CodeChanged => ("src/cache.rs", "Expire summaries after one minute"),
                UpdateType::DecisionMade => ("Cache summaries", "Avoid repeated reads"),
                UpdateType::ConceptDefined => ("Summary cache", "Stores summaries by session ID"),
                UpdateType::RequirementAdded => ("Limit cache size", "Keep at most 100 summaries"),
            };
            serde_json::json!({
                "session_id": "00000000-0000-4000-8000-000000000001",
                "dry_run": true,
                "interaction_type": kind.wire(),
                "content": {(titles[0]): title, (descriptions[0]): description},
                "entities": [{"name": "Summary service"}, {"name": "Summary cache"}],
                "relations": [{
                    "from_entity": "Summary service",
                    "to_entity": "Summary cache",
                    "relation_type": RelationType::DependsOn.wire(),
                    "context": "The service reads cached summaries"
                }]
            })
        })
        .collect()
}

/// The relation types, as accepted by `wire::relations`.
fn relation_types() -> Vec<&'static str> {
    crate::tools::wire::list::<RelationType>()
}

/// A field the contract requires carries no `default`, though serde still
/// tolerates its absence (the validator then names what is missing): an
/// advertised default would read as permission to omit it.
fn no_default(schema: &mut schemars::Schema) {
    if let Some(object) = schema.as_object_mut() {
        object.remove("default");
    }
}

/// One update of a bulk write.
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[schemars(extend(
    "required" = ["interaction_type", "content", "entities", "relations"]
))]
pub struct ContextUpdateItem {
    /// Interaction type classifier (e.g., `qa`, `decision_made`).
    #[schemars(
        description = r#"The kind of update; the values are this field's enum. The keys of `content` are chosen by it."#,
        extend("enum" = interaction_types())
    )]
    pub interaction_type: String,
    /// Key-value content payload for the update.
    #[schemars(
        description = r#"Key-value pairs; every value is a string (stringify nested JSON). Its title and description come from the type's keys: qa question, answer; decision_made decision, rationale; problem_solved problem, solution; code_change file (or file_path), changes (or diff, change); requirement_added requirement, description; concept_defined concept, definition. title and description stand in for either; at least one of the two must be given. Other keys are kept as details."#
    )]
    pub content: std::collections::HashMap<String, String>,
    /// Named entities mentioned in this update. Required by the canonical
    /// write path so the entity graph is never silently empty.
    #[serde(default)]
    #[schemars(
        length(min = 1),
        transform = no_default,
        description = r#"The entities this update mentions; at least one. Every endpoint of `relations` must be named here."#
    )]
    pub entities: Vec<EntityItem>,
    /// Relations between the entities listed above.
    #[serde(default)]
    #[schemars(
        length(min = 1),
        transform = no_default,
        description = r#"At least one relation between the entities above; both `from_entity` and `to_entity` must be names from `entities`."#
    )]
    pub relations: Vec<RelationItem>,
    /// Optional code location reference.
    #[schemars(
        description = r#"Optional code location: "src/main.rs:42" or {"file", "line", "function"}."#
    )]
    pub code_reference: Option<serde_json::Value>,
    /// Captured messages the update was drawn from.
    #[schemars(
        description = r#"Optional: content ids of this session's captured messages it was drawn from (e.g. "message:12"); each must exist."#
    )]
    #[serde(default)]
    pub derived_from: Option<Vec<String>>,
    /// When the fact started to hold.
    #[schemars(
        description = r#"When the fact started to hold, if not now (RFC 3339 or YYYY-MM-DD); optional."#
    )]
    #[serde(default)]
    pub valid_from: Option<String>,
    /// Earlier records this one replaces.
    #[schemars(
        description = r#"Optional: entry ids of this session's records it replaces; they stay in the history, marked as ended."#
    )]
    #[serde(default)]
    pub supersedes: Option<Vec<String>>,
    /// How sure the writer is.
    #[schemars(description = r#"How sure you are, 0..1; optional."#)]
    #[serde(default)]
    pub confidence: Option<f32>,
}

/// Request payload for the `update_conversation_context` tool. Either a bulk
/// write (`updates`, each item carrying its own four fields) or a single one
/// (`interaction_type`, `content`, `entities`, `relations`).
#[derive(Deserialize, JsonSchema, Debug)]
#[schemars(extend("examples" = write_examples()))]
pub struct UpdateConversationContextRequest {
    /// Session UUID to add context to.
    #[schemars(description = r#"Session UUID (from the session tool or search results)."#)]
    pub session_id: String,
    /// Interaction type for single-update mode.
    #[schemars(
        description = r#"Single update only: the kind of update; the values are this field's enum. The keys of `content` are chosen by it. Required unless updates is given."#,
        extend("enum" = interaction_types())
    )]
    pub interaction_type: Option<String>,
    /// Key-value content for single-update mode.
    #[schemars(
        description = r#"Single update: key-value pairs; every value is a string (stringify nested JSON). Its title and description come from the type's keys: qa question, answer; decision_made decision, rationale; problem_solved problem, solution; code_change file (or file_path), changes (or diff, change); requirement_added requirement, description; concept_defined concept, definition. title and description stand in for either; at least one of the two must be given. Other keys are kept as details. Required unless updates is given."#
    )]
    pub content: Option<std::collections::HashMap<String, String>>,
    /// Named entities mentioned in this update (single-update mode).
    /// Required by the canonical write path.
    #[serde(default)]
    #[schemars(
        length(min = 1),
        transform = no_default,
        description = r#"Single update only: the entities it mentions; at least one. Every endpoint of `relations` must be named here. Required unless updates is given; omit it then, each item carries its own."#
    )]
    pub entities: Vec<EntityItem>,
    /// Relations between the entities listed above (single-update mode).
    #[serde(default)]
    #[schemars(
        length(min = 1),
        transform = no_default,
        description = r#"Single update only: at least one relation between the entities above; both endpoints must be names from `entities`. Required unless updates is given; omit it then, each item carries its own."#
    )]
    pub relations: Vec<RelationItem>,
    /// Optional code reference for single-update mode.
    #[schemars(
        description = r#"Optional code location: "src/main.rs:42" or {"file", "line", "function"}."#
    )]
    pub code_reference: Option<serde_json::Value>,
    /// Captured messages the update was drawn from.
    #[schemars(
        description = r#"Optional: content ids of this session's captured messages it was drawn from (e.g. "message:12"); each must exist."#
    )]
    #[serde(default)]
    pub derived_from: Option<Vec<String>>,
    /// When the fact started to hold.
    #[schemars(
        description = r#"When the fact started to hold, if not now (RFC 3339 or YYYY-MM-DD); optional."#
    )]
    #[serde(default)]
    pub valid_from: Option<String>,
    /// Earlier records this one replaces.
    #[schemars(
        description = r#"Optional: entry ids of this session's records it replaces; they stay in the history, marked as ended."#
    )]
    #[serde(default)]
    pub supersedes: Option<Vec<String>>,
    /// How sure the writer is.
    #[schemars(description = r#"How sure you are, 0..1; optional."#)]
    #[serde(default)]
    pub confidence: Option<f32>,
    /// Bulk update array; overrides single-update fields when present.
    #[schemars(
        description = r#"Bulk: several updates, each with its own interaction_type, content, entities and relations. When given, the single-update fields are ignored."#
    )]
    pub updates: Option<Vec<ContextUpdateItem>>,
    /// Validate without persisting when `true`.
    #[schemars(description = r#"Validate and preview without storing anything."#)]
    pub dry_run: Option<bool>,
    /// Who writes the update(s).
    #[schemars(
        description = r#"Who writes it: your agent name, the user, a teammate (optional). Default: the connection's X-PCX-Author header, else the MCP client's name unless that only names an SDK. Shown in results and usable as a search filter."#
    )]
    pub author: Option<String>,
}

/// An entity an update mentions.
#[derive(Serialize, Deserialize, Debug, JsonSchema, Clone)]
pub struct EntityItem {
    /// Its unique name.
    pub name: String,
    /// concept (the default, also for an unknown value), technology,
    /// problem, solution, decision or code_component.
    #[serde(default = "default_entity_type")]
    pub entity_type: String,
}

fn default_entity_type() -> String {
    "concept".to_string()
}

/// A relation between two entities of the same update.
#[derive(Serialize, Deserialize, Debug, JsonSchema, Clone)]
pub struct RelationItem {
    /// An entity of the update, by name.
    #[schemars(
        description = r#"The subject entity, by name. It must be one of the `name`s in the same update's `entities`."#
    )]
    pub from_entity: String,
    /// Another entity of the update, by name.
    #[schemars(
        description = r#"The object entity, by name. It must be one of the `name`s in the same update's `entities`."#
    )]
    pub to_entity: String,
    /// depends_on, implements, caused_by, leads_to, related_to, required_by,
    /// conflicts_with or solves; another value is refused.
    #[schemars(
        description = r#"The kind of relation; the values are this field's enum. Another value is refused."#,
        extend("enum" = relation_types())
    )]
    pub relation_type: String,
    /// Why it holds.
    #[schemars(
        length(min = 1),
        description = "Why it holds; required: a relation without it is refused, and the whole update with it."
    )]
    pub context: String,
}

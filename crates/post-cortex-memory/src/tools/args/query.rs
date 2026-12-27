// Copyright (c) 2025, 2026 Julius ML
// MIT License

//! Arguments of the `query_conversation_context` tool. The schemars attributes are the tool's
//! published input schema, pinned by the daemon's `tools_list.json`.

use schemars::JsonSchema;
use serde::Deserialize;

/// The query types, as the operation table routes them.
fn query_types() -> Vec<&'static str> {
    crate::tools::operations::mcp_values("query_conversation_context")
}

/// Request payload for the `query_conversation_context` tool.
#[derive(Deserialize, JsonSchema, Debug)]
pub struct QueryConversationContextRequest {
    /// Session UUID to query.
    #[schemars(description = "Session ID")]
    pub session_id: String,
    /// Query type selector.
    #[schemars(
        description = "Query type. Pass arguments in parameters. entity_context and get_entity_context both take entity_name, as do related_entities and find_related_entities. For a network, get_entity_network takes entity_name and max_depth, while entity_network takes center_entity, max_entities and max_relationships. Other parameters: find_related_content (topic, max_results), key_insights (limit), record (entry_id: one record whole, e.g. one a semantic_search snippet cut). Graph views (JSON; add workspace_id to view a whole workspace): entity (entity, limit: records, decisions, relations, aliases), impact (entity, depth: who depends on it plus valid decisions/requirements/problems about them, a pre-change risk report), topics (limit, per_topic: entity communities with key decisions), lineage (entity, depth: problem -> decision -> consequences in time order), radar (limit, include_dismissed: unsolved problems, decisions without rationale, open questions, stale entities, possible aliases; items dismissed with manage_workspace dismiss_radar_item are left out and listed under dismissed unless include_dismissed=true), file (path, depth: past problems, decisions and dependents of a source file).",
        extend("enum" = query_types())
    )]
    pub query_type: String,
    /// Key-value query parameters.
    #[schemars(description = "Query parameters as key-value pairs")]
    pub parameters: std::collections::HashMap<String, String>,
}

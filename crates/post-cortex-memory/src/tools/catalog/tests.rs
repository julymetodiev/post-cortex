// Copyright (c) 2025, 2026 Julius ML
// MIT License

use super::*;

/// Optional fields stay `"nullable": true` (no `type` arrays with null) and
/// no schema carries `$schema`.
#[test]
fn schemas_keep_their_published_form() {
    let catalog = ToolCatalog::build().unwrap();
    for tool in catalog.tools() {
        let text = Value::Object(tool.input_schema.clone()).to_string();
        assert!(!text.contains("\"$schema\""), "{}: {text}", tool.name);
        assert!(!text.contains("\"null\""), "{}: {text}", tool.name);
        assert_eq!(tool.input_schema["type"], "object");
    }
}

/// The catalog has exactly the tools of the operation table.
#[test]
fn the_catalog_is_the_table() {
    let catalog = ToolCatalog::build().unwrap();
    let mut table = crate::tools::operations::mcp_tools();
    let mut names: Vec<&str> = catalog.tools().iter().map(|t| t.name.as_str()).collect();
    table.sort_unstable();
    names.sort_unstable();
    assert_eq!(names, table);
}

/// A relation's `context` is required and not empty in the schema a model
/// reads, as the memory refuses one without it.
#[test]
fn a_relations_context_is_required_and_not_empty() {
    let catalog = ToolCatalog::build().unwrap();
    let relation = &write_tool(&catalog).input_schema["$defs"]["RelationItem"];
    assert!(
        relation["required"]
            .as_array()
            .unwrap()
            .contains(&Value::from("context")),
        "{relation}"
    );
    assert_eq!(
        relation["properties"]["context"]["minLength"], 1,
        "{relation}"
    );
}

fn write_tool(catalog: &ToolCatalog) -> &ToolSpec {
    catalog
        .tools()
        .iter()
        .find(|t| t.name == "update_conversation_context")
        .unwrap_or_else(|| panic!("no update_conversation_context in the catalog"))
}

#[test]
fn write_examples_cover_each_published_type_once() {
    let catalog = ToolCatalog::build().unwrap();
    let schema = &write_tool(&catalog).input_schema;
    let examples = schema["examples"].as_array().unwrap();
    let names = schema["properties"]["interaction_type"]["enum"]
        .as_array()
        .unwrap();
    assert_eq!(examples.len(), names.len());
    for (example, name) in examples.iter().zip(names) {
        let req: UpdateConversationContextRequest =
            serde_json::from_value(example.clone()).unwrap();
        assert_eq!(&example["interaction_type"], name);
        assert!(req.updates.is_none());
        assert!(uuid::Uuid::try_parse(&req.session_id).is_ok());
        assert_eq!(req.dry_run, Some(true));
        assert_eq!(req.entities.len(), 2);
        assert_ne!(req.entities[0].name, req.entities[1].name);
        assert_eq!(req.relations.len(), 1);
        assert!(!req.relations[0].context.trim().is_empty());
    }
    assert!(schema["properties"]["content"].get("examples").is_none());
    assert!(
        schema["$defs"]["ContextUpdateItem"]
            .get("examples")
            .is_none()
    );
}

fn wire_names<T: crate::tools::wire::WireName>() -> Value {
    Value::Array(
        T::all()
            .iter()
            .map(|v| Value::from(crate::tools::wire::WireName::wire(v)))
            .collect(),
    )
}

/// The write tool's closed sets are the domain enums themselves, not copies
/// of them: a variant added to `UpdateType` or `RelationType` is in the
/// published `enum`.
#[test]
fn the_write_closed_sets_are_the_domain_enums() {
    use post_cortex_core::core::context_update::{RelationType, UpdateType};

    let catalog = ToolCatalog::build().unwrap();
    let schema = &write_tool(&catalog).input_schema;
    let item = &schema["$defs"]["ContextUpdateItem"];
    let relation = &schema["$defs"]["RelationItem"];

    assert_eq!(
        item["properties"]["interaction_type"]["enum"],
        wire_names::<UpdateType>(),
        "{item}"
    );
    assert_eq!(
        schema["properties"]["interaction_type"]["enum"],
        wire_names::<UpdateType>(),
        "{schema:?}"
    );
    assert_eq!(
        relation["properties"]["relation_type"]["enum"],
        wire_names::<RelationType>(),
        "{relation}"
    );
}

/// The tools' selector arguments enumerate the operation table's routes: the
/// `enum` a model reads is the table's list for the tool, never a copy, and
/// every value has an operation to reach.
#[test]
fn the_selector_enums_are_the_operation_table() {
    let catalog = ToolCatalog::build().unwrap();
    for tool in catalog.tools() {
        let selector = crate::tools::operations::selector(&tool.name);
        for field in ["action", "query_type"] {
            let property = tool.input_schema["properties"].get(field);
            assert_eq!(
                property.is_some(),
                selector == Some(field),
                "{}: {field} presence disagrees with selector {selector:?}",
                tool.name
            );
            let Some(property) = property else { continue };
            let values = crate::tools::operations::mcp_values(&tool.name);
            assert_eq!(property["type"], "string", "{}: {field}", tool.name);
            assert_names(&property["enum"], &format!("{}.{field}", tool.name));
            assert_eq!(property["enum"], strings(&values), "{}: {field}", tool.name);
            for value in &values {
                assert!(
                    crate::tools::operations::mcp_operation(&tool.name, Some(*value)).is_some(),
                    "{}: {field} {value} has no route",
                    tool.name
                );
            }
        }
    }
    let query_types = crate::tools::operations::mcp_values("query_conversation_context");
    for pair in [
        ("related_entities", "find_related_entities"),
        ("entity_context", "get_entity_context"),
    ] {
        for name in [pair.0, pair.1] {
            assert!(
                query_types.contains(&name),
                "query_type {name}: {query_types:?}"
            );
        }
    }
}

fn strings<T: AsRef<str>>(values: &[T]) -> Value {
    Value::Array(values.iter().map(|v| Value::from(v.as_ref())).collect())
}

/// `value` is a non-empty array of distinct strings.
fn assert_names(value: &Value, what: &str) {
    let items = value
        .as_array()
        .unwrap_or_else(|| panic!("{what}: not an array: {value}"));
    assert!(!items.is_empty(), "{what}: empty");
    let mut names = std::collections::HashSet::new();
    for item in items {
        let name = item
            .as_str()
            .unwrap_or_else(|| panic!("{what}: not a string: {item}"));
        assert!(names.insert(name), "{what}: {name} twice");
    }
}

/// The other closed sets are their sources' lists too: a value added to the
/// enum, the corpus, the search mode or the summary section is in the
/// published `enum` at once, with no second copy to keep in step. The two
/// list arguments carry the `enum` on their `items` (a string), not on the
/// array itself.
#[test]
fn the_other_closed_sets_are_their_sources() {
    use crate::capabilities::SummarySection;
    use crate::tools::wire;
    use post_cortex_core::core::context_update::UpdateType;
    use post_cortex_core::core::dismissal::RadarItemKind;
    use post_cortex_core::workspace::SessionRole;

    let catalog = ToolCatalog::build().unwrap();
    let props = |tool: &str| -> Value {
        catalog
            .tools()
            .iter()
            .find(|t| t.name == tool)
            .unwrap_or_else(|| panic!("no {tool} in the catalog"))
            .input_schema["properties"]
            .clone()
    };
    let search = props("semantic_search");
    let assembly = props("assemble_context");
    let workspace = props("manage_workspace");
    let summary = props("get_structured_summary");

    for property in [
        &search["scope"],
        &search["sources"],
        &search["mode"],
        &search["detail"],
        &assembly["sources"],
        &workspace["role"],
        &workspace["card"],
        &workspace["kind"],
    ] {
        assert_eq!(property["type"], "string", "{property}");
    }
    let rows = [
        (
            "semantic_search.scope",
            &search["scope"]["enum"],
            strings(wire::SCOPES),
        ),
        (
            "semantic_search.sources",
            &search["sources"]["enum"],
            strings(&wire::corpora()),
        ),
        (
            "semantic_search.mode",
            &search["mode"]["enum"],
            strings(&wire::modes()),
        ),
        (
            "semantic_search.detail",
            &search["detail"]["enum"],
            strings(wire::DETAILS),
        ),
        (
            "semantic_search.interaction_type",
            &search["interaction_type"]["items"]["enum"],
            strings(&wire::list::<UpdateType>()),
        ),
        (
            "assemble_context.sources",
            &assembly["sources"]["enum"],
            strings(&wire::corpora()),
        ),
        (
            "manage_workspace.role",
            &workspace["role"]["enum"],
            strings(&wire::list::<SessionRole>()),
        ),
        (
            "manage_workspace.card",
            &workspace["card"]["enum"],
            strings(wire::CARDS),
        ),
        (
            "manage_workspace.kind",
            &workspace["kind"]["enum"],
            strings(&wire::list::<RadarItemKind>()),
        ),
        (
            "get_structured_summary.include",
            &summary["include"]["items"]["enum"],
            strings(&SummarySection::include_names()),
        ),
    ];
    for (what, published, source) in rows {
        assert_names(published, what);
        assert_eq!(published, &source, "{what}");
    }
    for (what, property) in [
        (
            "semantic_search.interaction_type",
            &search["interaction_type"],
        ),
        ("get_structured_summary.include", &summary["include"]),
    ] {
        assert_eq!(property["type"], "array", "{what}: {property}");
        assert!(
            property.get("enum").is_none(),
            "{what}: enum on the array itself: {property}"
        );
        assert_eq!(property["items"]["type"], "string", "{what}: {property}");
    }
}

/// What the validator refuses, the schema must not offer. A write without
/// entities or relations is invalid (`records::validate::request`), so the
/// schema marks both required and asks for at least one — and, since a
/// required field cannot fall back to a default, advertises none.
#[test]
fn the_write_item_requires_entities_and_relations() {
    let catalog = ToolCatalog::build().unwrap();
    let schema = &write_tool(&catalog).input_schema;
    let item = &schema["$defs"]["ContextUpdateItem"];

    let required: Vec<&str> = item["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for field in ["interaction_type", "content", "entities", "relations"] {
        assert!(required.contains(&field), "{field} not required by {item}");
    }
    for field in ["entities", "relations"] {
        assert_eq!(item["properties"][field]["minItems"], 1, "{item}");
        assert!(
            item["properties"][field].get("default").is_none(),
            "a required field must not advertise a default: {item}"
        );
    }
}

/// The Anthropic API refuses a whole request when one tool's schema has a
/// combinator at its root, so a tool with two modes says them in its fields'
/// descriptions.
#[test]
fn no_schema_has_a_combinator_at_its_root() {
    for tool in ToolCatalog::build().unwrap().tools() {
        for combinator in ["anyOf", "oneOf", "allOf"] {
            assert!(
                !tool.input_schema.contains_key(combinator),
                "{}: {combinator} at the root",
                tool.name
            );
        }
    }
}

/// No tool publishes a field its schema requires with a `default`: it would
/// read as optional, and the server refuses its absence.
#[test]
fn no_required_field_advertises_a_default() {
    fn walk(schema: &Value, tool: &str) {
        if let Some(object) = schema.as_object() {
            if let (Some(properties), Some(required)) = (
                object.get("properties").and_then(Value::as_object),
                object.get("required").and_then(Value::as_array),
            ) {
                for field in required.iter().filter_map(Value::as_str) {
                    if let Some(property) = properties.get(field) {
                        assert!(
                            property.get("default").is_none(),
                            "{tool}.{field} is required and advertises a default: {property}"
                        );
                    }
                }
            }
            for value in object.values() {
                walk(value, tool);
            }
        } else if let Some(array) = schema.as_array() {
            for value in array {
                walk(value, tool);
            }
        }
    }

    for tool in ToolCatalog::build().unwrap().tools() {
        walk(&Value::Object(tool.input_schema.clone()), &tool.name);
    }
}

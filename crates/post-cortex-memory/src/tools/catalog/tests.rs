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
    let tool = catalog
        .tools()
        .iter()
        .find(|t| t.name == "update_conversation_context")
        .unwrap();
    let relation = &tool.input_schema["$defs"]["RelationItem"];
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

fn wire_names<T: crate::tools::wire::WireName>() -> Value {
    Value::Array(
        T::all()
            .iter()
            .map(|v| Value::from(crate::tools::wire::WireName::wire(v)))
            .collect(),
    )
}

/// The write tool's closed sets are the domain enums themselves, not copies
/// of them: add a variant to `UpdateType` or `RelationType` and the
/// published `enum` follows, without anyone regenerating the golden file.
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

/// The request states its two modes instead of leaving the model to infer
/// them from prose: a bulk `updates` array, or all four single-update
/// fields together.
#[test]
fn the_write_request_states_its_two_modes() {
    let catalog = ToolCatalog::build().unwrap();
    let schema = &write_tool(&catalog).input_schema;
    let branches = schema["anyOf"].as_array().unwrap_or_else(|| {
        panic!("the request states no modes: {schema:?}");
    });

    let required_in = |branch: &Value| -> Vec<String> {
        branch["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    assert!(
        branches.iter().any(|b| required_in(b) == ["updates"]),
        "no bulk branch in {schema:?}"
    );
    let single = ["interaction_type", "content", "entities", "relations"];
    assert!(
        branches
            .iter()
            .any(|b| required_in(b) == single.map(str::to_string)),
        "no single-update branch in {schema:?}"
    );
}

/// The bug class that made the write tool lie: a field the schema requires
/// while advertising `default: []` — "optional, and empty is fine" — which
/// the server then refuses. No tool may publish one.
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

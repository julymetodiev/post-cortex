// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use super::*;

use pcx_module_api::ModuleErrorKind;

fn text(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect()
}

#[test]
fn the_project_parameter_names_a_percent_decoded_directory() {
    assert_eq!(
        project_dir("a=1&project=%2FUsers%2Fa%2F%D0%BF%20b+c&b=2").as_deref(),
        Some("/Users/a/п b+c")
    );
    assert_eq!(project_dir("project=/srv/x").as_deref(), Some("/srv/x"));
    assert_eq!(project_dir("projects=/srv/x"), None);
    assert_eq!(project_dir("project="), None);
    assert_eq!(project_dir("project=%FF"), None, "not UTF-8");
    assert_eq!(project_dir("a=1"), None);
}

#[test]
fn an_output_is_its_text_then_its_results() {
    let result = call_result(Ok(ToolOutput {
        text: "Created".to_string(),
        data: Some(serde_json::json!({"id": 1})),
        failed: false,
        meta: None,
        images: Vec::new(),
    }));
    assert_eq!(result.is_error, Some(false));
    assert_eq!(text(&result), "Created\n\nResults:\n{\"id\":1}");
}

#[test]
fn an_image_is_image_content_after_the_text() {
    let result = call_result(Ok(ToolOutput {
        text: "The image".to_string(),
        data: None,
        failed: false,
        meta: None,
        images: vec![pcx_module_api::ToolImage {
            workspace_id: "w".into(),
            sha256: "ab".into(),
            media_type: "image/png".into(),
            data: b"png".to_vec(),
        }],
    }));
    let wire = serde_json::to_value(&result).unwrap();
    assert_eq!(wire["content"][1]["type"], "image");
    assert_eq!(wire["content"][1]["mimeType"], "image/png");
    assert_eq!(wire["content"][1]["data"], "cG5n");
}

#[test]
fn a_failed_output_keeps_its_results() {
    let result = call_result(Ok(ToolOutput {
        text: "1 failed".to_string(),
        data: Some(serde_json::json!([{"ok": false}])),
        failed: true,
        meta: None,
        images: Vec::new(),
    }));
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("Results:"));
}

#[test]
fn an_error_is_a_tool_error_with_its_details() {
    let error = ModuleError::new(ModuleErrorKind::InvalidArgument, "bad action")
        .with_details(serde_json::json!({"kind": "invalid_argument"}));
    let result = call_result(Err(error));
    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        text(&result),
        "bad action\n\nDetails:\n{\"kind\":\"invalid_argument\"}"
    );
    let bare = call_result(Err(ModuleError::new(
        ModuleErrorKind::DeadlineExceeded,
        "late",
    )));
    assert_eq!(text(&bare), "late");
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A module's tool called over MCP without a workspace works in the
//! workspace of the client's project, when its address names the project's
//! directory (`/mcp?project=`) and a resolution bound that directory
//! (docs/host.md, a tool's workspace).

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use pcx_board::BoardModule;
use pcx_host::Host;
use pcx_module_api::Module;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

use crate::daemon::rmcp_server::build_router;
use crate::daemon::test_client::{Client, policy, text_of};

/// The project's directory, with what a client percent-encodes.
const DIR: &str = "/Users/dev/проект с интервал";
const ENCODED: &str = "/Users/dev/%D0%BF%D1%80%D0%BE%D0%B5%D0%BA%D1%82%20%D1%81%20%D0%B8%D0%BD%D1%82%D0%B5%D1%80%D0%B2%D0%B0%D0%BB";

/// `POST /api/projects/resolve` of `key`, from `dir`: its workspace's id.
async fn resolve(router: &axum::Router, key: &str, dir: &str) -> String {
    let body = json!({"key": key, "name": key, "client": "claude-code", "dir": dir});
    let resp = router
        .clone()
        .oneshot(
            Request::post("/api/projects/resolve")
                .header(header::HOST, "localhost:3737")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(resp.status().is_success(), "resolve: {}", resp.status());
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    answer["workspace_id"].as_str().unwrap().to_string()
}

/// The boards `client` lists in `workspace`.
async fn boards(client: &mut Client, workspace: &str) -> Vec<String> {
    let listed = client
        .call_raw("board_list", json!({"workspace_id": workspace}))
        .await;
    let text = text_of(&listed);
    let (_, results) = text.split_once("Results:\n").expect("the boards");
    let listed: Value = serde_json::from_str(results).unwrap();
    listed["boards"]
        .as_array()
        .map(|boards| {
            boards
                .iter()
                .filter_map(|b| b["board"]["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_modules_tool_without_a_workspace_works_in_the_clients_project() {
    let data = tempfile::tempdir().unwrap();
    let memory = Arc::new(
        crate::memory_tests::rocksdb_memory(
            &data,
            post_cortex_memory::SystemConfig {
                enable_embeddings: false,
                ..Default::default()
            },
        )
        .await
        .unwrap(),
    );
    let modules: Vec<Arc<dyn Module>> = vec![
        crate::memory_tests::memory_module(&memory).0,
        Arc::new(BoardModule::new(crate::test_build::BUILD.version)),
    ];
    let host = Host::start(modules, &HashMap::new(), &HashMap::new())
        .await
        .unwrap();
    let ct = CancellationToken::new();
    let router = build_router(
        Arc::new(host),
        Arc::clone(&memory),
        &policy(),
        None,
        crate::test_build::BUILD,
        &ct,
    );
    let project = resolve(&router, "github.com/dev/project", DIR).await;
    let other = resolve(&router, "github.com/dev/other", "/Users/dev/other").await;

    // From the project's directory, a call that names no workspace works
    // in the project's.
    let mut from_project =
        Client::connect_to(router.clone(), &format!("/mcp?project={ENCODED}")).await;
    from_project
        .call(
            "board_create",
            json!({"name": "Sprint", "columns": ["todo"]}),
        )
        .await;
    assert_eq!(boards(&mut from_project, &project).await, ["Sprint"]);
    // One that names a workspace works in the one it names.
    from_project
        .call(
            "board_create",
            json!({"workspace_id": other, "name": "Elsewhere", "columns": ["todo"]}),
        )
        .await;
    assert_eq!(boards(&mut from_project, &other).await, ["Elsewhere"]);

    // Without the project's directory, or from one no resolution named, a
    // call that names no workspace is refused as before.
    for path in ["/mcp", "/mcp?project=%2FUsers%2Fdev%2Fnowhere"] {
        let mut client = Client::connect_to(router.clone(), path).await;
        let refused = client
            .call_raw("board_create", json!({"name": "Lost", "columns": ["todo"]}))
            .await;
        assert_eq!(
            refused["result"]["isError"],
            json!(true),
            "{path}: {refused}"
        );
        assert!(
            text_of(&refused).contains("names no workspace"),
            "{path}: {refused}"
        );
    }
    ct.cancel();
}

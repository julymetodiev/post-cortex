// Copyright (c) 2026 Julius ML
// MIT License

//! Attachments end to end (owner 2026-12-13; docs/memory.md, Blobs): a file
//! larger than tonic's and the gateway's default limits goes in whole
//! through MCP's `attachment_put` and gRPC's `AttachBlob`, a text comes back
//! in parts and an image whole, as MCP image content; a file over the limit
//! is refused by memory.

use std::collections::HashMap;
use std::sync::Arc;

use pcx_host::Host;
use post_cortex_proto::pb::attach_blob_request::Content;
use post_cortex_proto::pb::blobs_client::BlobsClient;
use post_cortex_proto::pb::{AttachBlobRequest, ReadBlobRequest, blob_part};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use post_cortex_memory::SystemConfig;
use post_cortex_memory::capabilities::CreateWorkspace;
use tokio_util::sync::CancellationToken;

use crate::daemon::test_client::{Client, policy, text_of};

/// The JSON of a tool's answer (after `Results:`).
fn results(message: &serde_json::Value) -> serde_json::Value {
    let text = text_of(message);
    let (_, json) = text
        .split_once("Results:\n")
        .unwrap_or_else(|| panic!("no results in {message}"));
    serde_json::from_str(json).unwrap()
}

#[tokio::test]
async fn a_large_file_goes_in_whole_and_comes_back_in_parts_and_an_image_whole() {
    let dir = tempfile::tempdir().unwrap();
    let blobs: Arc<dyn post_cortex_ports::BlobStore> =
        Arc::new(post_cortex_blobs::ObjectBlobs::in_memory());
    let memory = Arc::new(
        crate::memory_tests::rocksdb_memory_with_blobs(
            &dir,
            blobs,
            SystemConfig {
                enable_embeddings: false,
                ..SystemConfig::default()
            },
        )
        .await
        .unwrap(),
    );
    let workspace = memory
        .workspaces
        .create(CreateWorkspace {
            name: "files".into(),
            description: String::new(),
        })
        .await
        .unwrap()
        .id
        .to_string();
    let ct = CancellationToken::new();
    let router = crate::daemon::test_client::router(memory, &policy(), None, &ct).await;
    let mut client = Client::connect(router).await;

    // 12 MB of text: over tonic's 4 MiB and the gateway's 8 MiB defaults.
    let log = "a line of the run\n".repeat(700_000);
    let put = client
        .call_raw(
            "attachment_put",
            serde_json::json!({ "workspace_id": workspace, "name": "run.log", "text": log }),
        )
        .await;
    let attached = results(&put);
    assert_eq!(attached["stored_bytes"], log.len(), "{attached}");
    let sha = attached["attachment"]["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let part = results(
        &client
            .call_raw(
                "attachment_read",
                serde_json::json!({ "workspace_id": workspace, "sha256": sha, "limit": 18 }),
            )
            .await,
    );
    assert_eq!(part["text"], "a line of the run\n");
    assert_eq!(part["next"], 18);

    // A 1×1 PNG comes back as MCP image content.
    let png = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();
    let image = results(
        &client
            .call_raw(
                "attachment_put",
                serde_json::json!({ "workspace_id": workspace, "name": "a.png", "base64": STANDARD.encode(&png) }),
            )
            .await,
    );
    let sha = image["attachment"]["sha256"].as_str().unwrap().to_string();
    let read = client
        .call_raw(
            "attachment_read",
            serde_json::json!({ "workspace_id": workspace, "sha256": sha }),
        )
        .await;
    let shown = read["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .unwrap_or_else(|| panic!("no image in {read}"))
        .clone();
    assert_eq!(shown["mimeType"], "image/png");
    assert_eq!(
        STANDARD.decode(shown["data"].as_str().unwrap()).unwrap(),
        png
    );
    ct.cancel();
}

#[tokio::test]
async fn a_large_file_goes_in_whole_over_grpc_and_one_over_the_limit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let blobs: Arc<dyn post_cortex_ports::BlobStore> =
        Arc::new(post_cortex_blobs::ObjectBlobs::in_memory());
    let memory = Arc::new(
        crate::memory_tests::rocksdb_memory_with_blobs(
            &dir,
            blobs,
            SystemConfig {
                enable_embeddings: false,
                ..SystemConfig::default()
            },
        )
        .await
        .unwrap(),
    );
    let workspace_id = memory
        .workspaces
        .create(CreateWorkspace {
            name: "files".into(),
            description: String::new(),
        })
        .await
        .unwrap()
        .id
        .to_string();
    let (memory_module, kinds) = crate::memory_tests::memory_module(&memory);
    let host = Arc::new(
        Host::start(vec![memory_module], &HashMap::new(), &HashMap::new())
            .await
            .unwrap(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let routes =
        crate::compose::grpc_routes(memory, kinds, host, None, None, crate::test_build::BUILD);
    let served = tokio::spawn(
        tonic::transport::Server::builder()
            .add_routes(routes)
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener)),
    );
    let channel = tonic::transport::Channel::from_shared(format!("http://{addr}"))
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut client = BlobsClient::new(channel);

    // 12 MB in one message: over tonic's 4 MiB default.
    let data: Vec<u8> = (0..12 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let attached = client
        .attach_blob(AttachBlobRequest {
            workspace_id: workspace_id.clone(),
            name: "run.bin".into(),
            content: Some(Content::Data(data.clone())),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(attached.stored_bytes, data.len() as u64);
    let sha256 = attached.attachment.unwrap().sha256;
    let part = client
        .read_blob(ReadBlobRequest {
            workspace_id: workspace_id.clone(),
            sha256,
            offset: 1000,
            limit: 16,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        part.part,
        Some(blob_part::Part::Data(data[1000..1016].to_vec()))
    );

    // Over memory's limit: memory refuses it, not the transport.
    let over = client
        .attach_blob(AttachBlobRequest {
            workspace_id,
            name: "over.bin".into(),
            content: Some(Content::Data(vec![
                0;
                post_cortex_core::core::blob::MAX_BLOB_BYTES
                    + 1
            ])),
        })
        .await
        .unwrap_err();
    assert_eq!(over.code(), tonic::Code::InvalidArgument, "{over:?}");
    served.abort();
}

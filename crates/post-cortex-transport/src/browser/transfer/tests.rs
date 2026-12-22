// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Requests of the browser transfer are parsed strictly, as the RPCs', and
//! jobs are answered in the JSON the app reads.

use super::*;

use chrono::{DateTime, Utc};
use post_cortex_core::archive::{
    ExportFile, ExportScope, ExportSummary, ImportPreview, Progress, StagedImport, TransferJob,
    TransferKind, TransferOutcome, TransferState,
};
use tonic::Code;

#[test]
fn import_queries_are_strict() {
    let settings = import_settings(Some(
        "skip_existing=1&session_id=a%20b&session_id=c&workspace_id=w",
    ))
    .unwrap();
    assert!(settings.commit && settings.skip_existing && !settings.overwrite);
    assert_eq!(settings.session_ids, ["a b", "c"]);
    assert_eq!(settings.workspace_ids, ["w"]);
    assert!(import_settings(None).unwrap().commit);
    for bad in ["commit=true", "galaxy=1", "overwrite=", "cards_newer=maybe"] {
        assert_eq!(
            import_settings(Some(bad)).unwrap_err().code(),
            Code::InvalidArgument,
            "{bad}"
        );
    }
    assert!(stage_query(None).is_ok());
    assert!(stage_query(Some("")).is_ok());
    assert_eq!(
        stage_query(Some("commit=false")).unwrap_err().code(),
        Code::InvalidArgument
    );
}

#[test]
fn export_bodies_are_checked_as_the_rpc_checks_them() {
    let all = export_request(b"").unwrap();
    assert_eq!(all, pb::ExportRequest::default());
    let ws = Uuid::new_v4();
    let scoped = export_request(
        format!(r#"{{"scope":"workspace","workspace_id":"{ws}","compression":"zstd"}}"#).as_bytes(),
    )
    .unwrap();
    assert_eq!(scoped.workspace_id, ws.to_string());
    assert_eq!(content_type(CompressionType::Zstd), "application/zstd");
    for bad in [
        r#"{"scope":"galaxy"}"#,
        r#"{"scope":"session"}"#,
        r#"{"scope":"workspace","workspace_id":"x"}"#,
        r#"{"compression":"rar"}"#,
        r#"{"color":"red"}"#,
        "not json",
    ] {
        assert_eq!(
            export_request(bad.as_bytes()).unwrap_err().code(),
            Code::InvalidArgument,
            "{bad}"
        );
    }
}

/// A job started at 2026-11-27 10:00 UTC.
fn job(scope: ExportScope, state: TransferState) -> TransferJob {
    let at = DateTime::parse_from_rfc3339("2026-11-27T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    TransferJob {
        id: Uuid::nil(),
        kind: TransferKind::Export,
        preview: None,
        scope,
        person: None,
        started_at: at,
        finished_at: state.is_finished().then_some(at),
        state,
    }
}

#[test]
fn a_running_job_is_its_progress() {
    let workspace = Uuid::new_v4();
    let answered = job_json(&job(
        ExportScope::Workspace(workspace),
        TransferState::Writing(Progress { done: 3, total: 7 }),
    ));
    assert_eq!(
        answered,
        json!({
            "id": Uuid::nil().to_string(),
            "kind": "export",
            "scope": "workspace",
            "workspace_id": workspace.to_string(),
            "state": "writing",
            "done": 3,
            "total": 7,
            "started_at": "2026-11-27T10:00:00.000Z",
            "finished_at": null,
            "error": "",
            "file": null,
            "result": null,
        })
    );
}

#[test]
fn a_done_export_is_its_file() {
    let at = Utc::now();
    let file = ExportFile {
        filename: "post-cortex-all-20261127-100000.json.gz".into(),
        summary: ExportSummary {
            format_version: "1.10.0".into(),
            sessions: 2,
            workspaces: 1,
            updates: 9,
            checkpoints: 0,
            embeddings: 9,
            messages: 4,
            cards: 1,
            documents: 0,
            total_bytes: 5_000_000_000,
            compression: CompressionType::Gzip,
        },
        expires_at: at,
    };
    let answered = job_json(&job(
        ExportScope::All,
        TransferState::Done(Box::new(TransferOutcome::Exported(file))),
    ));
    assert_eq!(answered["state"], "done");
    assert_eq!(answered["workspace_id"], "");
    assert_eq!(answered["finished_at"], "2026-11-27T10:00:00.000Z");
    assert_eq!(answered["result"], Value::Null);
    let file = &answered["file"];
    assert_eq!(file["filename"], "post-cortex-all-20261127-100000.json.gz");
    assert_eq!(file["total_bytes"].as_u64(), Some(5_000_000_000));
    assert_eq!(file["compression"], "gzip");
    assert_eq!(file["sessions"], 2);
    assert!(file["expires_at"].is_string());
}

#[test]
fn a_failed_job_is_its_error_and_a_staged_import_its_preview() {
    let answered = job_json(&job(
        ExportScope::All,
        TransferState::Failed("the instance stopped; start it again".into()),
    ));
    assert_eq!(answered["state"], "failed");
    assert_eq!(answered["error"], "the instance stopped; start it again");
    let staged = staged_json(StagedImport {
        id: Uuid::nil(),
        person: None,
        scope: ExportScope::All,
        preview: ImportPreview {
            sessions: 4,
            ..ImportPreview::default()
        },
        staged_at: Utc::now(),
        expires_at: Utc::now(),
        job: None,
    });
    assert_eq!(staged["id"], Uuid::nil().to_string());
    assert_eq!(staged["preview"]["sessions"], 4);
    assert_eq!(staged["preview"]["committed"], false);
    assert!(staged["expires_at"].is_string());
}

#[test]
fn blob_requests_are_strict() {
    let first = blobs::upload_chunk(Some("workspace_id=w&name=a%20b.pdf")).unwrap();
    assert_eq!(
        (first.workspace_id.as_str(), first.name.as_str()),
        ("w", "a b.pdf")
    );
    assert_eq!(
        blobs::upload_chunk(Some("workspace_id=w")).unwrap().name,
        ""
    );
    assert!(blobs::upload_chunk(None).is_err());
    assert!(blobs::upload_chunk(Some("workspace_id=w&size=x")).is_err());
    let request = blobs::link_request(br#"{"workspace_id": "w", "sha256": "ab"}"#).unwrap();
    assert_eq!(
        (
            request.blob.workspace_id.as_str(),
            request.blob.sha256.as_str(),
            request.name.as_str()
        ),
        ("w", "ab", "")
    );
    let named =
        blobs::link_request(br#"{"workspace_id": "w", "sha256": "ab", "name": "r.pdf"}"#).unwrap();
    assert_eq!(named.name, "r.pdf");
    assert!(blobs::link_request(br#"{"workspace_id": "w"}"#).is_err());
    assert!(blobs::link_request(br#"{"workspace_id": "w", "sha256": "ab", "x": 1}"#).is_err());
}

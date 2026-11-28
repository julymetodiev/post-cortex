// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The JSON of the browser transfer (the module docs of
//! [`crate::browser::transfer`]): a job, a staged import and an import.

use chrono::{DateTime, SecondsFormat, Utc};
use post_cortex_core::archive::{
    ExportFile, ExportScope, StagedImport, TransferJob, TransferKind, TransferOutcome,
    TransferState,
};
use post_cortex_proto::pb;
use serde_json::{Value, json};

use crate::transfer::{imported, preview_response};

/// An `ImportResponse` as JSON (the proto's field names).
pub fn import_json(r: &pb::ImportResponse) -> Value {
    let head = |h: &Option<pb::ImportCardHead>| {
        h.as_ref().map(|h| {
            json!({
                "version": h.version,
                "updated_at_unix": h.updated_at_unix,
                "first_line": h.first_line,
            })
        })
    };
    json!({
        "committed": r.committed,
        "format_version": r.format_version,
        "sessions": r.sessions,
        "workspaces": r.workspaces,
        "updates": r.updates,
        "checkpoints": r.checkpoints,
        "embeddings": r.embeddings,
        "messages": r.messages,
        "messages_new": r.messages_new,
        "cards": r.cards,
        "documents": r.documents,
        "warnings": r.warnings,
        "conflicts": r.conflicts.iter().map(|c| json!({
            "kind": c.kind,
            "id": c.id,
            "name": c.name,
            "resolution": c.resolution,
            "target": head(&c.target),
            "archive": head(&c.archive),
        })).collect::<Vec<_>>(),
        "sessions_imported": r.sessions_imported,
        "sessions_skipped": r.sessions_skipped,
        "workspaces_imported": r.workspaces_imported,
        "workspaces_skipped": r.workspaces_skipped,
        "updates_imported": r.updates_imported,
        "checkpoints_imported": r.checkpoints_imported,
        "embeddings_imported": r.embeddings_imported,
        "messages_imported": r.messages_imported,
        "messages_skipped": r.messages_skipped,
        "cards_imported": r.cards_imported,
        "cards_skipped": r.cards_skipped,
        "documents_imported": r.documents_imported,
        "documents_skipped": r.documents_skipped,
        "errors": r.errors,
    })
}

/// A time as JSON: RFC 3339, in UTC.
fn time(t: DateTime<Utc>) -> Value {
    Value::String(t.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// A done export's file as JSON.
fn file_json(file: &ExportFile) -> Value {
    let s = &file.summary;
    json!({
        "filename": file.filename,
        "expires_at": time(file.expires_at),
        "format_version": s.format_version,
        "sessions": s.sessions,
        "workspaces": s.workspaces,
        "updates": s.updates,
        "checkpoints": s.checkpoints,
        "embeddings": s.embeddings,
        "total_bytes": s.total_bytes,
        "compression": s.compression.name(),
        "messages": s.messages,
        "cards": s.cards,
        "documents": s.documents,
    })
}

/// A job as JSON (the module docs' *job*).
pub fn job_json(job: &TransferJob) -> Value {
    let kind = match job.kind {
        TransferKind::Export => "export",
        TransferKind::Import => "import",
    };
    let workspace_id = match &job.scope {
        ExportScope::Workspace(id) => id.to_string(),
        _ => String::new(),
    };
    let (mut done, mut total, mut error) = (0, 0, "");
    // A started import's staged preview until it ends (a done one: its
    // result, below).
    let mut result = job.preview.as_ref().map_or(Value::Null, |preview| {
        import_json(&preview_response(preview.clone(), false))
    });
    let mut file = Value::Null;
    let state = match &job.state {
        TransferState::Queued => "queued",
        TransferState::Counting(p) => {
            (done, total) = (p.done, p.total);
            "counting"
        }
        TransferState::Writing(p) => {
            (done, total) = (p.done, p.total);
            "writing"
        }
        TransferState::Settling => "settling",
        TransferState::Done(outcome) => {
            match outcome.as_ref() {
                TransferOutcome::Exported(exported) => file = file_json(exported),
                TransferOutcome::Imported(report) => {
                    result = import_json(&imported(report.clone()));
                }
            }
            "done"
        }
        TransferState::Failed(why) => {
            error = why.as_str();
            "failed"
        }
    };
    json!({
        "id": job.id.to_string(),
        "kind": kind,
        "scope": job.scope.name(),
        "workspace_id": workspace_id,
        "state": state,
        "done": done,
        "total": total,
        "started_at": time(job.started_at),
        "finished_at": job.finished_at.map_or(Value::Null, time),
        "error": error,
        "file": file,
        "result": result,
    })
}

/// A staged import as JSON.
pub fn staged_json(staged: StagedImport) -> Value {
    json!({
        "id": staged.id.to_string(),
        "preview": import_json(&preview_response(staged.preview, false)),
        "expires_at": time(staged.expires_at),
    })
}

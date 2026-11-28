// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Transfers: job and staged-import records kept and replaced by id, a
//! file put from a local file and read back as a stream, and everything of
//! an id deleted together. Run against a transfer adapter with
//! [`transfer_conformance_suite!`](crate::transfer_conformance_suite). Each
//! case deletes what it put, so it runs on a real store too.

use futures::StreamExt;
use uuid::Uuid;

use post_cortex_core::archive::{
    CompressionType, ExportFile, ExportScope, ExportSummary, ImportPreview, Progress, StagedImport,
    TransferJob, TransferKind, TransferOutcome, TransferState,
};

use crate::conformance::{Case, CaseError, at};
use crate::transfers::TransferStore;

/// A done export job of `person`.
fn job(person: Option<Uuid>) -> TransferJob {
    TransferJob {
        id: Uuid::new_v4(),
        kind: TransferKind::Export,
        scope: ExportScope::Workspace(Uuid::new_v4()),
        person,
        preview: None,
        started_at: at(0),
        finished_at: Some(at(5)),
        state: TransferState::Done(Box::new(TransferOutcome::Exported(ExportFile {
            filename: "post-cortex-workspace-20261001-120000.json.zst".into(),
            summary: ExportSummary {
                format_version: "1.10.0".into(),
                sessions: 2,
                workspaces: 1,
                updates: 40,
                checkpoints: 0,
                embeddings: 40,
                messages: 12,
                cards: 1,
                documents: 3,
                total_bytes: 4096,
                compression: CompressionType::Zstd,
            },
            expires_at: at(86_405),
        }))),
    }
}

/// A staged import of `person`.
fn staged(person: Option<Uuid>) -> StagedImport {
    StagedImport {
        id: Uuid::new_v4(),
        person,
        scope: ExportScope::Sessions(vec![Uuid::new_v4()]),
        preview: ImportPreview {
            format_version: "1.10.0".into(),
            sessions: 1,
            warnings: vec!["a warning".into()],
            ..ImportPreview::default()
        },
        staged_at: at(0),
        expires_at: at(3_600),
        job: None,
    }
}

/// The bytes of `id`'s file, read to its end.
async fn read_whole(store: &dyn TransferStore, id: Uuid) -> Result<Vec<u8>, CaseError> {
    let mut stream = store
        .read_file(id)
        .await?
        .ok_or(CaseError::Missing("the file"))?;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend(chunk?);
    }
    Ok(bytes)
}

/// A job is kept, replaced by id, listed and deleted.
pub async fn jobs_are_kept_by_id(store: &dyn TransferStore) -> Case {
    let mut kept = job(Some(Uuid::new_v4()));
    store.put_job(&kept).await?;
    assert_eq!(store.job(kept.id).await?, Some(kept.clone()));
    kept.state = TransferState::Writing(Progress { done: 1, total: 2 });
    kept.finished_at = None;
    store.put_job(&kept).await?;
    assert_eq!(store.job(kept.id).await?, Some(kept.clone()));
    let listed = store.jobs().await?;
    assert_eq!(listed.iter().filter(|j| j.id == kept.id).count(), 1);
    assert!(listed.contains(&kept));
    assert!(store.delete(kept.id).await?);
    assert_eq!(store.job(kept.id).await?, None);
    assert!(!store.jobs().await?.iter().any(|j| j.id == kept.id));
    assert!(!store.delete(kept.id).await?);
    Ok(())
}

/// A staged import is kept, replaced by id, listed and deleted, apart from
/// the jobs.
pub async fn staged_imports_are_kept_by_id(store: &dyn TransferStore) -> Case {
    let mut kept = staged(None);
    store.put_staged(&kept).await?;
    assert_eq!(store.staged(kept.id).await?, Some(kept.clone()));
    assert_eq!(store.job(kept.id).await?, None);
    kept.job = Some(Uuid::new_v4());
    store.put_staged(&kept).await?;
    assert_eq!(store.staged(kept.id).await?, Some(kept.clone()));
    assert!(store.staged_imports().await?.contains(&kept));
    assert!(store.delete(kept.id).await?);
    assert_eq!(store.staged(kept.id).await?, None);
    Ok(())
}

/// A file larger than one part is read back whole, replaced when put
/// again, and deleted with its record.
pub async fn a_file_round_trips(store: &dyn TransferStore) -> Case {
    let kept = job(None);
    store.put_job(&kept).await?;
    // Over 10 MiB, so a multipart upload sends it in several parts.
    let bytes: Vec<u8> = (0..(11 << 20)).map(|i: u32| (i % 251) as u8).collect();
    let local = std::env::temp_dir().join(format!("pcx-transfer-case-{}", kept.id));
    std::fs::write(&local, &bytes)?;
    assert_eq!(store.put_file(kept.id, &local).await?, bytes.len() as u64);
    assert_eq!(read_whole(store, kept.id).await?, bytes);
    std::fs::write(&local, b"smaller")?;
    assert_eq!(store.put_file(kept.id, &local).await?, 7);
    assert_eq!(read_whole(store, kept.id).await?, b"smaller");
    std::fs::remove_file(&local)?;
    assert!(store.delete(kept.id).await?);
    assert!(store.read_file(kept.id).await?.is_none());
    assert_eq!(store.job(kept.id).await?, None);
    Ok(())
}

/// What was never put is none, and deleting it deletes nothing.
pub async fn unknown_ids_are_none(store: &dyn TransferStore) -> Case {
    let id = Uuid::new_v4();
    assert_eq!(store.job(id).await?, None);
    assert_eq!(store.staged(id).await?, None);
    assert!(store.read_file(id).await?.is_none());
    assert!(!store.delete(id).await?);
    Ok(())
}

/// One `#[tokio::test]` per case of the transfer suite, run against the
/// adapter that `$open` (an async expression with `crate::` paths,
/// evaluating to `(adapter, keep_alive)`) opens afresh for each case.
#[macro_export]
macro_rules! transfer_conformance_suite {
    ($open:expr) => {
        $crate::transfer_conformance_cases!(
            $open;
            jobs_are_kept_by_id, staged_imports_are_kept_by_id, a_file_round_trips,
            unknown_ids_are_none
        );
    };
}

/// The expansion of [`transfer_conformance_suite!`].
#[doc(hidden)]
#[macro_export]
macro_rules! transfer_conformance_cases {
    ($open:expr; $($case:ident),+) => {
        mod transfers {
            $(
                #[tokio::test(flavor = "multi_thread")]
                async fn $case() {
                    let (store, _keep) = $open.await;
                    $crate::conformance::transfers::$case(&store).await.unwrap();
                }
            )+
        }
    };
}

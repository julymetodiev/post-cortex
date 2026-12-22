// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Transfer jobs: an export kept and read back, an import staged and run
//! once, each person's own jobs, what a stop leaves failed, and the sweep.

use super::*;

use futures::StreamExt;
use post_cortex_core::archive::{ExportFile, ImportPreview, Progress, StagedImport};

use crate::capabilities::Memory;
use crate::capabilities::test_support::rocksdb_memory;
use crate::capabilities::transfer::ArchiveSpool;

const RELEASE: &str = "0.7.5";

/// The bytes of `stream`, whole.
async fn bytes_of(mut stream: post_cortex_ports::FileStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend(chunk.unwrap());
    }
    bytes
}

/// An export of everything in `memory`, as an archive file.
async fn exported(memory: &Memory) -> (ExportFile, ArchiveFile) {
    let (file, stream) = memory
        .transfer
        .export_now(None, ExportScope::All, ExportOptions::default(), RELEASE)
        .await
        .unwrap();
    let mut spool = ArchiveSpool::new(u64::MAX).unwrap();
    spool.append(&bytes_of(stream).await).await.unwrap();
    (file, spool.finish().await.unwrap())
}

/// Poll `check` for up to five seconds.
async fn eventually(mut check: impl AsyncFnMut() -> bool) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not within five seconds");
}

/// Keep `memory`'s one worker busy until the answer is dropped: a job whose
/// record is still being written is at the head of its queue.
fn busy_worker(memory: &Memory) -> oneshot::Sender<Result<(), String>> {
    let (keeper, kept) = oneshot::channel();
    let queued = Queued {
        id: Uuid::new_v4(),
        work: Work::Import {
            staged: Uuid::new_v4(),
            options: ImportOptions::default(),
        },
        transfer: memory.transfer.clone(),
        kept,
    };
    assert!(memory.transfer.jobs.queue.send(queued).is_ok());
    keeper
}

#[tokio::test(flavor = "multi_thread")]
async fn an_export_is_a_job_whose_file_is_read_while_kept() {
    let (memory, _dir) = rocksdb_memory().await;
    memory.sessions.create(None, None).await.unwrap();
    let started = memory
        .transfer
        .start_export(None, ExportScope::All, ExportOptions::default(), RELEASE)
        .await
        .unwrap();
    assert_eq!(started.kind, TransferKind::Export);
    assert!(!started.state.is_finished());
    let done = memory.transfer.jobs.wait(None, started.id).await.unwrap();
    let TransferState::Done(outcome) = done.state else {
        panic!("{:?}", done.state);
    };
    let TransferOutcome::Exported(file) = *outcome else {
        panic!("no export");
    };
    assert!(
        file.filename.starts_with("post-cortex-all-"),
        "{}",
        file.filename
    );
    assert!(file.filename.ends_with(".json"), "{}", file.filename);
    assert_eq!(file.summary.sessions, 1);
    assert!(done.finished_at.is_some());
    // Read as often as asked while kept.
    for _ in 0..2 {
        let (read, stream) = memory
            .transfer
            .read_export(None, None, started.id)
            .await
            .unwrap();
        assert_eq!(read, file);
        assert_eq!(
            bytes_of(stream).await.len() as u64,
            file.summary.total_bytes
        );
    }
    assert!(!memory.transfer.transferring());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_workspace_is_refused_at_once() {
    let (memory, _dir) = rocksdb_memory().await;
    let missing = Uuid::new_v4();
    let refused = memory
        .transfer
        .start_export(
            None,
            ExportScope::Workspace(missing),
            ExportOptions::default(),
            RELEASE,
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, TransferError::WorkspaceNotFound(id) if id == missing));
    assert!(
        memory
            .transfer
            .transfers(None, None)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_sees_only_their_own_jobs() {
    let (memory, _dir) = rocksdb_memory().await;
    let (alice, bob) = (Some(Uuid::new_v4()), Some(Uuid::new_v4()));
    let job = memory
        .transfer
        .start_export(alice, ExportScope::All, ExportOptions::default(), RELEASE)
        .await
        .unwrap();
    memory.transfer.jobs.wait(alice, job.id).await.unwrap();
    assert_eq!(
        memory
            .transfer
            .transfer(alice, None, job.id)
            .await
            .unwrap()
            .id,
        job.id
    );
    assert!(matches!(
        memory.transfer.transfer(bob, None, job.id).await,
        Err(TransferError::JobNotFound(_))
    ));
    assert!(matches!(
        memory.transfer.read_export(bob, None, job.id).await,
        Err(TransferError::JobNotFound(_))
    ));
    assert!(
        memory
            .transfer
            .transfers(bob, None)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        memory.transfer.transfers(alice, None).await.unwrap().len(),
        1
    );
    // A call for no person sees every job.
    assert_eq!(
        memory.transfer.transfers(None, None).await.unwrap().len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_staged_import_is_imported_once_and_then_deleted() {
    let (source, _source_dir) = rocksdb_memory().await;
    let session = source.sessions.create(None, None).await.unwrap();
    let (_, archive) = exported(&source).await;

    let (target, _target_dir) = rocksdb_memory().await;
    let person = Some(Uuid::new_v4());
    let staged = target
        .transfer
        .stage_import(person, &archive)
        .await
        .unwrap();
    assert_eq!(staged.preview.sessions, 1);
    assert_eq!(staged.scope, ExportScope::All);
    assert!(staged.expires_at > staged.staged_at);
    // Another person has no such staged import.
    assert!(matches!(
        target
            .transfer
            .start_import(Some(Uuid::new_v4()), staged.id, ImportOptions::default())
            .await,
        Err(TransferError::StagedNotFound(_))
    ));
    // The import waits behind it, so the staged archive is still there when
    // it is started again: a done import's is deleted.
    let busy = busy_worker(&target);
    let job = target
        .transfer
        .start_import(person, staged.id, ImportOptions::default())
        .await
        .unwrap();
    assert_eq!(job.kind, TransferKind::Import);
    assert!(matches!(
        target
            .transfer
            .start_import(person, staged.id, ImportOptions::default())
            .await,
        Err(TransferError::AlreadyStarted { .. })
    ));
    drop(busy);
    let done = target.transfer.jobs.wait(person, job.id).await.unwrap();
    let TransferState::Done(outcome) = done.state else {
        panic!("{:?}", done.state);
    };
    let TransferOutcome::Imported(report) = *outcome else {
        panic!("no import");
    };
    assert_eq!(report.result.sessions_imported, 1);
    assert_eq!(report.preview.sessions, 1);
    assert!(target.sessions.get(session).await.is_ok());
    // The staged archive goes when the job ends.
    let store = &target.transfer.jobs.store;
    assert_eq!(store.staged(staged.id).await.unwrap(), None);
    assert!(store.read_file(staged.id).await.unwrap().is_none());
    // Started again after that, there is no such staged import.
    assert!(matches!(
        target
            .transfer
            .start_import(person, staged.id, ImportOptions::default())
            .await,
        Err(TransferError::StagedNotFound(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn streaming_imports_go_through_a_job() {
    let (source, _source_dir) = rocksdb_memory().await;
    source.sessions.create(None, None).await.unwrap();
    let (_, archive) = exported(&source).await;
    let (target, _target_dir) = rocksdb_memory().await;
    let report = target
        .transfer
        .import_now(None, &archive, ImportOptions::default())
        .await
        .unwrap();
    assert_eq!(report.result.sessions_imported, 1);
    let jobs = target.transfer.transfers(None, None).await.unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].kind, TransferKind::Import);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_import_that_neither_skips_nor_overwrites_lists_its_conflicts() {
    let (memory, _dir) = rocksdb_memory().await;
    memory.sessions.create(None, None).await.unwrap();
    let (_, archive) = exported(&memory).await;
    let staged = memory.transfer.stage_import(None, &archive).await.unwrap();
    let job = memory
        .transfer
        .start_import(None, staged.id, ImportOptions::default())
        .await
        .unwrap();
    // Done, with the session it did not import among its errors, as
    // `pcx import` without the daemon does it.
    let ended = memory.transfer.jobs.wait(None, job.id).await.unwrap();
    let TransferState::Done(outcome) = ended.state else {
        panic!("{:?}", ended.state);
    };
    let TransferOutcome::Imported(report) = *outcome else {
        panic!("no import");
    };
    assert_eq!(report.result.sessions_imported, 0);
    assert_eq!(report.result.errors.len(), 1, "{:?}", report.result.errors);
    assert!(report.result.errors[0].contains("already exists"));
    // Skipping what is here, it imports.
    let report = memory
        .transfer
        .import_now(
            None,
            &archive,
            ImportOptions {
                skip_existing: true,
                ..ImportOptions::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(report.result.sessions_skipped, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_run_one_at_a_time_in_order() {
    let (memory, _dir) = rocksdb_memory().await;
    memory.sessions.create(None, None).await.unwrap();
    let mut started = Vec::new();
    // Three people's exports: one person's same export is the one running.
    for _ in 0..3 {
        started.push(
            memory
                .transfer
                .start_export(
                    Some(Uuid::new_v4()),
                    ExportScope::All,
                    ExportOptions::default(),
                    RELEASE,
                )
                .await
                .unwrap(),
        );
    }
    let mut finished = Vec::new();
    for job in &started {
        finished.push(memory.transfer.jobs.wait(job.person, job.id).await.unwrap());
    }
    for pair in finished.windows(2) {
        assert!(pair[0].finished_at <= pair[1].finished_at);
    }
    // Newest first.
    let listed: Vec<Uuid> = memory
        .transfer
        .transfers(None, None)
        .await
        .unwrap()
        .iter()
        .map(|job| job.id)
        .collect();
    let mut newest_first: Vec<Uuid> = started.iter().map(|job| job.id).collect();
    newest_first.reverse();
    assert_eq!(listed, newest_first);
}

/// A job of `state` started `hours` ago, finished then when it is.
fn kept_job(state: TransferState, hours: i64) -> TransferJob {
    let at = Utc::now() - chrono::Duration::hours(hours);
    TransferJob {
        finished_at: state.is_finished().then_some(at),
        started_at: at,
        state,
        ..new_job(TransferKind::Export, ExportScope::All, None)
    }
}

/// A staged import uploaded `hours` ago.
fn kept_staged(hours: i64) -> StagedImport {
    let at = Utc::now() - chrono::Duration::hours(hours);
    StagedImport {
        id: Uuid::new_v4(),
        person: None,
        scope: ExportScope::All,
        preview: ImportPreview::default(),
        staged_at: at,
        expires_at: at + chrono::Duration::hours(STAGED_HOURS),
        job: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_fails_what_a_stop_left_and_sweeps_what_expired() {
    let store: Arc<dyn TransferStore> = Arc::new(post_cortex_blobs::ObjectTransfers::in_memory());
    let queued = kept_job(TransferState::Queued, 0);
    let writing = kept_job(TransferState::Writing(Progress { done: 1, total: 4 }), 0);
    let old = kept_job(TransferState::Failed("old".into()), 25);
    let recent = kept_job(TransferState::Failed("recent".into()), 1);
    let (expired, fresh) = (kept_staged(2), kept_staged(0));
    for job in [&queued, &writing, &old, &recent] {
        store.put_job(job).await.unwrap();
    }
    store.put_staged(&expired).await.unwrap();
    store.put_staged(&fresh).await.unwrap();

    let jobs = Jobs::start(Arc::clone(&store));
    eventually(async || {
        store
            .job(queued.id)
            .await
            .unwrap()
            .is_some_and(|job| job.state.is_finished())
            && store.job(old.id).await.unwrap().is_none()
    })
    .await;
    for id in [queued.id, writing.id] {
        let failed = store.job(id).await.unwrap().unwrap();
        assert_eq!(failed.state, TransferState::Failed(STOPPED.to_string()));
        assert!(failed.finished_at.is_some());
    }
    assert_eq!(store.job(recent.id).await.unwrap(), Some(recent));
    eventually(async || store.staged(expired.id).await.unwrap().is_none()).await;
    assert_eq!(store.staged(fresh.id).await.unwrap(), Some(fresh));
    assert!(!jobs.transferring());
}

/// A call with a reach sees only the jobs of a workspace it reaches (owner
/// 2026-11-27: a grant limited to some workspaces exports them end to end).
#[test]
fn a_call_with_a_reach_sees_the_jobs_of_its_workspaces() {
    let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
    let reach = [mine];
    assert!(within(None, &ExportScope::All));
    assert!(within(Some(&reach), &ExportScope::Workspace(mine)));
    assert!(!within(Some(&reach), &ExportScope::Workspace(other)));
    assert!(!within(Some(&reach), &ExportScope::All));
    assert!(!within(
        Some(&reach),
        &ExportScope::Sessions(vec![Uuid::new_v4()])
    ));
}

/// Export pressed again while the same export is queued or running is that
/// export, not another (staging 2026-11-27).
#[tokio::test]
async fn the_same_export_started_again_is_the_one_running() {
    let (memory, _dir) = rocksdb_memory().await;
    let person = Some(Uuid::new_v4());
    let first = memory
        .transfer
        .start_export(person, ExportScope::All, ExportOptions::default(), RELEASE)
        .await
        .unwrap();
    let again = memory
        .transfer
        .start_export(person, ExportScope::All, ExportOptions::default(), RELEASE)
        .await
        .unwrap();
    let other = memory
        .transfer
        .start_export(
            Some(Uuid::new_v4()),
            ExportScope::All,
            ExportOptions::default(),
            RELEASE,
        )
        .await
        .unwrap();
    if !again.state.is_finished() {
        assert_eq!(again.id, first.id);
    }
    assert_ne!(other.id, first.id);
}

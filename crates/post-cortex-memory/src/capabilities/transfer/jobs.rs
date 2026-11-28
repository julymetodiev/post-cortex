// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Transfer jobs (docs/memory.md, transfer jobs): every export and import
//! of a running instance is a job, run by one worker per instance, one at a
//! time in the order they were started (exports and imports together), in
//! a task of its own, so it runs to its end whatever happens to the call
//! that started it. The calls are `calls`.
//!
//! A job's record is kept in the instance's `TransferStore` when it is
//! started (queued) and when it ends; its progress in between is the
//! instance's own (a watch per job), so a job that was queued or running
//! when the instance stopped is the one left unfinished in the store, and
//! the worker fails it at the next start. The worker also sweeps the store
//! at its start and every hour, between jobs: done exports and finished
//! jobs after 24 hours, staged imports after one hour.

use std::collections::HashMap;
use std::io::BufWriter;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures::StreamExt;
use parking_lot::Mutex;
use post_cortex_core::archive::{
    CompressionType, ExportFile, ExportOptions, ExportScope, ExportSummary, ImportOptions,
    ImportReport, TransferJob, TransferKind, TransferOutcome, TransferState,
};
use post_cortex_ports::TransferStore;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};
use uuid::Uuid;

use crate::capabilities::transfer::{ArchiveFile, Transfer, TransferError};

mod calls;

/// Hours a done export is kept, and a finished job's record.
const KEPT_HOURS: i64 = 24;
/// Hours a staged import is kept.
const STAGED_HOURS: i64 = 1;
/// How often the store is swept.
const SWEEP_EVERY: Duration = Duration::from_secs(3600);
/// Why a job left queued or running by a stop failed.
const STOPPED: &str = "the instance stopped; start it again";

/// The jobs this instance knows: queued, running, or finished but not yet
/// kept in the store.
type Live = Arc<Mutex<HashMap<Uuid, watch::Sender<TransferJob>>>>;

/// What a queued job does.
enum Work {
    /// Write an export of `scope` by the release `release`.
    Export {
        scope: ExportScope,
        options: ExportOptions,
        release: String,
    },
    /// Import the archive of the staged import `staged`.
    Import {
        staged: Uuid,
        options: ImportOptions,
    },
}

/// A job waiting for the worker, with the service that runs it.
struct Queued {
    id: Uuid,
    work: Work,
    transfer: Transfer,
    /// How the write of its record ended: the worker runs a job only once
    /// its record is kept.
    kept: oneshot::Receiver<Result<(), String>>,
}

/// The transfer jobs of one memory instance.
#[derive(Clone)]
pub struct Jobs {
    store: Arc<dyn TransferStore>,
    queue: mpsc::UnboundedSender<Queued>,
    live: Live,
    /// Held while a staged import becomes a job, so it becomes one once.
    starting: Arc<tokio::sync::Mutex<()>>,
}

impl Jobs {
    /// The jobs kept in `store`, with their worker started (inside a Tokio
    /// runtime). The worker ends with the last clone of the queue.
    pub fn start(store: Arc<dyn TransferStore>) -> Self {
        let (queue, queued) = mpsc::unbounded_channel();
        let live = Live::default();
        tokio::spawn(work(queued, Arc::clone(&store), Arc::clone(&live)));
        Self {
            store,
            queue,
            live,
            starting: Arc::default(),
        }
    }

    /// `job`, queued for `work`, in the order of the starts: it takes its
    /// place in the queue here, before this returns, and its record is
    /// written in a task of its own, which the worker waits for before it
    /// runs the job. So a call that goes away while the record is written
    /// leaves no job that never runs (staging 2026-11-27: an export whose
    /// call ended during that write stayed queued, never run, and kept its
    /// instance from being drained), and jobs started one after another run
    /// in that order (0.7.10 queued each from its own task, in whatever
    /// order their writes ended). A job the store did not keep ends failed.
    /// An export of the scope a queued or running export of the same person
    /// covers is that export (staging 2026-11-27: Export pressed again
    /// queued the same export again).
    fn enqueue(&self, job: TransferJob, work: Work, transfer: Transfer) -> TransferJob {
        {
            let mut live = self.live.lock();
            let same = live
                .values()
                .map(|kept| kept.borrow().clone())
                .find(|kept| {
                    job.kind == TransferKind::Export
                        && kept.kind == TransferKind::Export
                        && !kept.state.is_finished()
                        && kept.person == job.person
                        && kept.scope == job.scope
                });
            if let Some(same) = same {
                return same;
            }
            live.insert(job.id, watch::Sender::new(job.clone()));
        }
        let id = job.id;
        let (keeper, kept) = oneshot::channel();
        let queued = Queued {
            id,
            work,
            transfer,
            kept,
        };
        if self.queue.send(queued).is_err() {
            tokio::spawn(self.clone().stopped(id));
            return job;
        }
        tokio::spawn(self.clone().keep(job.clone(), keeper));
        job
    }

    /// Keep `job`'s record (queued) and tell its place in the queue how
    /// that went.
    async fn keep(self, job: TransferJob, keeper: oneshot::Sender<Result<(), String>>) {
        let kept = self.store.put_job(&job).await.map_err(|e| e.to_string());
        if kept.is_ok() {
            info!(
                "Transfer job {} queued: {} of {}",
                job.id,
                kind_name(job.kind),
                job.scope.name()
            );
        }
        // No worker hears it: the queue closed with the job in it.
        if keeper.send(kept).is_err() {
            self.stopped(job.id).await;
        }
    }

    /// Job `id` cannot run: the worker is gone.
    async fn stopped(self, id: Uuid) {
        let why = TransferError::Stopped.to_string();
        self.finish(id, TransferState::Failed(why)).await;
    }

    /// Job `id` is now in `state`.
    fn report(&self, id: Uuid, state: TransferState) {
        if let Some(job) = self.live.lock().get(&id) {
            job.send_modify(|job| job.state = state);
        }
    }

    /// Job `id` ended in `state`: kept in the store, then no longer live.
    async fn finish(&self, id: Uuid, state: TransferState) {
        let finished = {
            let live = self.live.lock();
            let Some(job) = live.get(&id) else {
                warn!("Transfer job {id} ended unknown to this instance");
                return;
            };
            job.send_modify(|job| {
                job.state = state;
                job.finished_at = Some(Utc::now());
            });
            job.borrow().clone()
        };
        match &finished.state {
            TransferState::Failed(why) => warn!("Transfer job {id} failed: {why}"),
            _ => info!("Transfer job {id} done"),
        }
        // Kept live until its record is: a reader sees how it ended.
        match self.store.put_job(&finished).await {
            Ok(()) => {
                self.live.lock().remove(&id);
            }
            Err(e) => warn!("Transfer job {id} ended but its record was not kept: {e}"),
        }
    }

    /// Job `id` as this instance knows it now.
    fn live_job(&self, id: Uuid) -> Option<TransferJob> {
        self.live.lock().get(&id).map(|job| job.borrow().clone())
    }

    /// Job `id`, if `person` sees it within `reach`.
    async fn get(
        &self,
        person: Option<Uuid>,
        reach: Option<&[Uuid]>,
        id: Uuid,
    ) -> Result<TransferJob, TransferError> {
        let job = match self.live_job(id) {
            Some(job) => Some(job),
            None => self.store.job(id).await?,
        };
        job.filter(|job| visible(person, job.person) && within(reach, &job.scope))
            .ok_or(TransferError::JobNotFound(id))
    }

    /// The jobs `person` sees within `reach`, newest first.
    async fn list(
        &self,
        person: Option<Uuid>,
        reach: Option<&[Uuid]>,
    ) -> Result<Vec<TransferJob>, TransferError> {
        let mut jobs: HashMap<Uuid, TransferJob> = self
            .store
            .jobs()
            .await?
            .into_iter()
            .map(|job| (job.id, job))
            .collect();
        for (id, job) in self.live.lock().iter() {
            jobs.insert(*id, job.borrow().clone());
        }
        let mut jobs: Vec<TransferJob> = jobs
            .into_values()
            .filter(|job| visible(person, job.person) && within(reach, &job.scope))
            .collect();
        jobs.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.id.cmp(&a.id)));
        Ok(jobs)
    }

    /// Job `id` once it ended (or as the store keeps it, when this instance
    /// does not run it).
    async fn wait(&self, person: Option<Uuid>, id: Uuid) -> Result<TransferJob, TransferError> {
        let job = self.get(person, None, id).await?;
        if job.state.is_finished() {
            return Ok(job);
        }
        let watching = self.live.lock().get(&id).map(watch::Sender::subscribe);
        if let Some(mut watching) = watching
            && let Ok(ended) = watching.wait_for(|job| job.state.is_finished()).await
        {
            return Ok(ended.clone());
        }
        // No longer live: it ended and its record is kept.
        self.get(person, None, id).await
    }

    /// Whether a job is queued or running.
    fn transferring(&self) -> bool {
        self.live
            .lock()
            .values()
            .any(|job| !job.borrow().state.is_finished())
    }
}

/// `export` or `import`, for the log.
fn kind_name(kind: TransferKind) -> &'static str {
    match kind {
        TransferKind::Export => "export",
        TransferKind::Import => "import",
    }
}

/// Whether a call for `person` sees what is `owner`'s: a call for no person
/// sees everything.
fn visible(person: Option<Uuid>, owner: Option<Uuid>) -> bool {
    person.is_none() || person == owner
}

/// Whether a call with `reach` (none: every workspace) sees a job over
/// `scope`: a job of a workspace it reaches (docs/connect.md 4a).
fn within(reach: Option<&[Uuid]>, scope: &ExportScope) -> bool {
    match (reach, scope) {
        (None, _) => true,
        (Some(reach), ExportScope::Workspace(id)) => reach.contains(id),
        (Some(_), _) => false,
    }
}

/// A new job of `kind` over `scope` for `person`, queued.
fn new_job(kind: TransferKind, scope: ExportScope, person: Option<Uuid>) -> TransferJob {
    TransferJob {
        id: Uuid::new_v4(),
        kind,
        scope,
        person,
        started_at: Utc::now(),
        finished_at: None,
        state: TransferState::Queued,
        preview: None,
    }
}

/// An export's file name: `post-cortex-<scope>-<UTC time>.json[.gz|.zst]`.
fn filename(scope: &ExportScope, compression: CompressionType, at: DateTime<Utc>) -> String {
    format!(
        "post-cortex-{}-{}.{}",
        scope.name(),
        at.format("%Y%m%d-%H%M%S"),
        compression.extension()
    )
}

/// The worker: fail what a stop left unfinished, sweep, then run the queued
/// jobs one at a time and sweep every hour, until the queue closes.
async fn work(
    mut queued: mpsc::UnboundedReceiver<Queued>,
    store: Arc<dyn TransferStore>,
    live: Live,
) {
    recover(store.as_ref(), &live).await;
    sweep(store.as_ref(), &live).await;
    let first = tokio::time::Instant::now() + SWEEP_EVERY;
    let mut hourly = tokio::time::interval_at(first, SWEEP_EVERY);
    loop {
        tokio::select! {
            next = queued.recv() => match next {
                Some(job) => run(job).await,
                None => return,
            },
            _ = hourly.tick() => sweep(store.as_ref(), &live).await,
        }
    }
}

/// Run one job, once its record is kept, in a task of its own, and keep how
/// it ended.
async fn run(queued: Queued) {
    let Queued {
        id,
        work,
        transfer,
        kept,
    } = queued;
    let jobs = transfer.jobs.clone();
    let state = match kept.await {
        Ok(Ok(())) => match tokio::spawn(async move { transfer.run(id, work).await }).await {
            Ok(Ok(outcome)) => TransferState::Done(Box::new(outcome)),
            Ok(Err(e)) => TransferState::Failed(e.to_string()),
            Err(e) => TransferState::Failed(format!("the transfer job stopped: {e}")),
        },
        Ok(Err(e)) => TransferState::Failed(format!("the transfer job was not kept: {e}")),
        Err(e) => TransferState::Failed(format!("the transfer job was not kept: {e}")),
    };
    jobs.finish(id, state).await;
}

/// Fail the jobs the store keeps unfinished that this instance does not
/// run: they were queued or running when the instance stopped.
async fn recover(store: &dyn TransferStore, live: &Live) {
    let jobs = match store.jobs().await {
        Ok(jobs) => jobs,
        Err(e) => {
            warn!("Transfer jobs not read at start: {e}");
            return;
        }
    };
    for mut job in jobs {
        if job.state.is_finished() || live.lock().contains_key(&job.id) {
            continue;
        }
        job.state = TransferState::Failed(STOPPED.to_string());
        job.finished_at = Some(Utc::now());
        match store.put_job(&job).await {
            Ok(()) => warn!("Transfer job {} failed: {STOPPED}", job.id),
            Err(e) => warn!("Transfer job {} left unfinished: {e}", job.id),
        }
    }
}

/// Delete what is kept past its time: finished jobs (with a done export's
/// file) after a day, staged imports no running job reads after an hour.
async fn sweep(store: &dyn TransferStore, live: &Live) {
    let now = Utc::now();
    let kept = chrono::Duration::hours(KEPT_HOURS);
    let old = |job: &TransferJob| {
        job.state.is_finished() && job.finished_at.is_some_and(|at| at + kept <= now)
    };
    live.lock().retain(|_, job| !old(&job.borrow()));
    let mut expired = Vec::new();
    match store.jobs().await {
        Ok(jobs) => expired.extend(jobs.iter().filter(|job| old(job)).map(|job| job.id)),
        Err(e) => warn!("Transfer sweep: the jobs not read: {e}"),
    }
    let running = |id: Uuid| {
        live.lock()
            .get(&id)
            .is_some_and(|job| !job.borrow().state.is_finished())
    };
    match store.staged_imports().await {
        Ok(staged) => expired.extend(
            staged
                .iter()
                .filter(|staged| staged.expires_at <= now && !staged.job.is_some_and(running))
                .map(|staged| staged.id),
        ),
        Err(e) => warn!("Transfer sweep: the staged imports not read: {e}"),
    }
    for id in expired {
        if let Err(e) = store.delete(id).await {
            warn!("Transfer sweep: {id} not deleted: {e}");
        }
    }
}

impl Transfer {
    /// Run job `id`'s `work`; an import's staged archive is deleted when it
    /// ends.
    async fn run(&self, id: Uuid, work: Work) -> Result<TransferOutcome, TransferError> {
        match work {
            Work::Export {
                scope,
                options,
                release,
            } => self.run_export(id, scope, options, &release).await,
            Work::Import { staged, options } => {
                let imported = self.run_import(id, staged, options).await;
                if let Err(e) = self.jobs.store.delete(staged).await {
                    warn!("The archive of staged import {staged} was not deleted: {e}");
                }
                imported
            }
        }
    }

    /// Count and write the export into a temporary file, then keep it.
    async fn run_export(
        &self,
        id: Uuid,
        scope: ExportScope,
        options: ExportOptions,
        release: &str,
    ) -> Result<TransferOutcome, TransferError> {
        let report = |state| self.jobs.report(id, state);
        let filename = filename(&scope, options.compression, Utc::now());
        let plan = self.plan(scope, options, release, &report).await?;
        let header = plan.header.clone();
        let file = ArchiveFile::temporary()?;
        let out = std::fs::File::create(file.path())?;
        let size = plan.write(Box::new(BufWriter::new(out)), &report).await?;
        self.jobs.store.put_file(id, file.path()).await?;
        Ok(TransferOutcome::Exported(ExportFile {
            filename,
            summary: ExportSummary::of(&header, size),
            expires_at: Utc::now() + chrono::Duration::hours(KEPT_HOURS),
        }))
    }

    /// Read the staged archive back into a temporary file and import it.
    async fn run_import(
        &self,
        id: Uuid,
        staged: Uuid,
        options: ImportOptions,
    ) -> Result<TransferOutcome, TransferError> {
        let mut stream = self
            .jobs
            .store
            .read_file(staged)
            .await?
            .ok_or(TransferError::StagedNotFound(staged))?;
        let archive = ArchiveFile::temporary()?;
        let mut local = tokio::fs::File::create(archive.path()).await?;
        while let Some(chunk) = stream.next().await {
            local.write_all(&chunk?).await?;
        }
        local.flush().await?;
        drop(local);
        let report = |state| self.jobs.report(id, state);
        let (preview, result) = self.import_reporting(&archive, options, &report).await?;
        Ok(TransferOutcome::Imported(ImportReport { preview, result }))
    }
}

#[cfg(test)]
mod tests;

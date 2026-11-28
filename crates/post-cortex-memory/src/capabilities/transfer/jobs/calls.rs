// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The Transfer methods of the transfer jobs (docs/memory.md, the calls):
//! start an export, stage and start an import, read a job, the jobs and a
//! done export's file, and the streaming forms that start a job and wait
//! for it.

use chrono::Utc;
use post_cortex_core::archive::{
    ExportFile, ExportOptions, ExportScope, ImportOptions, ImportReport, StagedImport, TransferJob,
    TransferKind, TransferOutcome, TransferState,
};
use post_cortex_ports::FileStream;
use tracing::warn;
use uuid::Uuid;

use crate::capabilities::transfer::jobs::{STAGED_HOURS, STOPPED, Work, new_job, visible};
use crate::capabilities::transfer::{ArchiveFile, Transfer, TransferError, model};

impl Transfer {
    /// Start an export of `scope` with `options` by the release `release`
    /// for `person`: the job, queued, at once.
    ///
    /// # Errors
    /// The workspace of the scope does not exist, or the job cannot be
    /// kept.
    pub async fn start_export(
        &self,
        person: Option<Uuid>,
        scope: ExportScope,
        options: ExportOptions,
        release: &str,
    ) -> Result<TransferJob, TransferError> {
        self.check_scope(&scope)?;
        let job = new_job(TransferKind::Export, scope.clone(), person);
        let work = Work::Export {
            scope,
            options,
            release: release.to_string(),
        };
        Ok(self.jobs.enqueue(job, work, self.clone()))
    }

    /// Keep `archive` as a staged import of `person` for an hour, with what
    /// importing it with the default settings would do (its preview pass,
    /// which refuses a broken archive or another model's vectors).
    ///
    /// # Errors
    /// The archive cannot be read, its vectors are another model's, or the
    /// store failed.
    pub async fn stage_import(
        &self,
        person: Option<Uuid>,
        archive: &ArchiveFile,
    ) -> Result<StagedImport, TransferError> {
        let options = self.with_model(ImportOptions::default());
        let scan = self.scan(archive, &options).await?;
        if let Some(why) = model::mismatch(&scan.vectors, options.embedding_model.as_ref()) {
            return Err(TransferError::ModelMismatch(why));
        }
        let staged_at = Utc::now();
        let staged = StagedImport {
            id: Uuid::new_v4(),
            person,
            scope: scan.scope,
            preview: scan.preview,
            staged_at,
            expires_at: staged_at + chrono::Duration::hours(STAGED_HOURS),
            job: None,
        };
        let store = &self.jobs.store;
        store.put_file(staged.id, archive.path()).await?;
        if let Err(e) = store.put_staged(&staged).await {
            // The file goes with the record that was not kept.
            if let Err(left) = store.delete(staged.id).await {
                warn!(
                    "The archive of staged import {} was left: {left}",
                    staged.id
                );
            }
            return Err(e.into());
        }
        Ok(staged)
    }

    /// Start the import of the staged import `staged` of `person` with
    /// `options`: the job, queued, at once. A staged import is imported
    /// once; its archive is deleted when the job ends.
    ///
    /// # Errors
    /// The caller has no such staged import (or it expired), it is already
    /// imported, or the store failed.
    pub async fn start_import(
        &self,
        person: Option<Uuid>,
        staged: Uuid,
        options: ImportOptions,
    ) -> Result<TransferJob, TransferError> {
        let starting = self.jobs.starting.lock().await;
        let now = Utc::now();
        let mut kept = self
            .jobs
            .store
            .staged(staged)
            .await?
            .filter(|kept| visible(person, kept.person) && kept.expires_at > now)
            .ok_or(TransferError::StagedNotFound(staged))?;
        if let Some(job) = kept.job {
            return Err(TransferError::AlreadyStarted { staged, job });
        }
        let job = TransferJob {
            preview: Some(kept.preview.clone()),
            ..new_job(TransferKind::Import, kept.scope.clone(), person)
        };
        kept.job = Some(job.id);
        self.jobs.store.put_staged(&kept).await?;
        drop(starting);
        let work = Work::Import { staged, options };
        Ok(self.jobs.enqueue(job, work, self.clone()))
    }

    /// Job `id` of `person`, within the call's `reach` (none: every
    /// workspace; a call with one sees the jobs of its workspaces).
    ///
    /// # Errors
    /// The caller has no such job, or the store failed.
    pub async fn transfer(
        &self,
        person: Option<Uuid>,
        reach: Option<&[Uuid]>,
        id: Uuid,
    ) -> Result<TransferJob, TransferError> {
        self.jobs.get(person, reach, id).await
    }

    /// The jobs of `person` still kept within `reach`, newest first.
    ///
    /// # Errors
    /// The store failed.
    pub async fn transfers(
        &self,
        person: Option<Uuid>,
        reach: Option<&[Uuid]>,
    ) -> Result<Vec<TransferJob>, TransferError> {
        self.jobs.list(person, reach).await
    }

    /// The file of the done export `id` of `person` within `reach`, as a
    /// stream.
    ///
    /// # Errors
    /// The caller has no such job, it is no done export (a failed one: its
    /// error), its file is no longer kept, or the store failed.
    pub async fn read_export(
        &self,
        person: Option<Uuid>,
        reach: Option<&[Uuid]>,
        id: Uuid,
    ) -> Result<(ExportFile, FileStream), TransferError> {
        let file = match self.jobs.get(person, reach, id).await?.state {
            TransferState::Done(outcome) => match *outcome {
                TransferOutcome::Exported(file) => file,
                TransferOutcome::Imported(_) => return Err(TransferError::NotExported(id)),
            },
            TransferState::Failed(why) => return Err(TransferError::Failed(why)),
            _ => return Err(TransferError::NotExported(id)),
        };
        if file.expires_at <= Utc::now() {
            return Err(TransferError::ExportGone(id));
        }
        let stream = self
            .jobs
            .store
            .read_file(id)
            .await?
            .ok_or(TransferError::ExportGone(id))?;
        Ok((file, stream))
    }

    /// An export as a streaming client takes it: started as a job, waited
    /// for, then its file.
    ///
    /// # Errors
    /// As [`Self::start_export`] and [`Self::read_export`].
    pub async fn export_now(
        &self,
        person: Option<Uuid>,
        scope: ExportScope,
        options: ExportOptions,
        release: &str,
    ) -> Result<(ExportFile, FileStream), TransferError> {
        let job = self.start_export(person, scope, options, release).await?;
        self.jobs.wait(person, job.id).await?;
        self.read_export(person, None, job.id).await
    }

    /// An import as a streaming client makes it: `archive` staged, imported
    /// with `options` as a job, waited for.
    ///
    /// # Errors
    /// As [`Self::stage_import`] and [`Self::start_import`], or the job
    /// failed (its error).
    pub async fn import_now(
        &self,
        person: Option<Uuid>,
        archive: &ArchiveFile,
        options: ImportOptions,
    ) -> Result<ImportReport, TransferError> {
        let staged = self.stage_import(person, archive).await?;
        let job = self.start_import(person, staged.id, options).await?;
        match self.jobs.wait(person, job.id).await?.state {
            TransferState::Done(outcome) => match *outcome {
                TransferOutcome::Imported(report) => Ok(report),
                TransferOutcome::Exported(_) => Err(TransferError::Failed(format!(
                    "transfer job {} left an export",
                    job.id
                ))),
            },
            TransferState::Failed(why) => Err(TransferError::Failed(why)),
            _ => Err(TransferError::Failed(STOPPED.to_string())),
        }
    }

    /// Whether a transfer job is queued or running on this instance (a
    /// stop now fails it).
    pub fn transferring(&self) -> bool {
        self.jobs.transferring()
    }
}

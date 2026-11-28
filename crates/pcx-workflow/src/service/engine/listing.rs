// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The runs read a page at a time (docs/modules/workflow.md, history and
//! alerts): a workflow's or every one's, in one status or any, by their
//! keys and never every run.

use pcx_module_api::{ModuleError, ModuleErrorKind};
use post_cortex_proto::workflow::{Run, RunStatus};

use crate::ports::{Kept, Listing, Runs};
use crate::service::engine::Engine;

/// Runs a listing gives when it names no limit.
const RUNS: usize = 50;

impl Engine {
    /// The runs of workflow `workflow` (empty: of every one) in status
    /// `status` (unspecified: in any), after run `before` (empty: from the
    /// first), the most recently changed first, at most `limit` (0: 50),
    /// and whether more follow.
    ///
    /// # Errors
    /// `InvalidArgument` for a value that is no status; `NotFound` when
    /// `before` is none of them; memory failed.
    pub async fn runs(
        &self,
        workflow: &str,
        status: i32,
        before: &str,
        limit: u32,
    ) -> Result<(Vec<Kept<Run>>, bool), ModuleError> {
        let status = match RunStatus::try_from(status) {
            Ok(RunStatus::Unspecified) => None,
            Ok(status) => Some(status),
            Err(_) => {
                return Err(ModuleError::new(
                    ModuleErrorKind::InvalidArgument,
                    format!("{status} is no status of a run"),
                ));
            }
        };
        let listing = Listing {
            workflow: Some(workflow).filter(|w| !w.is_empty()),
            status,
            before: Some(before).filter(|b| !b.is_empty()),
            // A u32 fits a usize here.
            limit: if limit == 0 { RUNS } else { limit as usize },
        };
        self.ports.runs.of(listing).await
    }

    /// The runs, for what lists them with their workflows.
    #[must_use]
    pub fn runs_port(&self) -> &dyn Runs {
        self.ports.runs.as_ref()
    }
}

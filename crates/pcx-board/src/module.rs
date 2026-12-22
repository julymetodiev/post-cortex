// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The `board` module: its manifest (document kinds, view, the modules it
//! uses) and its tools over the board service, whose ports are its host
//! handle in the caller's scope and workspace.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use pcx_documents::HostDocuments;
use pcx_module_api::grpc::{self, GrpcChannel};
use pcx_module_api::{
    API_VERSION, Capability, HostContext, Manifest, Module, ModuleError, ModuleHost, ModuleKind,
    Scope,
};
use post_cortex_proto::board::boards_server::BoardsServer;
use post_cortex_proto::module::EmittedEvent;
use tokio_util::sync::CancellationToken;

use crate::adapters::{
    DECISION_APPROVED, DECISION_DECLINED, DECISION_MADE, HostPorts, TASK_CREATED, TASK_MOVED,
};
use crate::domain::MODULE_ID;
use crate::handlers::Handlers;
use crate::service::Service;
use crate::{schemas, specs, view};

/// The memory module, whose tools keep the board's documents and records.
const MEMORY: &str = "post-cortex.memory";

/// The git tools, which give a branch's commits.
const GIT: &str = "tools-git";

/// The deadline of the module's own calls at start (the boards filled in).
const FILL_DEADLINE: Duration = Duration::from_secs(600);

/// How long the module waits before it looks at the workspaces again, when
/// memory does not answer yet.
const AGAIN: Duration = Duration::from_secs(10);

/// What a started module works with.
#[derive(Clone)]
pub struct Running {
    /// Its channel to the services of the modules it uses (W23).
    pub channel: GrpcChannel,
    /// Its handle on the host: the bus its events go to.
    pub host: Arc<dyn ModuleHost>,
    /// Cancelled when it stops: its own work ends.
    pub stop: CancellationToken,
}

impl Running {
    /// In every workspace, once memory answers: the comments and decisions
    /// written before they named their board get it ([`Service::fill_boards`]),
    /// and the tasks written before they kept when their text was set get
    /// it ([`Service::fill_texts`]), and what an earlier fill wrote as the
    /// board is given back to its author ([`Service::fill_authors`]). A
    /// workspace that cannot be filled is said and does not hold the others.
    fn fill_documents(&self) {
        let running = self.clone();
        tokio::spawn(async move {
            let every = || {
                let scope = Scope::own(MODULE_ID, "", FILL_DEADLINE, running.stop.child_token());
                let channel = running.channel.clone();
                async move { pcx_documents::every_workspace(&channel, &scope).await }
            };
            let Some(workspaces) =
                pcx_module_api::when_answered(&running.stop, AGAIN, "the boards' fill", every)
                    .await
            else {
                return;
            };
            for workspace in workspaces {
                match running.fill(&workspace).await {
                    Ok(0) => {}
                    Ok(n) => {
                        tracing::info!(%workspace, filled = n, "comments and decisions name their board, and tasks when their text was set")
                    }
                    Err(e) => {
                        tracing::warn!(%workspace, "a workspace's comments, decisions and tasks were not all filled: {e}")
                    }
                }
            }
        });
    }

    /// The boards of `workspace`'s comments and decisions, and when its
    /// tasks' texts were set, filled in.
    async fn fill(&self, workspace: &str) -> Result<usize, ModuleError> {
        let scope = Scope::own(MODULE_ID, workspace, FILL_DEADLINE, self.stop.child_token());
        let docs = HostDocuments::new(self.channel.clone(), &scope, workspace);
        let ports = HostPorts::new(self, &scope, workspace);
        let service = Service::new(&docs, &ports, &ports, &ports, Some(MODULE_ID), None);
        Ok(service.fill_boards().await?
            + service.fill_texts().await?
            + service.fill_authors(MODULE_ID).await?)
    }
}

/// The running module, shared by the module and its service; none until
/// it starts.
pub type Shared = pcx_module_api::Slot<Running>;

impl pcx_module_api::Stop for Running {
    /// End what it started: its tasks end with its token.
    fn stop(&self) {
        self.stop.cancel();
    }
}

/// The `board` module.
pub struct BoardModule {
    manifest: Manifest,
    running: Shared,
}

impl BoardModule {
    /// The module's id.
    pub const ID: &'static str = MODULE_ID;

    /// The module.
    /// `version`: the release it is built in (docs/ARCHITECTURE.md section 3).
    #[must_use]
    pub fn new(version: &str) -> Self {
        Self {
            manifest: Manifest {
                description: "Boards, tasks, plans, comments and decisions; decisions with a risk wait for a person.".to_string(),
                id: MODULE_ID.to_string(),
                version: version.to_string(),
                api: Some(API_VERSION),
                kind: ModuleKind::Tool.into(),
                capabilities: vec![Capability::WriteMemory.into()],
                document_kinds: schemas::document_kinds(),
                views: view::views(),
                uses: vec![MEMORY.to_string(), GIT.to_string()],
                services: vec![specs::SERVICE.to_string()],
                descriptors: post_cortex_proto::BOARD_DESCRIPTOR_SET.to_vec(),
                rpcs: specs::rpcs(),
                emits: events(),
                ..Manifest::default()
            },
            running: Shared::new(Self::ID),
        }
    }
}

/// The events it emits (docs/modules/board.md, events).
fn events() -> Vec<EmittedEvent> {
    [
        (TASK_CREATED, "TaskCreated", "A task was added."),
        (TASK_MOVED, "TaskMoved", "A task changed column."),
        (
            DECISION_MADE,
            "DecisionMade",
            "A decision was taken on a task.",
        ),
        (
            DECISION_APPROVED,
            "DecisionApproved",
            "A decision was approved, by a person or the team's policy.",
        ),
        (
            DECISION_DECLINED,
            "DecisionDeclined",
            "A person declined a decision that waited.",
        ),
    ]
    .map(|(name, message, description)| EmittedEvent {
        name: name.to_string(),
        r#type: format!("pcx.board.v1.{message}"),
        description: description.to_string(),
    })
    .to_vec()
}

#[async_trait]
impl Module for BoardModule {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn start(&self, ctx: HostContext) -> Result<(), ModuleError> {
        let running = Running {
            channel: ctx.channel,
            host: ctx.host,
            stop: CancellationToken::new(),
        };
        running.fill_documents();
        self.running.start(running);
        Ok(())
    }

    /// Its `pcx.board.v1.Boards` service.
    fn services(&self) -> Option<GrpcChannel> {
        let handlers = Handlers {
            shared: self.running.clone(),
        };
        Some(grpc::routes(tonic::service::Routes::new(
            BoardsServer::new(handlers),
        )))
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        self.running.stop();
        Ok(())
    }
}

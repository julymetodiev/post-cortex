// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The `context` module: its manifest (kind `context_engine`, the memory
//! it uses) and its engine over its host handle.

use std::sync::Arc;

use async_trait::async_trait;
use pcx_module_api::context::ContextEngine;
use pcx_module_api::grpc::GrpcChannel;
use pcx_module_api::model::ModelMessage;
use pcx_module_api::{
    API_VERSION, Capability, Event, HostContext, Manifest, Module, ModuleError, ModuleHost,
    ModuleKind, Outcome, Scope, Slot,
};

use crate::adapters::HostMemory;
use crate::service::Engine;

/// The module's id.
const MODULE_ID: &str = "context";

/// The memory module, whose tools recall and keep summaries.
const MEMORY: &str = "post-cortex.memory";

/// What the started module works with.
#[derive(Clone)]
struct Started {
    host: Arc<dyn ModuleHost>,
    /// The module's host channel, to memory's `pcx.v1`.
    channel: GrpcChannel,
}

/// The engine, once the module runs.
struct Running {
    started: Slot<Started>,
}

#[async_trait]
impl ContextEngine for Running {
    async fn recall(
        &self,
        scope: &Scope,
        session: &str,
        prompt: &str,
    ) -> Result<String, ModuleError> {
        let memory = HostMemory::new(self.started.get()?.channel, scope);
        Engine { memory: &memory }.recall(session, prompt).await
    }

    async fn summarize(
        &self,
        scope: &Scope,
        session: &str,
        model: &str,
        messages: &[ModelMessage],
    ) -> Result<String, ModuleError> {
        let started = self.started.get()?;
        let models = started.host.model().await?;
        let memory = HostMemory::new(started.channel, scope);
        Engine { memory: &memory }
            .summarize(models.as_ref(), scope, session, model, messages)
            .await
    }
}

/// The `context` module.
pub struct ContextModule {
    manifest: Manifest,
    running: Arc<Running>,
}

impl ContextModule {
    /// The module's id.
    pub const ID: &'static str = MODULE_ID;

    /// The module.
    /// `version`: the release it is built in (docs/ARCHITECTURE.md section 3).
    #[must_use]
    pub fn new(version: &str) -> Self {
        Self {
            manifest: Manifest {
                description: "Recalls memory for a turn and compacts long transcripts.".to_string(),
                id: MODULE_ID.to_string(),
                version: version.to_string(),
                api: Some(API_VERSION),
                kind: ModuleKind::ContextEngine.into(),
                capabilities: vec![Capability::WriteMemory.into()],
                uses: vec![MEMORY.to_string()],
                ..Manifest::default()
            },
            running: Arc::new(Running {
                started: Slot::new(MODULE_ID),
            }),
        }
    }
}

#[async_trait]
impl Module for ContextModule {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn start(&self, ctx: HostContext) -> Result<(), ModuleError> {
        self.running.started.put(Started {
            host: ctx.host,
            channel: ctx.channel,
        });
        Ok(())
    }

    async fn on_event(&self, _: &Scope, _: &Event) -> Result<Outcome, ModuleError> {
        Ok(Outcome::default())
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        self.running.started.clear();
        Ok(())
    }

    fn context_engine(&self) -> Option<Arc<dyn ContextEngine>> {
        Some(Arc::clone(&self.running) as Arc<dyn ContextEngine>)
    }
}

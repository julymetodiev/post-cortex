// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The `tools-fs` module: its manifest and its tools over the sandbox its
//! host binds to the policy the operator grants it.

use std::sync::Arc;

use async_trait::async_trait;
use pcx_module_api::grpc::{self, GrpcChannel};
use pcx_module_api::sandbox::Sandbox;
use pcx_module_api::{
    API_VERSION, Capability, HostContext, Manifest, Module, ModuleError, ModuleHost, ModuleKind,
};
use post_cortex_proto::tools_fs::files_server::FilesServer;

use crate::handlers::Handlers;
use crate::specs;

/// The module's host handle, shared by the module and its service; none
/// until it starts.
pub type Shared = pcx_module_api::Slot<Arc<dyn ModuleHost>>;

/// The sandbox of the running module of `shared`.
///
/// # Errors
/// `Unavailable` before it starts; the host gives it no sandbox.
pub async fn sandbox(shared: &Shared) -> Result<Arc<dyn Sandbox>, ModuleError> {
    shared.get()?.sandbox().await
}

/// The `tools-fs` module.
pub struct FsModule {
    manifest: Manifest,
    host: Shared,
}

impl FsModule {
    /// The module's id.
    pub const ID: &'static str = "tools-fs";

    /// The module.
    /// `version`: the release it is built in (docs/ARCHITECTURE.md section 3).
    #[must_use]
    pub fn new(version: &str) -> Self {
        Self {
            manifest: Manifest {
                description: "Reads and writes files under the roots it is granted.".to_string(),
                id: Self::ID.to_string(),
                version: version.to_string(),
                api: Some(API_VERSION),
                kind: ModuleKind::Tool.into(),
                capabilities: vec![Capability::Filesystem.into()],
                services: vec![specs::SERVICE.to_string()],
                descriptors: post_cortex_proto::TOOLS_FS_DESCRIPTOR_SET.to_vec(),
                rpcs: specs::rpcs(),
                ..Manifest::default()
            },
            host: Shared::new(Self::ID),
        }
    }
}

#[async_trait]
impl Module for FsModule {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    async fn start(&self, ctx: HostContext) -> Result<(), ModuleError> {
        self.host.put(ctx.host);
        Ok(())
    }

    /// Its `pcx.tools.fs.v1.Files` service.
    fn services(&self) -> Option<GrpcChannel> {
        let handlers = Handlers {
            shared: self.host.clone(),
        };
        Some(grpc::routes(tonic::service::Routes::new(FilesServer::new(
            handlers,
        ))))
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        Ok(())
    }
}

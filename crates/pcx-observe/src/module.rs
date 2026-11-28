// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The `observe` module: its manifest (its configuration and its service,
//! each RPC an agent's tool) and its service over its environments' APIs.

use std::sync::Arc;

use async_trait::async_trait;
use pcx_module_api::grpc::{self, GrpcChannel};
use pcx_module_api::{
    API_VERSION, Capability, HostContext, Manifest, Module, ModuleError, ModuleKind,
};
use pcx_module_api::{Effect, Visibility};
use post_cortex_proto::observe::ObserveConfig;
use post_cortex_proto::observe::observe_server::ObserveServer;
use prost::Name;

use crate::adapters::HttpApis;
use crate::domain::MODULE_ID;
use crate::handlers::Handlers;
use crate::service;

/// The module's service.
const SERVICE: &str = "pcx.observe.v1.Observe";

/// Each RPC of the service and its tool name: all an agent may call.
const RPCS: [(&str, &str, Visibility, Effect); 8] = [
    (
        "QueryMetrics",
        "metrics_query",
        Visibility::Both,
        Effect::Read,
    ),
    ("QueryLogs", "logs_query", Visibility::Both, Effect::Read),
    ("ListAlerts", "alerts_list", Visibility::Both, Effect::Read),
    ("GetCluster", "cluster_get", Visibility::Both, Effect::Read),
    ("PodLog", "pod_log", Visibility::Both, Effect::Read),
    ("GetJobs", "jobs_get", Visibility::Both, Effect::Read),
    ("AllocLog", "alloc_log", Visibility::Both, Effect::Read),
    ("GetNodes", "node_get", Visibility::Both, Effect::Read),
];

/// What a started module works with.
pub struct Running {
    /// Its configuration, checked.
    pub config: ObserveConfig,
    /// Its environments' APIs.
    pub apis: HttpApis,
}

/// The running module, shared by the module and its service; none until
/// it starts.
pub type Shared = pcx_module_api::Slot<Arc<Running>>;

/// The `observe` module.
pub struct ObserveModule {
    manifest: Manifest,
    running: Shared,
}

impl ObserveModule {
    /// The module's id.
    pub const ID: &'static str = MODULE_ID;

    /// The module.
    /// `version`: the release it is built in (docs/ARCHITECTURE.md section 3).
    #[must_use]
    pub fn new(version: &str) -> Self {
        Self {
            manifest: Manifest {
                description: "Reads a running system, never changes it: metrics (Prometheus), logs (Loki), alerts (Alertmanager) and a cluster (Kubernetes, or Nomad: jobs, allocations, nodes), per environment.".to_string(),
                id: MODULE_ID.to_string(),
                version: version.to_string(),
                api: Some(API_VERSION),
                kind: ModuleKind::Tool.into(),
                capabilities: vec![Capability::Network.into()],
                config_type: ObserveConfig::full_name(),
                services: vec![SERVICE.to_string()],
                descriptors: post_cortex_proto::OBSERVE_DESCRIPTOR_SET.to_vec(),
                rpcs: pcx_module_api::rpcs(SERVICE, &RPCS),
                ..Manifest::default()
            },
            running: Shared::new(Self::ID),
        }
    }
}

#[async_trait]
impl Module for ObserveModule {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The host has checked the configuration against its message.
    async fn start(&self, ctx: HostContext) -> Result<(), ModuleError> {
        let config = service::checked(ctx.config()?)?;
        self.running.put(Arc::new(Running {
            config,
            apis: HttpApis::new(ctx.host),
        }));
        Ok(())
    }

    /// Its `pcx.observe.v1.Observe` service.
    fn services(&self) -> Option<GrpcChannel> {
        let handlers = Handlers {
            shared: self.running.clone(),
        };
        Some(grpc::routes(tonic::service::Routes::new(
            ObserveServer::new(handlers),
        )))
    }

    async fn stop(&self) -> Result<(), ModuleError> {
        self.running.clear();
        Ok(())
    }
}

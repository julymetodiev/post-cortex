// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! `pcx-webhooks`: the webhooks module as a module process (the cloud catalog's),
//! serving `pcx.module.v1` on the socket its host names in
//! `PCX_MODULE_SOCKET`.

use std::process::ExitCode;
use std::sync::Arc;

use pcx_webhooks::WebhooksModule;

use pcx_module_alloc as _;

#[tokio::main]
async fn main() -> ExitCode {
    pcx_module_api::main(
        "pcx-webhooks",
        Arc::new(WebhooksModule::new(pcx_release::VERSION)),
    )
    .await
}

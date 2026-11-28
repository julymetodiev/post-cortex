// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The build the tests' daemon names: a binary's in a release
//! (docs/ARCHITECTURE.md section 3).

use post_cortex_transport::memory::Build;

/// The tests' build.
pub const BUILD: Build = Build {
    version: "0.0.0-test",
    commit: "",
};

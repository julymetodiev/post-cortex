// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The release version of post-cortex (docs/ARCHITECTURE.md section 3): this
//! crate's own `version`, outside the workspace's manifest. Only a binary's
//! `main` reads it; a library takes the version as a value, so a release's
//! bump compiles this crate and the binaries only.

/// The release this build is.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit it is built from (abbreviated); empty when unknown (a build
/// outside a checkout).
pub const COMMIT: &str = env!("PCX_COMMIT");

#[cfg(test)]
mod tests {
    use super::*;

    /// The commit is the checkout's HEAD (this test runs in one).
    #[test]
    fn the_release_names_the_commit_of_the_checkout() {
        let head = std::process::Command::new("git")
            .args(["rev-parse", "--short=12", "HEAD"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        assert_eq!(COMMIT, String::from_utf8_lossy(&head.stdout).trim());
        assert_eq!(COMMIT.len(), 12);
    }
}

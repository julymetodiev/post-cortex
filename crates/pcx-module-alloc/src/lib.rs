// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The allocator of a module's process (docs/modules/dynamic.md, limits):
//! a binary that serves a module takes it with `use pcx_module_alloc as _;`.
//!
//! A module's memory limit is read from its process's resident memory, so
//! what a process has freed must go back to the system. glibc keeps it, in
//! an arena per thread: on 2026-12-29 the workflow module held 222 MB of
//! its 256 with 14 MB in use, and was killed as its next runs began. On
//! Linux a module's process therefore runs on jemalloc, returning each
//! freed page at once. FreeBSD's own allocator is jemalloc, and macOS keeps
//! its own.

#[cfg(target_os = "linux")]
mod linux;

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! jemalloc as the process's allocator, with its settings.

use tikv_jemallocator::Jemalloc;

#[global_allocator]
static ALLOCATOR: Jemalloc = Jemalloc;

/// jemalloc's settings, which it reads at its first allocation through the
/// C string this symbol points to: freed pages are returned at once, not
/// after ten seconds.
// SAFETY: the symbol is jemalloc's own weak `malloc_conf`, defined once in a
// process and read as a pointer to a NUL-terminated string, which this is.
#[unsafe(export_name = "_rjem_malloc_conf")]
static MALLOC_CONF: &[u8; 34] = b"dirty_decay_ms:0,muzzy_decay_ms:0\0";

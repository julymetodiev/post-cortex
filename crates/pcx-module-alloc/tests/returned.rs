// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a process has freed goes back to the system, though small pieces
//! of it stay in use between: glibc keeps such memory.
#![cfg(target_os = "linux")]

use pcx_module_alloc as _;

/// The process's resident memory, in MB; none when the system does not say.
fn resident() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmRSS"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

#[test]
fn freed_memory_is_returned_at_once() {
    let threads: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(|| {
                let blocks: Vec<Vec<u8>> = (0..64 * 1024).map(|_| vec![1; 512]).collect();
                let held = resident().unwrap();
                let kept: Vec<Vec<u8>> = blocks.into_iter().step_by(1024).collect();
                (held, kept)
            })
        })
        .collect();
    let done: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let held = done.iter().map(|(held, _)| *held).max().unwrap();
    let after = resident().unwrap();
    assert!(held > 32, "{held} MB held at once");
    assert!(
        after < 24,
        "{after} MB resident after the blocks were freed"
    );
}

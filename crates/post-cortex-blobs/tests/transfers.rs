// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The transfer port's conformance suite over the object store adapter, in
//! memory and in a local directory (the S3 client is the object store's).
#![cfg(test)]

use post_cortex_blobs::ObjectTransfers;
use post_cortex_ports::TransferStore;

async fn in_memory() -> (ObjectTransfers, ()) {
    (ObjectTransfers::in_memory(), ())
}

async fn local() -> (ObjectTransfers, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (ObjectTransfers::local(dir.path()).unwrap(), dir)
}

mod in_memory {
    post_cortex_ports::transfer_conformance_suite!(crate::in_memory());
}

mod local {
    post_cortex_ports::transfer_conformance_suite!(crate::local());
}

/// A local store keeps its files under `<directory>/transfers`, which it
/// makes when missing.
#[tokio::test]
async fn a_local_store_keeps_its_files_under_transfers() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let store = ObjectTransfers::local(&data).unwrap();
    let id = uuid::Uuid::new_v4();
    let archive = dir.path().join("archive.json");
    std::fs::write(&archive, b"{}").unwrap();
    assert_eq!(store.put_file(id, &archive).await.unwrap(), 2);
    let kept = data.join("transfers").join("files").join(id.to_string());
    assert_eq!(std::fs::read(&kept).unwrap(), b"{}");
    assert!(store.delete(id).await.unwrap());
    assert!(!kept.exists());
}

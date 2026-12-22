// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The counts a gRPC answer carries, as the gateway meters them.

use super::*;
use post_cortex_proto::pb;

/// A count of 0 is off the wire (proto3), and still a count: a file the
/// workspace had stores nothing (staging 0.7.21: the gateway logged
/// `stored_bytes: not a count` and metered nothing).
#[test]
fn a_count_of_zero_in_a_grpc_answer_is_read() {
    let had = pb::AttachedBlob {
        attachment: Some(pb::Attachment::default()),
        stored_bytes: 0,
    }
    .encode_to_vec();
    assert_eq!(
        grpc_answer_count("/pcx.v1.Blobs/AttachBlob", &had, "stored_bytes").unwrap(),
        0
    );
    let put = pb::BlobInfo {
        stored_bytes: 530,
        ..Default::default()
    }
    .encode_to_vec();
    assert_eq!(
        grpc_answer_count("/pcx.v1.Blobs/PutBlob", &put, "stored_bytes").unwrap(),
        530
    );
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::time::Instant;

use super::*;
use crate::model::unknown;

fn table() -> Table {
    Table {
        known: vec![unknown("known")],
    }
}

fn ids(models: &[ModelInfo]) -> Vec<&str> {
    models.iter().map(|m| m.id.as_str()).collect()
}

/// Begin a listing that fails as `kind` `failures` times, then serves
/// `new`; the number of times it was asked.
fn begin(listed: &Listed, kind: ModelFailureKind, failures: usize) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    listed.begin("p", table(), move || {
        let failed = count.fetch_add(1, Ordering::SeqCst) < failures;
        async move {
            if failed {
                Err(ModelFailure::new(kind, "no"))
            } else {
                Ok(vec![unknown("new")])
            }
        }
    });
    asked
}

#[tokio::test(start_paused = true)]
async fn a_listing_that_fails_is_asked_again_until_it_is_in() {
    let listed = Listed::new(Vec::new());
    let started = Instant::now();
    let asked = begin(&listed, ModelFailureKind::Unavailable, 8);

    // The first failure does not hold who asks: the table's models.
    assert_eq!(ids(&listed.listed().await.unwrap()), ["known"]);
    assert_eq!(started.elapsed(), Duration::ZERO);

    // 1 + 2 + 4 + 8 + 16 + 32 + 60 + 60 s: the waits double up to 60 s.
    tokio::time::sleep(Duration::from_millis(182_500)).await;
    assert_eq!(asked.load(Ordering::SeqCst), 8);
    assert_eq!(ids(&listed.models()), ["known"]);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(ids(&listed.listed().await.unwrap()), ["new"]);

    // In: not asked any more.
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(asked.load(Ordering::SeqCst), 9);
}

#[tokio::test(start_paused = true)]
async fn a_refused_key_is_not_asked_again() {
    let listed = Listed::new(Vec::new());
    let asked = begin(&listed, ModelFailureKind::Unauthorized, 1);
    let refused = listed.listed().await.unwrap_err();
    assert_eq!(refused.field.as_deref(), Some("api_key"));
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_provider_is_not_asked_again() {
    let listed = Listed::new(Vec::new());
    let asked = begin(&listed, ModelFailureKind::Unavailable, 1);
    assert_eq!(ids(&listed.listed().await.unwrap()), ["known"]);
    listed.stop();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

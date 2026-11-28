// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A page of runs (docs/modules/workflow.md, history and alerts): of a
//! workflow or of every one, in one status, after the run read last.

use super::*;
use crate::ports::Listing;
use crate::service::engine::test_engine::{board, docs, engine, input, kept, settled};
use crate::test_support::workflow;

#[tokio::test]
async fn a_list_of_runs_pages_and_keeps_the_workflow_and_statuses_asked() {
    let docs = docs();
    kept(&docs, &workflow()).await;
    let engine = engine(&docs, board(3));
    let runs = engine.runs_port();
    let named = |workflow, before, limit| Listing {
        workflow: Some(workflow),
        before,
        limit,
        ..Listing::default()
    };
    let ids = |listed: &[Kept<Run>]| listed.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert!(
        runs.of(named("too-many-tasks", None, 1))
            .await
            .unwrap()
            .0
            .is_empty()
    );
    let mut started = Vec::new();
    for _ in 0..2 {
        let run = engine
            .start(
                "too-many-tasks",
                &Start::Manual,
                Fired::default(),
                &Input::Map(input(1)),
                None,
            )
            .await
            .unwrap();
        settled(&engine, &run.id, false).await;
        started.push(run.id);
    }
    // A page of one, the newest first, and the page after it.
    let (last, more) = runs.of(named("too-many-tasks", None, 1)).await.unwrap();
    assert_eq!((ids(&last), more), (vec![started[1].clone()], true));
    let (next, more) = runs
        .of(named("too-many-tasks", Some(&started[1]), 1))
        .await
        .unwrap();
    assert_eq!((ids(&next), more), (vec![started[0].clone()], false));
    assert!(
        runs.of(named("another", None, 5))
            .await
            .unwrap()
            .0
            .is_empty()
    );
    assert_eq!(
        runs.of(Listing {
            limit: 5,
            ..Listing::default()
        })
        .await
        .unwrap()
        .0
        .len(),
        2,
        "every workflow's"
    );
    // Only the status asked: both ended as the first did, none runs.
    let (both, _) = engine.runs("", last[0].data.status, "", 0).await.unwrap();
    assert_eq!(both.len(), 2);
    let running = RunStatus::Running.into();
    let (going, _) = engine.runs("too-many-tasks", running, "", 0).await.unwrap();
    assert!(going.is_empty());
    let refused = engine.runs("", 99, "", 0).await.unwrap_err();
    assert_eq!(refused.kind, ModuleErrorKind::InvalidArgument);
    let unknown = engine.runs("", 0, "no-such-run", 0).await.unwrap_err();
    assert_eq!(unknown.kind, ModuleErrorKind::NotFound);
    assert_eq!(runs.ended("too-many-tasks", 5).await.unwrap().len(), 2);
}

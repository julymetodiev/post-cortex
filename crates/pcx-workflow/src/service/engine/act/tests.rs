// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::service::engine::test_engine::{board, docs, engine};
use crate::test_support::{LIST, board_tools, catalog, workflow};

/// A run waits for days (an approval), its calls after that have the whole
/// time of their attempt: they had what was left of the hour the run's scope
/// began with, and once it passed the host's 30 s, which cut a post through
/// the browser (found 2026-12-29).
#[tokio::test]
async fn a_call_long_after_the_run_began_has_its_blocks_whole_timeout() {
    let docs = docs();
    let board = board(1);
    let actor = |timeout: Option<Duration>| {
        let mut workflow = workflow();
        for block in &mut workflow.graph.as_mut().unwrap().blocks {
            block.timeout = timeout.map(|t| t.try_into().unwrap());
        }
        Actor {
            engine: engine(&docs, board.clone()),
            workflow,
            catalog: catalog(),
            scope: Scope::own("workflow", "ws", Duration::ZERO, CancellationToken::new()),
            run: "run-1".into(),
        }
    };
    let (_, list) = board_tools().into_iter().find(|(p, _)| p == LIST).unwrap();
    let act = |attempt| Act {
        at: String::new(),
        block: "list".into(),
        attempt,
        not_before: None,
        work: Work::Tool {
            path: LIST.into(),
            effect: Effect::Read,
            request: DynamicMessage::new(list.request.clone()),
            fixture: DynamicMessage::new(list.response.clone()),
        },
    };
    actor(None).act(None, act(1)).await.unwrap();
    let named = Duration::from_secs(1_800);
    actor(Some(named)).act(None, act(2)).await.unwrap();
    let left = board.left.lock().clone();
    assert!(left[0] > TIMEOUT && left[1] > named, "{left:?}");
}

#[test]
fn a_model_without_an_answer_says_how_it_stopped() {
    assert_eq!(
        unanswered(StopReason::MaxTokens, 8_192),
        "the model gave no answer through its tool: it was cut at the most tokens an answer may take (8192 tokens written)"
    );
    assert_eq!(
        unanswered(StopReason::EndTurn, 40),
        "the model gave no answer through its tool: it ended its turn without calling the tool (40 tokens written)"
    );
}

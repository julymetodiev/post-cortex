// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use super::*;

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

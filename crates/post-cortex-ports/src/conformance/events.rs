// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The bus: one ordered log of events whose positions are never reused,
//! read by name after a follower's cursor, old events dropped, and each
//! follower's cursor per name moving only forward.

use crate::conformance::Case;
use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use post_cortex_core::core::event::NewBusEvent;

use crate::conformance::at;
use crate::storage::{Follow, Stores};

fn event(name: &str, emitted: DateTime<Utc>) -> NewBusEvent {
    NewBusEvent {
        id: Uuid::now_v7(),
        name: name.to_string(),
        module: "board".to_string(),
        workspace_id: Some(Uuid::new_v4()),
        author: Some("ann".to_string()),
        at: emitted,
        payload_type: "pcx.board.v1.TaskMoved".to_string(),
        payload: vec![1, 2, 3],
    }
}

/// What a follower that acknowledged the events named `name` up to `after`
/// reads next, at most `limit` events: a follower of its own for each read.
async fn read_after(
    stores: &Stores,
    name: &str,
    after: u64,
    limit: usize,
) -> crate::error::Result<Follow> {
    let follower = format!("reader-{}", Uuid::new_v4());
    stores
        .cursors
        .advance_cursor(&follower, name, after)
        .await?;
    stores.cursors.follow(&follower, name, limit).await
}

/// Positions follow the appends; a name's events read after a position in
/// order, at most the limit; an event reads back as it was appended.
pub async fn positions_are_ordered_by_name_and_never_reused(stores: &Stores) -> Case {
    assert_eq!(stores.events.oldest_event().await?, None);
    let mut appended = Vec::new();
    for name in [
        "board.task_moved",
        "board.decision_made",
        "board.task_moved",
    ] {
        appended.push(stores.events.append_event(event(name, at(0))).await?);
    }
    let positions: Vec<u64> = appended.iter().map(|e| e.position).collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");
    assert_eq!(stores.events.oldest_event().await?, Some(positions[0]));

    let moved = read_after(stores, "board.task_moved", 0, 10).await?;
    assert_eq!(moved.events, vec![appended[0].clone(), appended[2].clone()]);
    let after = read_after(stores, "board.task_moved", positions[0], 10).await?;
    assert_eq!(after.cursor, positions[0]);
    assert_eq!(after.events, vec![appended[2].clone()]);
    let one = read_after(stores, "board.task_moved", 0, 1).await?;
    assert_eq!(one.events, vec![appended[0].clone()]);
    assert!(
        read_after(stores, "mail.sent", 0, 10)
            .await?
            .events
            .is_empty()
    );
    Ok(())
}

/// Appends at once each get a position of their own.
pub async fn racing_appends_get_distinct_positions(stores: &Stores) -> Case {
    let appends = (0..16).map(|_| stores.events.append_event(event("board.task_moved", at(0))));
    let positions = futures::future::join_all(appends)
        .await
        .into_iter()
        .map(|appended| appended.map(|a| a.position))
        .collect::<Result<BTreeSet<u64>, _>>()?;
    assert_eq!(positions.len(), 16);
    let read = read_after(stores, "board.task_moved", 0, 100).await?;
    assert_eq!(read.events.len(), 16);
    Ok(())
}

/// Events emitted before a time are dropped, each name keeping the newest
/// position dropped, which a follower's read tells; the next append still
/// gets a position after every one ever given.
pub async fn old_events_are_dropped(stores: &Stores) -> Case {
    let dropped = |name: &'static str| async move {
        read_after(stores, name, 0, 1)
            .await
            .map(|read| read.dropped)
    };
    let old = stores
        .events
        .append_event(event("board.task_moved", at(0)))
        .await?;
    let kept = stores
        .events
        .append_event(event("board.task_moved", at(100)))
        .await?;
    assert_eq!(dropped("board.task_moved").await?, 0);
    assert_eq!(stores.events.drop_events_before(at(50)).await?, 1);
    assert_eq!(stores.events.oldest_event().await?, Some(kept.position));
    assert_eq!(dropped("board.task_moved").await?, old.position);
    assert_eq!(dropped("mail.sent").await?, 0);
    assert_eq!(stores.events.drop_events_before(at(200)).await?, 1);
    assert_eq!(stores.events.oldest_event().await?, None);
    assert_eq!(dropped("board.task_moved").await?, kept.position);
    let next = stores
        .events
        .append_event(event("board.task_moved", at(300)))
        .await?;
    assert!(next.position > kept.position && kept.position > old.position);
    Ok(())
}

/// A follower's cursor is per name, starts at 0 and only moves forward.
pub async fn cursors_only_move_forward(stores: &Stores) -> Case {
    let name = "board.task_moved";
    let cursor = |follower: &'static str, name: &'static str| async move {
        stores
            .cursors
            .follow(follower, name, 1)
            .await
            .map(|read| read.cursor)
    };
    assert_eq!(cursor("team", name).await?, 0);
    stores.cursors.advance_cursor("team", name, 5).await?;
    stores.cursors.advance_cursor("team", name, 3).await?;
    assert_eq!(cursor("team", name).await?, 5);
    stores.cursors.advance_cursor("team", name, 9).await?;
    assert_eq!(cursor("team", name).await?, 9);
    assert_eq!(cursor("team", "board.decision_made").await?, 0);
    assert_eq!(cursor("telegram", name).await?, 0);
    Ok(())
}

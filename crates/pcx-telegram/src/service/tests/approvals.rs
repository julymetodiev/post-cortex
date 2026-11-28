// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Approvals as staging found them (owner 2026-11-20): a decline's reason
//! written as a plain message, a decision written before the approvals chat
//! was set, a workflow's approval and its run.

use super::*;

/// Staging 2026-11-20 (run 8cf7aa53): after Decline the owner wrote the
/// reason as a plain message in the group, the chief answered it, and the
/// decision kept waiting. The presser's next message answers the question,
/// a reply or not; another person's goes to the chief as before.
#[tokio::test]
async fn after_decline_the_pressers_next_message_is_the_reason_without_a_reply() {
    let (config, kept, world) = (two_people(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    *world.decision.lock() = Some(waiting(true, 1));
    service.decision_written("ws", "D-1").await.unwrap();
    let decline = world.sent.lock()[0].2[2].callback_data.clone();
    *world.updates.lock() = vec![
        press(42, &decline, 1),
        message(7, -100, "status?", 2),
        message(42, -100, "Write it briefly, following the instructions.", 3),
    ];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.declined.lock().clone(),
        [(
            "julius".to_string(),
            "D-1".to_string(),
            1,
            Some("Write it briefly, following the instructions.".to_string())
        )]
    );
    let asked = world.asked.lock().clone();
    assert_eq!(asked.len(), 1, "only eve's message goes to the chief");
    assert_eq!(asked[0].0, "eve");

    // Answered: julius's next message is a question to the chief again.
    *world.updates.lock() = vec![message(42, -100, "and now?", 4)];
    service.poll(0).await.unwrap();
    assert_eq!(world.asked.lock().len(), 2);
    assert_eq!(world.declined.lock().len(), 1);
}

/// Staging 2026-11-20: a decision written while no approvals chat was set
/// was never sent, and nothing said why. With none, the host is told; at
/// start, every decision that waits is sent.
#[tokio::test]
async fn with_no_approvals_chat_the_host_is_told_and_a_start_sends_what_waits() {
    let mut none = config();
    none.approvals = String::new();
    let (kept, world) = (Kept::default(), World::default());
    *world.decision.lock() = Some(waiting(true, 1));
    let service = Service::new(&none, &kept, &world, &world, &world, &world);
    service.decision_written("ws", "D-1").await.unwrap();
    assert!(world.sent.lock().is_empty());
    assert_eq!(world.reported.lock().clone(), [NO_APPROVALS.to_string()]);

    // The chat set: the module starts again and sends what waits.
    let config = config();
    world.waits.lock().push(("ws".into(), "D-1".into()));
    let kept = Kept::default();
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    let spaces = service.workspaces().await.unwrap();
    service.resend(&spaces).await.unwrap();
    let sent = world.sent.lock().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, -100, "to the approvals chat");
    assert_eq!(world.reported.lock().len(), 1, "nothing more to report");
}

/// A workflow's approval links to its run in the app, under the settings'
/// app address and the workspace's slug.
#[tokio::test]
async fn a_workflows_approval_links_to_its_run() {
    let mut config = config();
    config.app_url = "https://app.pcx.is/acme".into();
    let (kept, world) = (Kept::default(), World::default());
    let mut asked = waiting(true, 1);
    if let Some(d) = asked.decision.decision.as_mut() {
        d.decided_by = "workflow:fern-comment".into();
        d.run = Some("r-9".into());
    }
    *world.decision.lock() = Some(asked);
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    service.decision_written("ws", "D-1").await.unwrap();
    let text = world.sent.lock()[0].1.clone();
    assert_eq!(
        text,
        "Restart svc-music\n\nWorkflow fern-comment, run https://app.pcx.is/acme/post-cortex/workflows?w=fern-comment&run=r-9"
    );
}

/// Ops daemon 2026-11-11: the board wrote a workflow's decision twice as it
/// asked (versions 1 and 2), each was sent, and after a press on one the
/// other still showed its buttons and answered "This prompt is gone".
#[tokio::test]
async fn a_decision_written_again_while_it_waits_keeps_its_one_message() {
    let (config, kept, world) = (config(), Kept::default(), World::default());
    let service = Service::new(&config, &kept, &world, &world, &world, &world);
    // Both writes heard together: the second finds the first's prompt.
    *world.decision.lock() = Some(waiting(true, 1));
    let (first, second) = tokio::join!(
        service.decision_written("ws", "D-1"),
        service.decision_written("ws", "D-1")
    );
    first.unwrap();
    second.unwrap();
    assert_eq!(world.sent.lock().len(), 1);

    // Its next version says the same: nothing is sent or edited, and the
    // one message approves that version.
    *world.decision.lock() = Some(waiting(true, 2));
    service.decision_written("ws", "D-1").await.unwrap();
    assert_eq!(world.sent.lock().len(), 1);
    assert!(world.edited.lock().is_empty());

    // A version that says more: the message is edited, its buttons kept.
    let mut held = waiting(true, 3);
    held.decision.decision.as_mut().unwrap().held_because = Some("no team approves it".into());
    *world.decision.lock() = Some(held);
    service.decision_written("ws", "D-1").await.unwrap();
    assert_eq!(world.sent.lock().len(), 1);
    let edited = world.edited.lock().clone();
    assert_eq!(edited.len(), 1);
    assert_eq!(
        (edited[0].1, edited[0].3),
        (101, 3),
        "the same message, its buttons"
    );
    assert!(
        edited[0].2.contains("no team approves it"),
        "{}",
        edited[0].2
    );

    let approve = world.sent.lock()[0].2[0].callback_data.clone();
    *world.updates.lock() = vec![press(42, &approve, 1)];
    service.poll(0).await.unwrap();
    assert_eq!(
        world.approved.lock().clone(),
        [("julius".to_string(), "D-1".to_string(), 3, None)]
    );
    assert_eq!(world.edited.lock().len(), 2, "settled once");

    // The approval's own write, heard after: nothing more to settle.
    *world.decision.lock() = Some(waiting(false, 4));
    service.decision_written("ws", "D-1").await.unwrap();
    assert_eq!(world.edited.lock().len(), 2);
}

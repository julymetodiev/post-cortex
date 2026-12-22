// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What a source's request does besides an incident: a workflow run, a
//! configuration refused, a heartbeat, a notification with no alerts.

use super::*;

#[tokio::test]
async fn a_source_that_names_a_workflow_runs_it_and_adds_no_task() {
    let mut config = config();
    config.sources[0].kind = SourceKind::Json.into();
    config.sources[0].board.clear();
    config.sources[0].workflow = "triage".into();
    let memory = Memory::default();
    let groups = Groups::default();
    let service = Service::new(&config, &memory, &groups);

    let answer = service
        .receive(request(r#"{"host": "db-1"}"#))
        .await
        .unwrap();

    assert_eq!(answer.handled(), Handled::Run);
    assert_eq!(answer.run, "r-1");
    let runs = memory.runs.lock().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].0, "triage");
    assert_eq!(runs[0].1, "alertmanager");
    assert_eq!(runs[0].2, br#"{"host": "db-1"}"#.to_vec());
    assert!(memory.tasks.lock().is_empty(), "no task");

    let mut wrong = request("{}");
    wrong.token = "nope".into();
    assert!(
        service.receive(wrong).await.is_err(),
        "the token still holds"
    );
}

#[test]
fn a_configuration_the_rules_refuse_names_its_field() {
    let mut bad = config();
    bad.sources[0].board.clear();
    let refused = checked(bad).unwrap_err();
    assert_eq!(refused.kind, ModuleErrorKind::InvalidArgument);
    assert_eq!(refused.field.as_deref(), Some("sources.0.board"));
}

#[tokio::test]
async fn a_heartbeat_is_acknowledged_and_adds_no_task() {
    let (config, memory) = (config(), Memory::default());
    let groups = Groups::default();
    let service = Service::new(&config, &memory, &groups);
    let beat = FIRING.replace("PodCrashLooping", "Watchdog");
    let answer = service.receive(request(&beat)).await.unwrap();
    assert_eq!(answer.handled(), Handled::Heartbeat);
    assert!(memory.tasks.lock().is_empty() && memory.told.lock().is_empty());
    let mut unsent = request(&beat);
    unsent.token = "wrong".into();
    let refused = service.receive(unsent).await.unwrap_err();
    assert_eq!(
        refused.kind,
        ModuleErrorKind::Denied,
        "it proves the token too"
    );
}

#[tokio::test]
async fn a_notification_with_no_alerts_does_nothing() {
    let (config, memory) = (config(), Memory::default());
    let groups = Groups::default();
    let service = Service::new(&config, &memory, &groups);
    let empty = r#"{"version": "4", "groupKey": "probe", "status": "firing", "receiver": "pcx",
        "groupLabels": {}, "commonLabels": {}, "commonAnnotations": {}, "externalURL": "",
        "alerts": []}"#;

    let answer = service.receive(request(empty)).await.unwrap();

    assert_eq!(answer.handled(), Handled::NoAlerts);
    assert!(answer.task.is_empty());
    assert!(!answer.told);
    assert!(memory.tasks.lock().is_empty(), "no task");
    assert!(memory.told.lock().is_empty(), "no channel");
    assert!(memory.comments.lock().is_empty());
    assert!(memory.incidents.lock().is_empty());
}

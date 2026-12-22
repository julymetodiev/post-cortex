// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

use super::*;

/// The task the tests' comments and decisions are on.
const ON: OnTask<'static> = OnTask {
    task: "t",
    board: "b",
};

use pcx_team::Stakes;

fn todo_board() -> Board {
    board(
        " Sprint ",
        vec!["todo".into(), " doing ".into(), "done".into()],
        vec![],
        None,
        "s".into(),
    )
    .unwrap()
}

#[test]
fn a_board_has_a_name_and_its_columns_once_each() {
    let b = todo_board();
    assert_eq!(b.name, "Sprint");
    assert_eq!(b.columns, ["todo", "doing", "done"]);
    assert!(matches!(
        board("x", vec![], vec![], None, "s".into()),
        Err(Broken::Columns(_))
    ));
    assert!(matches!(
        board("x", vec!["a".into(), "a".into()], vec![], None, "s".into()),
        Err(Broken::Columns(_))
    ));
    assert_eq!(
        board(" ", vec!["a".into()], vec![], None, "s".into()),
        Err(Broken::Empty("name"))
    );
}

#[test]
fn a_task_goes_to_a_column_of_its_board() {
    let b = todo_board();
    assert_eq!(column(&b, None).unwrap(), "todo");
    assert_eq!(column(&b, Some("done")).unwrap(), "done");
    assert!(matches!(
        column(&b, Some("later")),
        Err(Broken::UnknownColumn { .. })
    ));
}

#[test]
fn a_risky_decision_holds_its_task_until_approved() {
    let safe = decide(
        ON,
        "use sqlite",
        "small",
        "ana",
        Risk::None,
        Stakes::default(),
        None,
    )
    .unwrap();
    assert!(!safe.pending());
    let risky = decide(
        ON,
        "drop the table",
        "unused",
        "ana",
        Risk::Data,
        Stakes::default(),
        None,
    )
    .unwrap();
    assert!(risky.pending());
    assert_eq!(
        may_move([("d1", &safe), ("d2", &risky)]),
        Err(Broken::Held {
            decision: "d2".into()
        })
    );
    let approved = approve(risky, "julius", noted(" ok ")).unwrap();
    assert_eq!(approved.approved_by.as_deref(), Some("julius"));
    assert_eq!(approved.approval_note.as_deref(), Some("ok"));
    assert_eq!(
        revoke(approved.clone(), Verdict::default())
            .unwrap()
            .approval_note,
        None
    );
    assert_eq!(may_move([("d2", &approved)]), Ok(()));
    assert_eq!(
        approve(approved, "julius", Verdict::default()),
        Err(Broken::NotPending)
    );
    assert_eq!(
        approve(safe, "julius", Verdict::default()),
        Err(Broken::NotPending)
    );
}

fn noted(note: &str) -> Verdict {
    Verdict {
        note: Some(note.into()),
        amended: None,
    }
}

fn amended(text: &str) -> Verdict {
    Verdict {
        note: None,
        amended: Some(text.into()),
    }
}

#[test]
fn only_a_persons_approval_amends_what_was_decided_and_a_revocation_drops_it() {
    let risky = decide(
        ON,
        "post: Great thread!",
        "a draft",
        "workflow:fern",
        Risk::Data,
        Stakes::default(),
        None,
    )
    .unwrap();
    assert_eq!(
        approve(risky.clone(), "julius", amended("  ")),
        Err(Broken::Empty("the amended text"))
    );
    assert_eq!(
        decline(risky.clone(), "julius", amended("other")),
        Err(Broken::AmendedOnlyApproving)
    );
    let approved = approve(risky, "julius", amended(" Thanks, this helped. ")).unwrap();
    assert_eq!(approved.amended.as_deref(), Some("Thanks, this helped."));
    assert_eq!(
        approval_record(&approved).as_deref(),
        Some("Amended to: Thanks, this helped.")
    );
    assert_eq!(
        revoke(approved.clone(), amended("x")),
        Err(Broken::AmendedOnlyApproving)
    );
    let revoked = revoke(approved, Verdict::default()).unwrap();
    assert_eq!(revoked.amended, None);
    assert!(revoked.pending());
}

#[test]
fn only_its_author_withdraws_a_waiting_decision_and_it_holds_nothing_after() {
    let risky = decide(
        ON,
        "deploy",
        "asked",
        "workflow:check",
        Risk::Code,
        Stakes::default(),
        None,
    )
    .unwrap();
    assert_eq!(
        withdraw(risky.clone(), "ana", "its run ended"),
        Err(Broken::NotTheDecider {
            decider: "workflow:check".into()
        })
    );
    assert_eq!(
        withdraw(risky.clone(), "workflow:check", " "),
        Err(Broken::Empty("why"))
    );
    let withdrawn = withdraw(risky, "workflow:check", "its run ended").unwrap();
    assert_eq!(withdrawn.withdrawn.as_deref(), Some("its run ended"));
    assert!(!withdrawn.pending());
    assert_eq!(may_move([("d", &withdrawn)]), Ok(()));
    assert_eq!(
        approve(withdrawn.clone(), "julius", Verdict::default()),
        Err(Broken::NotPending)
    );
    assert_eq!(
        withdraw(withdrawn, "workflow:check", "again"),
        Err(Broken::NotPending)
    );
}

#[test]
fn a_declined_decision_waits_for_no_one_and_holds_nothing() {
    let risky = decide(
        ON,
        "restart it",
        "it loops",
        "eq-medic",
        Risk::Operations,
        Stakes::default(),
        None,
    )
    .unwrap();
    let declined = decline(risky, "julius", noted(" not now ")).unwrap();
    assert_eq!(declined.declined_by.as_deref(), Some("julius"));
    assert_eq!(declined.decline_note.as_deref(), Some("not now"));
    assert!(!declined.pending());
    assert_eq!(may_move([("d", &declined)]), Ok(()));
    assert_eq!(
        approve(declined.clone(), "julius", Verdict::default()),
        Err(Broken::NotPending)
    );
    assert_eq!(
        decline(declined, "ana", Verdict::default()),
        Err(Broken::NotPending)
    );
}

#[test]
fn a_comment_is_titled_by_its_first_line() {
    let said = |text| Said {
        text,
        ..Said::default()
    };
    let c = comment(ON, said("first line\nmore")).unwrap();
    assert_eq!(c.title, "first line");
    assert_eq!(comment(ON, said("  ")), Err(Broken::Empty("text")));
    assert_eq!(
        decide(ON, "x", " ", "ana", Risk::None, Stakes::default(), None),
        Err(Broken::Empty("why"))
    );
}

#[test]
fn a_column_has_a_stage_and_a_board_without_stages_reads_its_last_as_done() {
    let b = todo_board();
    assert_eq!(
        b.stages,
        [Stage::Open as i32, Stage::Open as i32, Stage::Done as i32]
    );
    let before = Board {
        stages: vec![],
        ..todo_board()
    };
    assert_eq!(stage(&before, "doing"), Stage::Open);
    assert_eq!(stage(&before, "done"), Stage::Done);
    assert!(closes(&before, "done") && !closes(&before, "todo"));
    assert_eq!(staged(before).stages, todo_board().stages);

    let staged = board(
        "Ops",
        vec!["todo".into(), "done".into(), "dropped".into()],
        vec![
            Stage::Open.into(),
            Stage::Done.into(),
            Stage::Canceled.into(),
        ],
        None,
        "s".into(),
    )
    .unwrap();
    assert_eq!(stage(&staged, "done"), Stage::Done);
    assert_eq!(stage(&staged, "dropped"), Stage::Canceled);
    assert!(closes(&staged, "dropped"), "canceling closes a task");

    for stages in [
        vec![Stage::Open.into()],
        vec![0, Stage::Done.into()],
        vec![9, 2],
    ] {
        assert!(matches!(
            board("x", vec!["a".into(), "b".into()], stages, None, "s".into()),
            Err(Broken::Columns(_))
        ));
    }
}

#[test]
fn a_task_is_named_by_its_id_or_a_short_id_that_begins_one() {
    let ids = ["273b0c33-d61a", "273b0c99-0000", "ac1cea44-698a"];
    let named = |name| task_id(name, ids.iter().copied());
    assert_eq!(named("ac1cea44-698a"), Ok(Some("ac1cea44-698a".into())));
    assert_eq!(named("ac1cea44"), Ok(Some("ac1cea44-698a".into())));
    // Fewer characters than a short id has, or the start of none.
    assert_eq!(named("ac1cea4"), Ok(None));
    assert_eq!(named("ffffffff"), Ok(None));
    assert_eq!(named("273b0c"), Ok(None), "too short to name one of two");
    assert_eq!(task_id("273b0c3", ["273b0c33-d61a"].into_iter()), Ok(None));
    let both = ["273b0c33-d61a", "273b0c33-ffff"];
    assert_eq!(
        task_id("273b0c33", both.iter().copied()),
        Err(Broken::Ambiguous {
            short: "273b0c33".into(),
            tasks: vec!["273b0c33-d61a".into(), "273b0c33-ffff".into()],
        })
    );
    assert_eq!(full("ffffffff", ids.iter().copied()), Ok("ffffffff".into()));
}

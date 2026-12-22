// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Pages of documents: by kind and key, the most recently changed first,
//! the unkeyed among them, and documents that share one time.

use uuid::Uuid;

use post_cortex_core::core::document::{DocumentCursor, DocumentKey};

use crate::conformance::documents::{draft, key, keyed, kind, put};
use crate::conformance::{Case, CaseError, at};
use crate::storage::{LatestPage, LatestQuery, Stores};

/// Every page of `kind` in `ws` with `keys`, `limit` at a time: the ids in
/// order, and the total each page gave.
pub async fn paged(
    stores: &Stores,
    ws: Uuid,
    kind_name: &str,
    keys: &[DocumentKey],
    limit: usize,
) -> Result<(Vec<Uuid>, Vec<usize>), CaseError> {
    let kind = kind(kind_name)?;
    let (mut ids, mut totals, mut after) = (Vec::new(), Vec::new(), None);
    loop {
        let LatestPage {
            documents,
            total,
            next,
        } = stores
            .documents
            .latest_page(LatestQuery {
                workspace_id: ws,
                kind: &kind,
                keys,
                after,
                limit,
            })
            .await?;
        assert!(documents.len() <= limit);
        ids.extend(documents.iter().map(|d| d.id));
        totals.push(total);
        match next {
            Some(cursor) => after = Some(cursor),
            None => return Ok((ids, totals)),
        }
    }
}

/// `ids` in the order of a page: the latest change first, then by id.
async fn in_page_order(stores: &Stores, ws: Uuid, ids: &[Uuid]) -> Result<Vec<Uuid>, CaseError> {
    let mut latest = Vec::new();
    for id in ids {
        let document = stores.documents.get_document(ws, *id, None).await?;
        latest.push(DocumentCursor::of(
            &document.ok_or(CaseError::Missing("document"))?,
        ));
    }
    latest.sort_by(|a, b| b.at.cmp(&a.at).then(a.id.cmp(&b.id)));
    Ok(latest.into_iter().map(|c| c.id).collect())
}

/// The latest versions of a kind come by page, the most recently changed
/// first, all of them or those with every key named; a change moves a
/// document to the front and takes its keys with it; a delete takes it
/// out.
pub async fn pages_by_kind_and_key_newest_first(stores: &Stores) -> Case {
    let ws = Uuid::new_v4();
    let (every, odd, none) = (key(1, 1), key(2, 9), key(3, 3));
    let tasks: Vec<Uuid> = (0..5).map(|_| Uuid::new_v4()).collect();
    for (i, id) in tasks.iter().enumerate() {
        let keys = if i % 2 == 0 {
            vec![every, odd]
        } else {
            vec![every]
        };
        put(stores, keyed(draft(ws, *id, "task", "t")?, &keys), 0).await?;
    }
    put(
        stores,
        keyed(draft(ws, Uuid::new_v4(), "comment", "c")?, &[every]),
        0,
    )
    .await?;
    let elsewhere = draft(Uuid::new_v4(), Uuid::new_v4(), "task", "x")?;
    put(stores, keyed(elsewhere, &[every]), 0).await?;

    let all = in_page_order(stores, ws, &tasks).await?;
    assert_eq!(
        paged(stores, ws, "task", &[], 2).await?,
        (all.clone(), vec![5; 3])
    );
    assert_eq!(
        paged(stores, ws, "task", &[every], 10).await?,
        (all, vec![5])
    );
    let evens = [tasks[0], tasks[2], tasks[4]];
    let odd_ones = in_page_order(stores, ws, &evens).await?;
    assert_eq!(paged(stores, ws, "task", &[odd], 1).await?.0, odd_ones);
    assert_eq!(
        paged(stores, ws, "task", &[every, odd], 2).await?.0,
        odd_ones
    );
    assert_eq!(
        paged(stores, ws, "task", &[every, none], 2).await?,
        (vec![], vec![0])
    );
    assert_eq!(
        paged(stores, ws, "decision", &[], 2).await?,
        (vec![], vec![0])
    );

    // Task 1 changes and keeps only `odd`: it comes first, and no longer
    // has `every`.
    put(stores, keyed(draft(ws, tasks[1], "task", "t2")?, &[odd]), 1).await?;
    let (with_odd, _) = paged(stores, ws, "task", &[odd], 10).await?;
    assert_eq!(with_odd[0], tasks[1]);
    assert_eq!(with_odd.len(), 4);
    let (with_every, totals) = paged(stores, ws, "task", &[every], 10).await?;
    assert!(!with_every.contains(&tasks[1]));
    assert_eq!(totals, vec![4]);
    assert_eq!(paged(stores, ws, "task", &[], 10).await?.0[0], tasks[1]);

    assert!(stores.documents.delete_document(ws, tasks[2]).await?);
    assert!(
        !paged(stores, ws, "task", &[odd], 10)
            .await?
            .0
            .contains(&tasks[2])
    );
    assert_eq!(paged(stores, ws, "task", &[], 10).await?.1, vec![4]);
    Ok(())
}

/// A latest version restored without keys is unkeyed: listed in its
/// kind's order but found by no key until it is keyed, and keyed only from
/// the version read.
pub async fn unkeyed_documents_are_listed_until_keyed(stores: &Stores) -> Case {
    let (ws, id) = (Uuid::new_v4(), Uuid::new_v4());
    let docs = &stores.documents;
    let keyed_one = put(
        stores,
        keyed(draft(ws, Uuid::new_v4(), "task", "k")?, &[key(1, 1)]),
        0,
    )
    .await?;
    let (version, _) = draft(ws, id, "task", "old")?.into_version(1, at(1));
    docs.restore_document_versions(ws, id, vec![version], false, None)
        .await?;
    let unkeyed: Vec<Uuid> = docs
        .unkeyed_documents(ws)
        .await?
        .iter()
        .map(|d| d.id)
        .collect();
    assert_eq!(unkeyed, vec![id]);
    assert_eq!(
        paged(stores, ws, "task", &[], 10).await?.0,
        vec![keyed_one.id, id]
    );
    // A page with keys holds the unkeyed, for memory to check.
    assert_eq!(
        paged(stores, ws, "task", &[key(9, 9)], 10).await?.0,
        vec![id]
    );
    assert!(
        paged(stores, ws, "comment", &[key(9, 9)], 10)
            .await?
            .0
            .is_empty()
    );

    assert!(!docs.set_document_keys(ws, id, 2, vec![key(1, 1)]).await?);
    assert!(docs.set_document_keys(ws, id, 1, vec![key(1, 1)]).await?);
    assert!(docs.unkeyed_documents(ws).await?.is_empty());
    assert_eq!(
        paged(stores, ws, "task", &[key(1, 1)], 10).await?.0,
        vec![keyed_one.id, id]
    );
    assert!(
        paged(stores, ws, "task", &[key(9, 9)], 10)
            .await?
            .0
            .is_empty()
    );
    assert!(
        !docs
            .set_document_keys(ws, Uuid::new_v4(), 1, vec![])
            .await?
    );
    Ok(())
}

/// Documents that share one time come by id across a cursor; a page with
/// a key holds the unkeyed among them and not another key's; a newer
/// version is read, never the one it replaced; a document changed between
/// two pages leaves the second.
pub async fn pages_of_one_time_hold_only_their_latest_versions(stores: &Stores) -> Case {
    let ws = Uuid::new_v4();
    let docs = &stores.documents;
    let (wanted, other) = (key(1, 1), key(1, 2));
    let mut ids: Vec<Uuid> = (0..7).map(|_| Uuid::new_v4()).collect();
    ids.sort();
    // All at one time, by id: `other` and the unkeyed among `wanted`.
    let keys_of = |i: usize| match i {
        3 => None,
        5 => Some(vec![other]),
        _ => Some(vec![wanted]),
    };
    for (i, id) in ids.iter().enumerate() {
        let (version, _) = draft(ws, *id, "task", "same")?.into_version(1, at(5));
        docs.restore_document_versions(ws, *id, vec![version], false, keys_of(i))
            .await?;
    }
    let with_wanted: Vec<Uuid> = [0, 1, 2, 3, 4, 6].iter().map(|i| ids[*i]).collect();
    assert_eq!(
        paged(stores, ws, "task", &[wanted], 2).await?,
        (with_wanted.clone(), vec![6; 3])
    );
    assert_eq!(
        paged(stores, ws, "task", &[], 3).await?,
        (ids.clone(), vec![7; 3])
    );

    // A newer version of the first, at the same time.
    let (newer, _) = draft(ws, ids[0], "task", "newer")?.into_version(2, at(5));
    docs.restore_document_versions(ws, ids[0], vec![newer.clone()], false, Some(vec![wanted]))
        .await?;
    let task = kind("task")?;
    let query = |after, limit| LatestQuery {
        workspace_id: ws,
        kind: &task,
        keys: std::slice::from_ref(&wanted),
        after,
        limit,
    };
    let page = docs.latest_page(query(None, 10)).await?;
    assert_eq!(
        page.documents.iter().map(|d| d.id).collect::<Vec<_>>(),
        with_wanted
    );
    assert_eq!(page.documents[0], newer);

    // The third changes after the first page: it leads, and the second
    // page goes on without it.
    let first = docs.latest_page(query(None, 2)).await?;
    put(
        stores,
        keyed(draft(ws, ids[2], "task", "moved")?, &[wanted]),
        1,
    )
    .await?;
    let rest = docs.latest_page(query(first.next, 10)).await?;
    assert_eq!(
        rest.documents.iter().map(|d| d.id).collect::<Vec<_>>(),
        [ids[3], ids[4], ids[6]]
    );
    assert_eq!(rest.total, 6);
    let now = docs.latest_page(query(None, 1)).await?;
    assert_eq!(
        now.documents
            .iter()
            .map(|d| (d.id, d.version))
            .collect::<Vec<_>>(),
        [(ids[2], 2)]
    );
    Ok(())
}

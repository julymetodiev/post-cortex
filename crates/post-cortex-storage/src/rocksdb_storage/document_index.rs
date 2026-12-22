// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The order and the keys of the latest versions of documents
//! (docs/memory.md, document keys and pages). Key families (see
//! [`crate::rocksdb_storage::rows`]), `{inv}` the time of the latest
//! version inverted ([`crate::document_order`]) in 19 digits:
//! - `doc_order:{ws}:{kind}:{inv}:{id}` -> empty: the kind's documents,
//!   the most recently changed first.
//! - `doc_key:{ws}:{kind}:{key}:{inv}:{id}` -> empty: those with a key.
//! - `doc_keys:{ws}:{id}` -> the latest's keys, marked JSON, to take them
//!   out when it changes.
//! - `doc_unkeyed:{ws}:{kind}:{inv}:{id}` -> empty: the latest has no keys;
//!   a page with keys holds them too, for memory to check.

use std::str::FromStr;

use rocksdb::{DB, Direction, IteratorMode, WriteBatch};
use uuid::Uuid;

use post_cortex_core::core::document::{Document, DocumentKey, DocumentKind};
use post_cortex_ports::error::corrupt;

use crate::document_order::{Window, inverted};
use crate::port_error::Result;
use crate::rocksdb_storage::core::{prefix_read_opts, scan_prefix};
use crate::rocksdb_storage::rows::{DOCUMENT_KEYS_V1, decode_json_marked, json_marked};
use post_cortex_ports::storage::LatestQuery;

pub fn order_prefix(ws: Uuid, kind: &DocumentKind) -> String {
    format!("doc_order:{ws}:{kind}:")
}

fn key_prefix(ws: Uuid, kind: &DocumentKind, key: &DocumentKey) -> String {
    format!("doc_key:{ws}:{kind}:{key}:")
}

fn keys_key(ws: Uuid, id: Uuid) -> String {
    format!("doc_keys:{ws}:{id}")
}

pub fn unkeyed_prefix(ws: Uuid) -> String {
    format!("doc_unkeyed:{ws}:")
}

fn unkeyed_kind_prefix(ws: Uuid, kind: &DocumentKind) -> String {
    format!("doc_unkeyed:{ws}:{kind}:")
}

/// The prefixes of every key family of `ws` here.
pub fn prefixes(ws: Uuid) -> [String; 4] {
    [
        format!("doc_order:{ws}:"),
        format!("doc_key:{ws}:"),
        format!("doc_keys:{ws}:"),
        unkeyed_prefix(ws),
    ]
}

fn place_of(document: &Document) -> Result<String> {
    let inv = inverted(document.updated_at, &document.id.to_string())?;
    Ok(format!("{inv:019}:{}", document.id))
}

/// The place at the end of `key` after `prefix`: its inverted time and id.
fn place_after(prefix: &str, key: &[u8]) -> Result<(i64, Uuid)> {
    let text = String::from_utf8_lossy(key);
    let place = text
        .strip_prefix(prefix)
        .and_then(|rest| rest.split_once(':'))
        .and_then(|(inv, id)| Some((inv.parse().ok()?, Uuid::parse_str(id).ok()?)));
    place.ok_or_else(|| corrupt("document order", text.as_ref(), "no time and id").into())
}

fn stored_keys(db: &DB, ws: Uuid, id: Uuid) -> Result<Vec<DocumentKey>> {
    let key = keys_key(ws, id);
    let Some(row) = db.get(key.as_bytes())? else {
        return Ok(Vec::new());
    };
    let texts: Vec<String> = decode_json_marked("document keys", &key, DOCUMENT_KEYS_V1, &row)?;
    texts
        .iter()
        .map(|text| {
            DocumentKey::from_str(text).map_err(|e| corrupt("document keys", &key, e).into())
        })
        .collect()
}

/// Take `latest`, the latest version, out of its order and its keys.
pub fn unindex(db: &DB, batch: &mut WriteBatch, latest: &Document) -> Result<()> {
    let (ws, id, kind) = (latest.workspace_id, latest.id, &latest.kind);
    let place = place_of(latest)?;
    batch.delete(format!("{}{place}", order_prefix(ws, kind)).as_bytes());
    for key in stored_keys(db, ws, id)? {
        batch.delete(format!("{}{place}", key_prefix(ws, kind, &key)).as_bytes());
    }
    batch.delete(keys_key(ws, id).as_bytes());
    batch.delete(format!("{}{place}", unkeyed_kind_prefix(ws, kind)).as_bytes());
    Ok(())
}

/// Put `latest`, the latest version, in its order, with `keys` (none:
/// unkeyed).
pub fn index(
    batch: &mut WriteBatch,
    latest: &Document,
    keys: Option<&[DocumentKey]>,
) -> Result<()> {
    let (ws, id, kind) = (latest.workspace_id, latest.id, &latest.kind);
    let place = place_of(latest)?;
    batch.put(format!("{}{place}", order_prefix(ws, kind)).as_bytes(), []);
    match keys {
        Some(keys) => {
            for key in keys {
                batch.put(
                    format!("{}{place}", key_prefix(ws, kind, key)).as_bytes(),
                    [],
                );
            }
            let texts: Vec<String> = keys.iter().map(ToString::to_string).collect();
            batch.put(
                keys_key(ws, id).as_bytes(),
                json_marked(DOCUMENT_KEYS_V1, &texts)?,
            );
        }
        None => batch.put(
            format!("{}{place}", unkeyed_kind_prefix(ws, kind)).as_bytes(),
            [],
        ),
    }
    Ok(())
}

/// The ids under `prefix` (one per key), in key order.
pub fn ids_under(db: &DB, prefix: &str) -> Result<Vec<Uuid>> {
    let mut ids = Vec::new();
    for item in scan_prefix(db, prefix.as_bytes()) {
        let (key, _) = item?;
        let text = String::from_utf8_lossy(&key);
        let id = text
            .rsplit(':')
            .next()
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(|| corrupt("document index", text.as_ref(), "no document id"))?;
        ids.push(id);
    }
    Ok(ids)
}

/// The page `query` asks: the ids of at most its limit of the places it
/// matches after its cursor, in order, whether more follow, and how many
/// match in all; with keys the kind's unkeyed ones too, for memory to check.
pub fn matching(db: &DB, query: &LatestQuery<'_>) -> Result<Window<Uuid>> {
    let start = match query.after.as_ref() {
        Some(c) => Some(format!(
            "{:019}:{}",
            inverted(c.at, &c.id.to_string())?,
            c.id
        )),
        None => None,
    };
    // The places of each source after the cursor, at most one more than
    // the page; with keys the kind's unkeyed ones too, for memory to check.
    let (keyed_prefix, rest) = first_key(query);
    let mut found = after(db, query, &keyed_prefix, rest, start.as_deref())?;
    let mut total = count(db, query, &keyed_prefix, rest)?;
    if !query.keys.is_empty() {
        let unkeyed = unkeyed_kind_prefix(query.workspace_id, query.kind);
        found.extend(after(db, query, &unkeyed, &[], start.as_deref())?);
        found.sort_unstable();
        total += count(db, query, &unkeyed, &[])?;
    }
    let more = found.len() > query.limit;
    found.truncate(query.limit);
    Ok(Window {
        page: found.into_iter().map(|(_, id)| id).collect(),
        total,
        more,
    })
}

/// The prefix of `query`'s first key (or of its kind's order, without
/// keys) and its other keys.
fn first_key<'q>(query: &'q LatestQuery<'_>) -> (String, &'q [DocumentKey]) {
    let (ws, kind) = (query.workspace_id, query.kind);
    match query.keys.split_first() {
        Some((first, rest)) => (key_prefix(ws, kind, first), rest),
        None => (order_prefix(ws, kind), &[][..]),
    }
}

/// Whether the document at `place` has every one of `rest`.
fn has_all(db: &DB, query: &LatestQuery<'_>, rest: &[DocumentKey], place: &str) -> Result<bool> {
    for other in rest {
        let other_key = format!(
            "{}{place}",
            key_prefix(query.workspace_id, query.kind, other)
        );
        if db.get_pinned(other_key.as_bytes())?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// At most one more than `query`'s limit of the places under `prefix` with
/// every one of `rest`, after `start` (none: from the first), in order: read
/// from the cursor on, not from the first (owner 2026-12-21: every page read
/// every place before it).
fn after(
    db: &DB,
    query: &LatestQuery<'_>,
    prefix: &str,
    rest: &[DocumentKey],
    start: Option<&str>,
) -> Result<Vec<((i64, Uuid), Uuid)>> {
    let seek = [prefix, start.unwrap_or_default()].concat();
    let mut found = Vec::new();
    for item in db.iterator_opt(
        IteratorMode::From(seek.as_bytes(), Direction::Forward),
        prefix_read_opts(prefix.as_bytes()),
    ) {
        if found.len() > query.limit {
            break;
        }
        let (key, _) = item?;
        if start.is_some() && *key == *seek.as_bytes() {
            continue;
        }
        let (inv, id) = place_after(prefix, &key)?;
        if has_all(db, query, rest, &format!("{inv:019}:{id}"))? {
            found.push(((inv, id), id));
        }
    }
    Ok(found)
}

/// How many places under `prefix` have every one of `rest`: the keys
/// counted, a place read only to check another key.
fn count(db: &DB, query: &LatestQuery<'_>, prefix: &str, rest: &[DocumentKey]) -> Result<usize> {
    let mut counted = 0;
    for item in scan_prefix(db, prefix.as_bytes()) {
        let (key, _) = item?;
        if rest.is_empty() {
            counted += 1;
            continue;
        }
        let (inv, id) = place_after(prefix, &key)?;
        if has_all(db, query, rest, &format!("{inv:019}:{id}"))? {
            counted += 1;
        }
    }
    Ok(counted)
}

/// Data version 4: every document already stored gets its place in its
/// kind's order and is unkeyed; the `doc_kind` rows it replaces go. Each
/// latest version is read through `latest`.
pub fn order_existing(
    db: &DB,
    latest: impl Fn(&DB, Uuid, Uuid) -> Result<Option<Document>>,
) -> Result<usize> {
    let mut placed = 0;
    let mut batch = WriteBatch::default();
    for item in scan_prefix(db, b"doc_kind:") {
        let (key, _) = item?;
        let text = String::from_utf8_lossy(&key).into_owned();
        let (Some(ws), Some(id)) = (
            text.split(':')
                .nth(1)
                .and_then(|ws| Uuid::parse_str(ws).ok()),
            text.rsplit(':')
                .next()
                .and_then(|id| Uuid::parse_str(id).ok()),
        ) else {
            return Err(corrupt("document kind row", &text, "no workspace and id").into());
        };
        batch.delete(&key);
        if let Some(document) = latest(db, ws, id)? {
            index(&mut batch, &document, None)?;
            placed += 1;
        }
        if batch.len() >= 1024 {
            db.write(std::mem::take(&mut batch))?;
        }
    }
    db.write(batch)?;
    Ok(placed)
}

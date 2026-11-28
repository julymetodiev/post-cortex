// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Previewing an import: what conflicts with what storage holds, and how
//! each conflict would be resolved (`post_cortex_core::archive::ImportPreview`).
//! The preview is the import's first pass over the archive: it reads every
//! part, so a broken or unreadable archive is refused before anything is
//! written.

use crate::capabilities::transfer::TransferError;
use crate::capabilities::transfer::merge::{
    ALL_VERSIONS, DocumentRuns, card_covered, merge_card, merge_document,
};
use crate::capabilities::transfer::model::{ArchivedVectors, mismatch};
use crate::capabilities::transfer::parts::PartReader;
use post_cortex_core::archive::{
    ArchivePart, CardHead, CardHeads, ConflictKind, ConflictResolution, ExportScope,
    ImportConflict, ImportOptions, ImportPreview, card_histories,
};
use post_cortex_core::core::card::CardScope;
use post_cortex_ports::ArchiveCodec;
use post_cortex_ports::storage::Stores;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// What the preview pass learns: the preview, what the archive says about
/// its vectors (an import refuses another model's), what an import covers
/// and what the archive's export covered.
#[derive(Debug)]
pub struct Scan {
    /// What importing would do.
    pub preview: ImportPreview,
    /// The archive's vectors.
    pub vectors: ArchivedVectors,
    /// The sessions an import covers (after the filters), in archive order.
    pub sessions: Vec<Uuid>,
    /// The workspaces an import covers (after the filters).
    pub workspaces: HashSet<Uuid>,
    /// The scope of the archive's export (its header's).
    pub scope: ExportScope,
}

/// Read the archive `parts` (the preview pass) and compare them with what
/// `stores` hold: what importing with `options` would do, its conflicts and
/// whether its vectors fit (`options.embedding_model`). Writes nothing.
///
/// # Errors
/// The archive's format version is not supported, the bytes are not an
/// archive, or storage failed.
pub async fn scan(
    stores: &Stores,
    codec: &dyn ArchiveCodec,
    mut parts: PartReader,
    options: &ImportOptions,
) -> Result<Scan, TransferError> {
    let target_sessions: HashSet<Uuid> =
        stores.sessions.list_sessions().await?.into_iter().collect();
    let target_workspaces: HashSet<Uuid> = stores
        .workspaces
        .list_workspaces()
        .await?
        .into_iter()
        .map(|w| w.id)
        .collect();
    let resolution = ConflictResolution::of(options);
    let mut scan = Scan {
        preview: ImportPreview::default(),
        vectors: ArchivedVectors::default(),
        sessions: Vec::new(),
        workspaces: HashSet::new(),
        scope: ExportScope::All,
    };
    let mut names: HashMap<Uuid, String> = HashMap::new();
    let mut cards = Vec::new();
    let mut documents = DocumentRuns::default();
    while let Some(part) = parts.next().await {
        let preview = &mut scan.preview;
        match part {
            ArchivePart::Header(header) => {
                codec
                    .check_version(&header.format_version)
                    .map_err(TransferError::Archive)?;
                preview.format_version = header.format_version;
                scan.vectors.model = header.metadata.embedding_model;
                scan.scope = ExportScope::of(&header.metadata.export_type);
            }
            ArchivePart::Session(exported) => {
                let id = exported.session.session.id();
                if options
                    .session_filter
                    .as_ref()
                    .is_some_and(|filter| !filter.contains(&id))
                {
                    continue;
                }
                scan.sessions.push(id);
                preview.sessions += 1;
                preview.updates += exported.record_count();
                preview.messages += exported.messages.len();
                let exists = target_sessions.contains(&id);
                let known: Option<HashSet<String>> = if exists && !exported.messages.is_empty() {
                    Some(
                        stores
                            .messages
                            .load_messages(id, 0..u64::MAX)
                            .await?
                            .into_iter()
                            .map(|m| m.turn_id)
                            .collect(),
                    )
                } else {
                    None
                };
                let mut seen = HashSet::new();
                preview.messages_new += exported
                    .messages
                    .iter()
                    .filter(|m| {
                        known.as_ref().is_none_or(|k| !k.contains(&m.turn_id))
                            && seen.insert(m.turn_id.as_str())
                    })
                    .count();
                if exists {
                    preview.conflicts.push(ImportConflict {
                        kind: ConflictKind::Session,
                        id,
                        name: exported
                            .session
                            .session
                            .metadata()
                            .name
                            .clone()
                            .unwrap_or_default(),
                        resolution,
                        card: None,
                    });
                }
            }
            ArchivePart::Workspace(workspace) => {
                if options
                    .workspace_filter
                    .as_ref()
                    .is_some_and(|filter| !filter.contains(&workspace.id))
                {
                    continue;
                }
                preview.workspaces += 1;
                scan.workspaces.insert(workspace.id);
                if target_workspaces.contains(&workspace.id) {
                    preview.conflicts.push(ImportConflict {
                        kind: ConflictKind::Workspace,
                        id: workspace.id,
                        name: workspace.name.clone(),
                        resolution,
                        card: None,
                    });
                }
                names.insert(workspace.id, workspace.name);
            }
            ArchivePart::Checkpoint(_) => preview.checkpoints += 1,
            ArchivePart::Embedding(embedding) => {
                preview.embeddings += 1;
                scan.vectors.add(&embedding);
            }
            ArchivePart::Card(card) => cards.push(*card),
            ArchivePart::Document(version) => {
                if let Some(document) = documents.push(*version) {
                    document_conflict(stores, &mut scan, document, options).await?;
                }
            }
        }
    }
    parts.finish().await?;
    if let Some(document) = documents.finish() {
        document_conflict(stores, &mut scan, document, options).await?;
    }
    for (scope, archived) in card_histories(cards) {
        if !card_covered(scope, options, &scan.workspaces) {
            continue;
        }
        scan.preview.cards += 1;
        let mut ours = stores.cards.card_history(scope, ALL_VERSIONS).await?;
        ours.reverse();
        if let (_, Some(resolution)) = merge_card(&archived, &ours, options) {
            let (id, name) = match scope {
                CardScope::User => (Uuid::nil(), "user".to_string()),
                CardScope::Person(id) => (id, scope.key()),
                CardScope::Workspace(id) => (id, names.get(&id).cloned().unwrap_or_default()),
            };
            let heads = match (ours.last(), archived.last()) {
                (Some(target), Some(archive)) => Some(CardHeads {
                    target: CardHead::of(target),
                    archive: CardHead::of(archive),
                }),
                _ => None,
            };
            scan.preview.conflicts.push(ImportConflict {
                kind: ConflictKind::Card,
                id,
                name,
                resolution,
                card: heads,
            });
        }
    }
    scan.preview.warnings = mismatch(&scan.vectors, options.embedding_model.as_ref())
        .into_iter()
        .collect();
    Ok(scan)
}

/// Count one archived document (its versions, oldest first) if its
/// workspace is imported, and note its conflict with the target's history.
async fn document_conflict(
    stores: &Stores,
    scan: &mut Scan,
    archived: Vec<post_cortex_core::core::document::Document>,
    options: &ImportOptions,
) -> Result<(), TransferError> {
    let Some(latest) = archived.last() else {
        return Ok(());
    };
    if !scan.workspaces.contains(&latest.workspace_id) {
        return Ok(());
    }
    scan.preview.documents += 1;
    let mut ours = stores
        .documents
        .document_history(latest.workspace_id, latest.id, ALL_VERSIONS)
        .await?;
    ours.reverse();
    if let (_, Some(resolution)) = merge_document(&archived, &ours, options) {
        scan.preview.conflicts.push(ImportConflict {
            kind: ConflictKind::Document,
            id: latest.id,
            name: latest.title.clone(),
            resolution,
            card: None,
        });
    }
    Ok(())
}

// Copyright (c) 2025, 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! What importing an archive would do (the preview pass of the Transfer
//! capability): its counts, what conflicts with what storage holds, and how
//! each conflict is resolved. Plain data, kept with a staged import and a
//! done import job (docs/memory.md, transfer jobs).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::archive::ImportOptions;
use crate::core::card::Card;

/// What an import does with a session, workspace or card the target
/// already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolution {
    /// Not imported; reported as an error (neither skip nor overwrite set).
    Error,
    /// Left as it is (`skip_existing`).
    Skip,
    /// Replaced by the archive's copy (`overwrite`); for a card, the
    /// archive's history replaces the target's.
    Overwrite,
    /// A card whose history diverged: the target's latest version stays
    /// (the default; also when the archive's was written later but
    /// `cards_newer` was not asked for).
    Keep,
    /// A card whose history diverged: the archive's latest version was
    /// written later and `cards_newer` was asked for, so it is added as the
    /// target's next version.
    Update,
}

impl ConflictResolution {
    /// What `options` do with a session or workspace the target has.
    pub fn of(options: &ImportOptions) -> Self {
        if options.skip_existing {
            Self::Skip
        } else if options.overwrite {
            Self::Overwrite
        } else {
            Self::Error
        }
    }

    /// `error`, `skip`, `overwrite`, `keep` or `update`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Skip => "skip",
            Self::Overwrite => "overwrite",
            Self::Keep => "keep",
            Self::Update => "update",
        }
    }
}

/// What an import conflict is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// A session the target has.
    Session,
    /// A workspace the target has.
    Workspace,
    /// A card whose history diverged.
    Card,
    /// A document whose history diverged.
    Document,
}

impl ConflictKind {
    /// `session`, `workspace`, `card` or `document`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Workspace => "workspace",
            Self::Card => "card",
            Self::Document => "document",
        }
    }
}

/// A session or workspace of an archive that the target already has, or a
/// card or document whose history diverged from the target's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportConflict {
    /// What it is.
    pub kind: ConflictKind,
    /// Its id (a card's workspace; the nil id for the user card).
    pub id: Uuid,
    /// Its name in the archive (`user` for the user card, the workspace's
    /// name for its card).
    pub name: String,
    /// What the import does with it.
    pub resolution: ConflictResolution,
    /// For a card: the latest version on each side, so a person can choose.
    pub card: Option<CardHeads>,
}

/// The latest version of a diverged card on each side of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardHeads {
    /// The target's (what is here).
    pub target: CardHead,
    /// The archive's.
    pub archive: CardHead,
}

/// One side's latest version of a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardHead {
    /// Its version number in its own history.
    pub version: u64,
    /// When it was written.
    pub updated_at: DateTime<Utc>,
    /// Its first non-empty line.
    pub first_line: String,
}

impl CardHead {
    /// The head of `card`.
    pub fn of(card: &Card) -> Self {
        Self {
            version: card.version,
            updated_at: card.updated_at,
            first_line: card
                .text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or_default()
                .to_string(),
        }
    }

    /// `v2, 2026-10-20 14:42 UTC: "first line"`.
    pub fn describe(&self) -> String {
        format!(
            "v{}, {}: {:?}",
            self.version,
            self.updated_at.format("%Y-%m-%d %H:%M UTC"),
            self.first_line
        )
    }
}

impl ImportConflict {
    /// One line for a person: what it is, what the import does and, for a
    /// card, both latest versions.
    pub fn describe(&self) -> String {
        let what = match (self.kind, self.id.is_nil()) {
            (ConflictKind::Card, true) => "user card".to_string(),
            (ConflictKind::Card, false) => {
                format!("card of workspace {:?} ({})", self.name, self.id)
            }
            (kind, _) => format!("{} {:?} ({})", kind.as_str(), self.name, self.id),
        };
        match &self.card {
            Some(heads) => format!(
                "{what}: {}; here {}; archive {}",
                self.resolution.as_str(),
                heads.target.describe(),
                heads.archive.describe()
            ),
            None => format!("{what}: {}", self.resolution.as_str()),
        }
    }
}

/// What importing an archive would do, without writing anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    /// Format version of the archive.
    pub format_version: String,
    /// Sessions the import covers (after the filters).
    pub sessions: usize,
    /// Workspaces the import covers (after the filters).
    pub workspaces: usize,
    /// Records (context updates) of those sessions.
    pub updates: usize,
    /// Checkpoints in the archive.
    pub checkpoints: usize,
    /// Embeddings in the archive (written by backends that store them).
    pub embeddings: usize,
    /// Captured messages of those sessions.
    pub messages: usize,
    /// Of those, messages whose turn the target does not store yet.
    pub messages_new: usize,
    /// Cards (one per scope) the import covers.
    pub cards: usize,
    /// Documents the import covers.
    pub documents: usize,
    /// Sessions and workspaces the target already has, and cards and
    /// documents whose history diverged from the target's.
    pub conflicts: Vec<ImportConflict>,
    /// What an import would refuse (an archive embedded with another
    /// model than the target's).
    pub warnings: Vec<String>,
}

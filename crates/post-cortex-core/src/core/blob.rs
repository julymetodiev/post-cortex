// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Blobs (docs/memory.md, Blobs; W24): the bytes of a file a document
//! names, kept by their SHA-256 in a workspace. Any file of at most
//! [`MAX_BLOB_BYTES`] (owner 2026-12-13: a board's attachments; it was
//! images only), its media type known by its first bytes, else by its
//! name's extension, else `application/octet-stream`; a module's messages
//! (`application/x-protobuf`, as their putter declares them: a workflow
//! step's large output), at most [`MAX_BLOB_BYTES`]; and a dynamic module's
//! bundle (`application/x-tar`, as its putter declares it), at most
//! [`MAX_BUNDLE_BYTES`]. An agent reads a blob in parts ([`part`]).

use std::borrow::Cow;
use std::fmt;

use chrono::{DateTime, Utc};

/// Largest blob, in bytes.
pub const MAX_BLOB_BYTES: usize = 50 * 1024 * 1024;

/// Most bytes of a request that carries a whole blob in one message (an
/// MCP `attachment_put`, an `AttachBlob`): [`MAX_BLOB_BYTES`] in base64, as
/// MCP's JSON carries it, and 1 MiB for the rest of the message; every
/// layer that reads such a request whole reads up to this.
pub const MAX_ATTACH_REQUEST_BYTES: usize = MAX_BLOB_BYTES.div_ceil(3) * 4 + 1024 * 1024;

/// Largest dynamic module's bundle, in bytes (docs/modules/dynamic.md).
pub const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;

/// Largest image an agent is shown whole, as an image; a larger one is
/// read in parts as any other file.
const MAX_SHOWN_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// Characters of a text part when the reader names no limit.
const DEFAULT_TEXT_PART: usize = 20_000;

/// Most characters of a text part.
const MAX_TEXT_PART: usize = 100_000;

/// Bytes of a binary part when the reader names no limit.
const DEFAULT_BYTES_PART: usize = 48 * 1024;

/// Most bytes of a binary part.
const MAX_BYTES_PART: usize = 256 * 1024;

/// A blob's id: its SHA-256 in lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlobId(String);

impl BlobId {
    /// The id of `digest`, a SHA-256.
    #[must_use]
    pub fn of_digest(digest: &[u8; 32]) -> Self {
        Self(hex::encode(digest))
    }

    /// The hex of the id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BlobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a blob's id, bytes or part are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BlobRefused {
    /// The id is not 64 lowercase hex digits.
    #[error("{0} is not a SHA-256 in lowercase hex")]
    Id(String),
    /// No bytes.
    #[error("the blob is empty")]
    Empty,
    /// Over the limit.
    #[error("the blob is {size} bytes, the limit is {limit}")]
    TooLarge {
        /// Its size.
        size: usize,
        /// The limit of its media type.
        limit: usize,
    },
    /// A media type that is not `type/subtype`, or one a putter may not
    /// declare.
    #[error("{0} is not a media type of a blob")]
    MediaType(String),
    /// An attachment without its file's name.
    #[error("an attachment needs the file's name, with its extension")]
    Unnamed,
    /// A part that starts past the end.
    #[error("the part starts at {offset}, past the end ({total})")]
    Offset {
        /// Where it was asked to start.
        offset: usize,
        /// The whole length, in the part's unit.
        total: usize,
    },
}

impl std::str::FromStr for BlobId {
    type Err = BlobRefused;

    fn from_str(hex: &str) -> Result<Self, Self::Err> {
        if hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(Self(hex.to_string()))
        } else {
            Err(BlobRefused::Id(hex.to_string()))
        }
    }
}

/// A blob's media type, `type/subtype` in lowercase.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MediaType(Cow<'static, str>);

impl MediaType {
    /// `image/png`.
    pub const PNG: Self = Self(Cow::Borrowed("image/png"));
    /// `image/jpeg`.
    pub const JPEG: Self = Self(Cow::Borrowed("image/jpeg"));
    /// `image/webp`.
    pub const WEBP: Self = Self(Cow::Borrowed("image/webp"));
    /// `image/gif`.
    pub const GIF: Self = Self(Cow::Borrowed("image/gif"));
    /// `application/x-protobuf`: a module's message.
    pub const PROTOBUF: Self = Self(Cow::Borrowed("application/x-protobuf"));
    /// `application/x-tar`: a dynamic module's bundle.
    pub const TAR: Self = Self(Cow::Borrowed("application/x-tar"));

    /// `application/octet-stream`: a file whose type is not known (the
    /// standard's name, as the `mime` crate holds it).
    #[must_use]
    pub fn octet_stream() -> Self {
        Self(Cow::Owned(
            mime_guess::mime::APPLICATION_OCTET_STREAM
                .essence_str()
                .to_string(),
        ))
    }

    /// Its name, as HTTP and the wire carry it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// An image the app shows and an agent sees: PNG, JPEG, WebP or GIF.
    /// Every other type (an SVG among them) is downloaded, never shown.
    #[must_use]
    pub fn is_image(&self) -> bool {
        [Self::PNG, Self::JPEG, Self::WEBP, Self::GIF].contains(self)
    }
}

impl fmt::Display for MediaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `part` is a name of a media type's part (RFC 6838's restricted
/// name).
fn token(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 127
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
}

impl std::str::FromStr for MediaType {
    type Err = BlobRefused;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let lower = name.trim().to_ascii_lowercase();
        match lower.split_once('/') {
            Some((kind, sub)) if token(kind) && token(sub) => Ok(Self(Cow::Owned(lower))),
            _ => Err(BlobRefused::MediaType(name.to_string())),
        }
    }
}

/// What `bytes`, named `name`, are, as their putter declares them
/// (`declared`): empty, a file known by its first bytes, else by its
/// name's extension; `application/x-protobuf`, a module's message;
/// `application/x-tar`, a dynamic module's bundle (no pixels).
///
/// # Errors
/// No bytes, over the limit of its type, or a declared media type that is
/// neither.
pub fn blob(bytes: &[u8], declared: &str, name: &str) -> Result<BlobKind, BlobRefused> {
    if declared.is_empty() {
        return file(bytes, name);
    }
    let declared: MediaType = declared.parse()?;
    if declared == MediaType::PROTOBUF {
        declared_blob(bytes, declared, MAX_BLOB_BYTES)
    } else if declared == MediaType::TAR {
        declared_blob(bytes, declared, MAX_BUNDLE_BYTES)
    } else {
        Err(BlobRefused::MediaType(declared.to_string()))
    }
}

/// `bytes` within `limit`.
fn sized(bytes: &[u8], limit: usize) -> Result<(), BlobRefused> {
    if bytes.is_empty() {
        return Err(BlobRefused::Empty);
    }
    if bytes.len() > limit {
        return Err(BlobRefused::TooLarge {
            size: bytes.len(),
            limit,
        });
    }
    Ok(())
}

/// `bytes` as what their putter declared, within `limit` (no pixels).
fn declared_blob(
    bytes: &[u8],
    media_type: MediaType,
    limit: usize,
) -> Result<BlobKind, BlobRefused> {
    sized(bytes, limit)?;
    Ok(BlobKind {
        media_type,
        width: 0,
        height: 0,
    })
}

/// What a blob is: its media type and, for an image, its size in pixels
/// (0 for any other file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobKind {
    /// Its media type.
    pub media_type: MediaType,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// The pixels of an image's header; none when it does not read.
fn pixels(bytes: &[u8]) -> Option<(u32, u32)> {
    let size = imagesize::blob_size(bytes).ok()?;
    Some((
        u32::try_from(size.width).ok()?,
        u32::try_from(size.height).ok()?,
    ))
}

/// What `bytes`, a file named `name`, are: an image (PNG, JPEG, WebP, GIF)
/// with its pixels, known by its first bytes; any other type known by its
/// signature, else by the extension of `name`, else
/// `application/octet-stream`.
///
/// # Errors
/// No bytes, or over [`MAX_BLOB_BYTES`].
fn file(bytes: &[u8], name: &str) -> Result<BlobKind, BlobRefused> {
    sized(bytes, MAX_BLOB_BYTES)?;
    let image = match imagesize::image_type(bytes) {
        Ok(imagesize::ImageType::Png) => Some(MediaType::PNG),
        Ok(imagesize::ImageType::Jpeg) => Some(MediaType::JPEG),
        Ok(imagesize::ImageType::Webp) => Some(MediaType::WEBP),
        Ok(imagesize::ImageType::Gif) => Some(MediaType::GIF),
        _ => None,
    };
    if let Some(media_type) = image {
        // An image whose header does not read keeps its type, without
        // pixels: it is still what its signature says.
        let (width, height) = pixels(bytes).unwrap_or((0, 0));
        return Ok(BlobKind {
            media_type,
            width,
            height,
        });
    }
    let signed = infer::get(bytes).and_then(|kind| kind.mime_type().parse().ok());
    let named = || {
        mime_guess::from_path(name)
            .first_raw()
            .and_then(|raw| raw.parse().ok())
    };
    Ok(BlobKind {
        media_type: signed
            .or_else(named)
            .unwrap_or_else(MediaType::octet_stream),
        width: 0,
        height: 0,
    })
}

/// A blob as a store keeps it: what it is, its size and when it was put.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobInfo {
    /// Its id.
    pub id: BlobId,
    /// Its size in bytes.
    pub size: u64,
    /// What it is.
    pub kind: BlobKind,
    /// When it was first put.
    pub put_at: DateTime<Utc>,
}

/// A part of a blob, as an agent reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlobPart {
    /// The blob is an image of at most 5 MB: shown whole.
    Image,
    /// Text (its bytes are UTF-8): `text`, from character `offset`.
    Text {
        /// The characters of the part.
        text: String,
        /// Its first character's place.
        offset: usize,
        /// Where the next part starts; none: this is the last.
        next: Option<usize>,
        /// The characters of the whole text.
        total: usize,
    },
    /// Any other file: its bytes from `offset`.
    Bytes {
        /// The bytes of the part.
        bytes: Vec<u8>,
        /// Its first byte's place.
        offset: usize,
        /// Where the next part starts; none: this is the last.
        next: Option<usize>,
        /// The bytes of the whole blob.
        total: usize,
    },
}

/// The part of the blob of `kind` and `bytes` from `offset`, of at most
/// `limit` (characters of a text, bytes of any other; none: the default,
/// and never more than the most): an image small enough is shown whole.
///
/// # Errors
/// An offset past the end.
pub fn part(
    kind: &BlobKind,
    bytes: &[u8],
    offset: usize,
    limit: Option<usize>,
) -> Result<BlobPart, BlobRefused> {
    let image = kind.media_type.is_image();
    if image && bytes.len() <= MAX_SHOWN_IMAGE_BYTES {
        return Ok(BlobPart::Image);
    }
    if !image && let Ok(text) = std::str::from_utf8(bytes) {
        let total = text.chars().count();
        let (start, end) = window(offset, limit, total, DEFAULT_TEXT_PART, MAX_TEXT_PART)?;
        return Ok(BlobPart::Text {
            text: text.chars().skip(start).take(end - start).collect(),
            offset: start,
            next: (end < total).then_some(end),
            total,
        });
    }
    let total = bytes.len();
    let (start, end) = window(offset, limit, total, DEFAULT_BYTES_PART, MAX_BYTES_PART)?;
    Ok(BlobPart::Bytes {
        bytes: bytes[start..end].to_vec(),
        offset: start,
        next: (end < total).then_some(end),
        total,
    })
}

/// The range of a part from `offset` of `limit` (none: `default`; at most
/// `most`) in a whole of `total`.
fn window(
    offset: usize,
    limit: Option<usize>,
    total: usize,
    default: usize,
    most: usize,
) -> Result<(usize, usize), BlobRefused> {
    if offset > total || (offset == total && total > 0) {
        return Err(BlobRefused::Offset { offset, total });
    }
    let size = limit.unwrap_or(default).clamp(1, most);
    Ok((offset, offset.saturating_add(size).min(total)))
}

#[cfg(test)]
mod tests;

// Copyright (c) 2026 Julius ML
// MIT License

//! The answers of the attachment tools.

use serde::Serialize;

/// A part of an attached file.
#[derive(Debug, Serialize)]
pub struct BlobPart {
    /// The file's SHA-256.
    pub sha256: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether the part is the image itself, given beside this as an image.
    pub image: bool,
    /// A text's characters from `offset`; none for an image or a binary file.
    pub text: Option<String>,
    /// A binary file's bytes from `offset`, in base64; none otherwise.
    pub base64: Option<String>,
    /// Where the part starts.
    pub offset: u64,
    /// Where the next part starts; none: this is the last.
    pub next: Option<u64>,
    /// The whole length: characters of a text, bytes of any other file.
    pub total: u64,
}

/// An attachment, as a task or a comment names it.
#[derive(Debug, Serialize)]
pub struct AttachmentJson {
    /// The blob's SHA-256.
    pub sha256: String,
    /// The file's name.
    pub name: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    pub size: u64,
    /// An image's width in pixels; 0 for any other file.
    pub width: u32,
    /// An image's height in pixels; 0 for any other file.
    pub height: u32,
}

/// A file attached.
#[derive(Debug, Serialize)]
pub struct AttachedBlob {
    /// The attachment to name in `attachments` of a task or a comment.
    pub attachment: AttachmentJson,
    /// The bytes written now: its size, or 0 when the workspace had it.
    pub stored_bytes: u64,
}

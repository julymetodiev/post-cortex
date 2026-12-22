// Copyright (c) 2026 Julius ML
// MIT License

//! Arguments of the `attachment_read` and `attachment_put` tools (owner
//! 2026-12-13: an agent reads and attaches a task's files). The schemars
//! attributes are the tools' published input schemas.

use schemars::JsonSchema;
use serde::Deserialize;

/// Request payload for the `attachment_read` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct AttachmentReadRequest {
    /// The workspace of the task or comment the file is attached to.
    #[schemars(description = "Workspace ID (36-char UUID) the file belongs to. Required.")]
    pub workspace_id: String,
    /// The attachment's SHA-256.
    #[schemars(description = "The attachment's sha256, as a task or comment names it. Required.")]
    pub sha256: String,
    /// Where the part starts.
    #[schemars(
        description = "Where the part starts: a character of a text, a byte of any other file (default 0). Pass the answer's next to read on."
    )]
    pub offset: Option<u64>,
    /// The most the part holds.
    #[schemars(
        description = "The most the part holds: characters of a text (default 20000, at most 100000), bytes of any other file (default 49152, at most 262144)."
    )]
    pub limit: Option<u32>,
}

/// Request payload for the `attachment_put` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct AttachmentPutRequest {
    /// The workspace the task or comment is in.
    #[schemars(description = "Workspace ID (36-char UUID) of the task or comment. Required.")]
    pub workspace_id: String,
    /// The file's name.
    #[schemars(
        description = "The file's name with its extension (report.md, run.log): its type when its bytes do not say it. Required."
    )]
    pub name: String,
    /// A text file's text.
    #[schemars(description = "A text file's content. Give this or base64, not both.")]
    pub text: Option<String>,
    /// Any file's bytes in base64.
    #[schemars(description = "Any file's bytes in base64. Give this or text, not both.")]
    pub base64: Option<String>,
}

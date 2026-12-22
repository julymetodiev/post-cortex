// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! An image a tool answers (docs/modules/agent.md): the transcript keeps
//! it as its blob, never its bytes; a model that reads no images is told
//! so in the tool result's text.

use super::*;
use pcx_module_api::ToolImage;

/// Memory without blobs: every image a transcript names is gone.
pub struct NoImages;

#[async_trait]
impl Images for NoImages {
    async fn load(&self, _: &ToolImage) -> Result<Option<Vec<u8>>, ModuleError> {
        Ok(None)
    }
}

/// A tool that answers an image of a task.
struct Shot;

#[async_trait]
impl Tools for Shot {
    async fn list(&self) -> Result<Vec<(String, ModelTool)>, ModuleError> {
        Echo::default().list().await
    }

    async fn call(&self, _: &str, _: Value) -> ToolAnswer {
        ToolAnswer {
            content: "the screenshot".to_string(),
            is_error: false,
            offline: false,
            images: vec![ToolImage {
                workspace_id: "w".into(),
                sha256: "ab".repeat(32),
                media_type: "image/png".into(),
                data: b"png".to_vec(),
            }],
        }
    }
}

#[tokio::test]
async fn a_tools_image_is_kept_by_its_blob_and_a_text_model_is_told_it_sees_none() {
    let model = Scripted::with(vec![Ok(read_call()), Ok(said("done"))]);
    let (hooks, kept) = (Heard::default(), Kept::default());
    let (scope, settings) = (scope(), settings());
    let (tx, _rx) = mpsc::channel(64);
    let agent = Agent {
        models: &model,
        tools: &Shot,
        hooks: &hooks,
        transcript: &kept,
        images: &NoImages,
        context: None,
        settings: &settings,
        scope: &scope,
    };
    agent
        .run(&TurnRequest::new("s1", "Look at it"), &tx)
        .await
        .unwrap();
    let kept_images: Vec<ToolImage> = kept
        .turns
        .lock()
        .iter()
        .flat_map(|t| t.blocks.clone())
        .filter_map(|b| match b {
            Block::ToolResult { images, .. } => Some(images),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(kept_images.len(), 1);
    assert!(
        kept_images[0].data.is_empty(),
        "the transcript keeps no bytes"
    );
    let second = &model.asked.lock()[1];
    let told = second
        .messages
        .iter()
        .flat_map(|m| &m.blocks)
        .find_map(|b| match b {
            Block::ToolResult {
                content, images, ..
            } => Some((content.clone(), images.len())),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        told,
        (
            "the screenshot\n[an image, image/png: this model reads no images]".to_string(),
            0
        )
    );
}

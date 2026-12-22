// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! Images in a tool's answer (docs/modules/agent.md; owner 2026-12-13): a
//! transcript keeps each as the blob it is, a request to a model carries
//! its bytes, and a model that takes no image is told in text what it
//! does not see.

use std::collections::HashMap;

use pcx_module_api::ToolImage;
use pcx_module_api::model::{Block, ModelMessage};

/// A blob, by its workspace and SHA-256.
pub type ImageKey = (String, String);

fn key(image: &ToolImage) -> ImageKey {
    (image.workspace_id.clone(), image.sha256.clone())
}

/// What a transcript keeps of `block`: its images without their bytes.
#[must_use]
pub fn for_transcript(block: Block) -> Block {
    match block {
        Block::ToolResult {
            tool_use_id,
            content,
            is_error,
            images,
        } => Block::ToolResult {
            tool_use_id,
            content,
            is_error,
            images: images
                .into_iter()
                .map(|image| ToolImage {
                    data: Vec::new(),
                    ..image
                })
                .collect(),
        },
        other => other,
    }
}

/// The images of `messages` whose bytes are not there (read back from a
/// transcript), each blob once.
#[must_use]
pub fn wanted(messages: &[ModelMessage]) -> Vec<ToolImage> {
    let mut seen = std::collections::HashSet::new();
    messages
        .iter()
        .flat_map(|m| &m.blocks)
        .filter_map(|b| match b {
            Block::ToolResult { images, .. } => Some(images),
            _ => None,
        })
        .flatten()
        .filter(|image| image.data.is_empty() && seen.insert(key(image)))
        .cloned()
        .collect()
}

/// `messages` as a model of `sees` (whether it takes image input) is sent
/// them: each image given its bytes from `loaded` (a blob no longer kept
/// is said in the result's text); for a model that takes no image, each
/// said in the text instead.
pub fn with_images(messages: &mut [ModelMessage], sees: bool, loaded: &HashMap<ImageKey, Vec<u8>>) {
    for block in messages.iter_mut().flat_map(|m| &mut m.blocks) {
        let Block::ToolResult {
            content, images, ..
        } = block
        else {
            continue;
        };
        let mut sent = Vec::with_capacity(images.len());
        for mut image in std::mem::take(images) {
            if !sees {
                content.push_str(&format!(
                    "\n[an image, {}: this model reads no images]",
                    image.media_type
                ));
                continue;
            }
            if image.data.is_empty() {
                match loaded.get(&key(&image)) {
                    Some(bytes) => image.data.clone_from(bytes),
                    None => {
                        content.push_str(&format!("\n[image {} is no longer kept]", image.sha256));
                        continue;
                    }
                }
            }
            sent.push(image);
        }
        *images = sent;
    }
}

#[cfg(test)]
mod tests {
    use pcx_module_api::model::Role;

    use super::*;

    fn image(sha: &str, data: &[u8]) -> ToolImage {
        ToolImage {
            workspace_id: "w".into(),
            sha256: sha.into(),
            media_type: "image/png".into(),
            data: data.to_vec(),
        }
    }

    fn result(images: Vec<ToolImage>) -> ModelMessage {
        ModelMessage {
            role: Role::User,
            blocks: vec![Block::ToolResult {
                tool_use_id: "c1".into(),
                content: "the task".into(),
                is_error: false,
                images,
            }],
        }
    }

    fn images_and_text(message: &ModelMessage) -> (Vec<ToolImage>, String) {
        match &message.blocks[0] {
            Block::ToolResult {
                images, content, ..
            } => (images.clone(), content.clone()),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_transcript_keeps_an_image_without_its_bytes() {
        let kept = for_transcript(result(vec![image("a", b"png")]).blocks.remove(0));
        assert!(
            matches!(kept, Block::ToolResult { ref images, .. } if images[0].data.is_empty() && images[0].sha256 == "a")
        );
    }

    #[test]
    fn an_image_read_back_gets_its_bytes_and_one_gone_is_said() {
        let mut messages = vec![result(vec![
            image("a", b""),
            image("b", b""),
            image("c", b"x"),
        ])];
        assert_eq!(
            wanted(&messages)
                .iter()
                .map(|i| i.sha256.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        let loaded = HashMap::from([(("w".to_string(), "a".to_string()), b"aa".to_vec())]);
        with_images(&mut messages, true, &loaded);
        let (images, text) = images_and_text(&messages[0]);
        assert_eq!(
            images.iter().map(|i| i.data.clone()).collect::<Vec<_>>(),
            [b"aa".to_vec(), b"x".to_vec()]
        );
        assert_eq!(text, "the task\n[image b is no longer kept]");
    }

    #[test]
    fn a_model_that_reads_no_images_is_told_in_text() {
        let mut messages = vec![result(vec![image("a", b"png")])];
        with_images(&mut messages, false, &HashMap::new());
        let (images, text) = images_and_text(&messages[0]);
        assert!(images.is_empty());
        assert_eq!(
            text,
            "the task\n[an image, image/png: this model reads no images]"
        );
    }
}

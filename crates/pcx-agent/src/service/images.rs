// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The agent service and the images of tools' answers
//! (docs/modules/agent.md): whether the turn's model sees images, and the
//! bytes of each image its transcript names, read from memory for a
//! request.

use std::collections::HashMap;

use pcx_module_api::ModuleError;
use pcx_module_api::model::{Modality, ModelMessage};

use crate::domain;
use crate::service::Agent;

impl Agent<'_> {
    /// Whether `model` takes image input, as its provider lists it (a
    /// model it does not list is taken as text only).
    pub fn sees_images(&self, model: &str) -> bool {
        self.models
            .models()
            .iter()
            .find(|m| m.id == model)
            .is_some_and(|m| m.input.contains(&(Modality::Image as i32)))
    }

    /// `messages` with their images as a model of `sees` is sent them: the
    /// bytes of each its transcript named read from memory.
    ///
    /// # Errors
    /// Memory refused or failed.
    pub async fn with_images(
        &self,
        mut messages: Vec<ModelMessage>,
        sees: bool,
    ) -> Result<Vec<ModelMessage>, ModuleError> {
        let mut loaded = HashMap::new();
        if sees {
            for image in domain::wanted(&messages) {
                if let Some(bytes) = self.images.load(&image).await? {
                    loaded.insert((image.workspace_id, image.sha256), bytes);
                }
            }
        }
        domain::with_images(&mut messages, sees, &loaded);
        Ok(messages)
    }
}

// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A module's RPCs as the tools agents and models call (ARCHITECTURE
//! section 7, everything gRPC): the one place JSON meets the typed world.
//! Each RPC a manifest names as a tool (`Manifest.rpcs`) is listed with its
//! description (the RPC's comment in the module's descriptors) and the
//! JSON Schema of its request message; a call's JSON is read into that
//! message, and its answer written back, with the canonical proto JSON
//! mapping (proto field names), and the call itself goes through a channel
//! to the host like any other gRPC call, routed by path to the tool's
//! module and checked. The
//! host's tool bridge and a module process's handle both call through it.

use prost::Message;
use prost_reflect::{
    DescriptorPool, DynamicMessage, Kind, MessageDescriptor, MethodDescriptor, ReflectMessage,
    SerializeOptions, Value as Field,
};
use serde_json::Value;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::metadata::AsciiMetadataValue;

use crate::grpc::GrpcChannel;
use crate::tool::effect_from_wire;
use crate::{
    Manifest, ModuleError, ModuleErrorKind, Scope, ToolImage, ToolOutput, ToolSpec, Visibility,
};

mod pools;
mod schema;

pub use pools::pools;

/// The argument every module's tool takes: the workspace its call works in
/// (docs/host.md, a call's workspace), a field of its request or not.
const WORKSPACE: &str = "workspace_id";

/// `schema`, of `request`, with the call's workspace as an argument when
/// the request has no field of its own for it.
fn with_workspace(
    mut schema: serde_json::Map<String, Value>,
    request: &MessageDescriptor,
) -> serde_json::Map<String, Value> {
    if request.get_field_by_name(WORKSPACE).is_none() {
        let properties = schema
            .entry("properties")
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if let Value::Object(properties) = properties {
            properties.insert(
                WORKSPACE.to_string(),
                serde_json::json!({
                    "type": "string",
                    "description": "The workspace; empty: the caller's, when its call has one."
                }),
            );
        }
    }
    schema
}

/// The message a tool's answer holds to give an agent an image, not text
/// (owner 2026-12-13; docs/modules/agent.md).
const TOOL_IMAGE: &str = "pcx.blocks.v1.ToolImage";

/// The images `message` holds at any depth (fields of [`TOOL_IMAGE`]),
/// taken out of it, in the order of its fields.
///
/// # Errors
/// `Internal` for an image that does not read as one.
fn take_images(message: &mut DynamicMessage) -> Result<Vec<ToolImage>, ModuleError> {
    let mut images = Vec::new();
    let fields: Vec<_> = message.descriptor().fields().collect();
    for field in fields {
        let Kind::Message(kind) = field.kind() else {
            continue;
        };
        if !message.has_field(&field) {
            continue;
        }
        if kind.full_name() == TOOL_IMAGE {
            match message.take_field(&field) {
                Some(Field::Message(one)) => images.push(image(&one)?),
                Some(Field::List(many)) => {
                    for one in many {
                        if let Field::Message(one) = one {
                            images.push(image(&one)?);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        match message.get_field_mut(&field) {
            Field::Message(inner) => images.extend(take_images(inner)?),
            Field::List(many) => {
                for one in many {
                    if let Field::Message(inner) = one {
                        images.extend(take_images(inner)?);
                    }
                }
            }
            Field::Map(entries) => {
                for one in entries.values_mut() {
                    if let Field::Message(inner) = one {
                        images.extend(take_images(inner)?);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(images)
}

/// `message`, a [`TOOL_IMAGE`], as a tool's image.
///
/// # Errors
/// `Internal` when it does not read as one.
fn image(message: &DynamicMessage) -> Result<ToolImage, ModuleError> {
    let image: post_cortex_proto::blocks::ToolImage = message.transcode_to().map_err(|e| {
        ModuleError::new(
            ModuleErrorKind::Internal,
            format!("a tool's image does not read: {e}"),
        )
    })?;
    Ok(image.into())
}

/// One RPC of a module, as a tool.
#[derive(Debug, Clone)]
pub struct RpcTool {
    /// The tool agents see.
    pub spec: ToolSpec,
    /// Its gRPC path, `/pcx.board.v1.Boards/AddTask`.
    path: PathAndQuery,
    /// Its module's id, the target of its calls: another module may serve
    /// the same service (docs/host.md, a service several modules serve).
    module: AsciiMetadataValue,
    /// Its request message.
    request: MessageDescriptor,
    /// Its response message.
    response: MessageDescriptor,
}

/// The method of `pool` whose gRPC path is `path`.
fn method(pool: &DescriptorPool, path: &str) -> Option<MethodDescriptor> {
    pool.services()
        .flat_map(|service| service.methods().collect::<Vec<_>>())
        .find(|m| format!("/{}/{}", m.parent_service().full_name(), m.name()) == path)
}

/// The tools of the RPCs `manifest` names as tools, built from its own
/// descriptors, as [`tools_in`].
///
/// # Errors
/// As [`tools_in`]; its descriptors do not read.
pub fn tools(manifest: &Manifest) -> Result<Vec<RpcTool>, String> {
    tools_in(manifest, &crate::descriptors(&manifest.descriptors)?)
}

/// The tools of the RPCs `manifest` names as tools, in its order, their
/// messages those of `pool` (its descriptors, alone or with other
/// modules': [`pools`]); every RPC it names, a tool or not, states its
/// effect.
///
/// # Errors
/// Why the manifest is not one: an RPC without an effect, an RPC is not a
/// method of `pool`, or a visibility is not one.
pub fn tools_in(manifest: &Manifest, pool: &DescriptorPool) -> Result<Vec<RpcTool>, String> {
    for rpc in &manifest.rpcs {
        effect_from_wire(rpc.effect, &format!("its rpc {}", rpc.method)).map_err(|e| e.message)?;
    }
    let named: Vec<_> = manifest
        .rpcs
        .iter()
        .filter(|r| !r.tool.is_empty())
        .collect();
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let module = AsciiMetadataValue::try_from(manifest.id.as_str())
        .map_err(|_| format!("its id {} is not ASCII text", manifest.id))?;
    named
        .into_iter()
        .map(|rpc| {
            let found = method(pool, &rpc.method).ok_or_else(|| {
                format!("its rpc {} is not a method of its descriptors", rpc.method)
            })?;
            let visibility =
                Visibility::from_wire(&rpc.visibility, &rpc.tool).map_err(|e| e.message)?;
            let effect = effect_from_wire(rpc.effect, &rpc.tool).map_err(|e| e.message)?;
            let path = PathAndQuery::try_from(rpc.method.as_str())
                .map_err(|e| format!("its rpc {}: {e}", rpc.method))?;
            Ok(RpcTool {
                spec: ToolSpec {
                    name: rpc.tool.clone(),
                    description: schema::comments(&found),
                    input_schema: with_workspace(schema::object(&found.input()), &found.input()),
                    visibility,
                    effect,
                },
                path,
                module: module.clone(),
                request: found.input(),
                response: found.output(),
            })
        })
        .collect()
}

fn invalid(reason: String) -> ModuleError {
    ModuleError::new(ModuleErrorKind::InvalidArgument, reason)
}

impl RpcTool {
    /// Its gRPC path.
    #[must_use]
    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    /// Its request message, which a workflow's template is checked
    /// against (docs/modules/workflow.md, the check).
    #[must_use]
    pub fn request(&self) -> &MessageDescriptor {
        &self.request
    }

    /// Its response message: a workflow block's output.
    #[must_use]
    pub fn response(&self) -> &MessageDescriptor {
        &self.response
    }

    /// The JSON Schema of its response message, as its input's is written
    /// (the catalog of a workflow's blocks, docs/modules/workflow.md).
    #[must_use]
    pub fn response_schema(&self) -> serde_json::Map<String, serde_json::Value> {
        schema::object(&self.response)
    }

    /// Call it through `channel` in `scope` with `request`, a message of
    /// its request type, and `idempotency_key` when it must act once: its
    /// response (a workflow's `tool` block, docs/modules/workflow.md).
    ///
    /// # Errors
    /// `InvalidArgument` for a request of another type; the call's status;
    /// `Internal` for an answer that is not the response.
    pub async fn call_message(
        &self,
        channel: GrpcChannel,
        scope: &Scope,
        request: &DynamicMessage,
        idempotency_key: Option<&str>,
    ) -> Result<DynamicMessage, ModuleError> {
        let name = &self.spec.name;
        if request.descriptor().full_name() != self.request.full_name() {
            return Err(invalid(format!(
                "{name}: the request is a {}, not a {}",
                request.descriptor().full_name(),
                self.request.full_name()
            )));
        }
        let mut call = tonic::Request::new(request.encode_to_vec());
        scope.to_metadata(call.metadata_mut())?;
        call.metadata_mut()
            .insert(crate::scope::metadata::TARGET, self.module.clone());
        if let Some(key) = idempotency_key {
            let value = AsciiMetadataValue::try_from(key)
                .map_err(|_| invalid(format!("{name}: the idempotency key is not ASCII text")))?;
            call.metadata_mut()
                .insert(crate::scope::metadata::IDEMPOTENCY_KEY, value);
        }
        let answer = crate::grpc::unary(channel, self.path.clone(), call).await?;
        DynamicMessage::decode(self.response.clone(), answer.as_slice()).map_err(|e| {
            ModuleError::new(
                ModuleErrorKind::Internal,
                format!(
                    "{name} answered what is not a {}: {e}",
                    self.response.full_name()
                ),
            )
        })
    }

    /// Call it through `channel` in `scope` with the JSON `input`: its
    /// answer as JSON, its data (an RPC's answer has no text for a person),
    /// and the images it holds beside it, taken out of the data (each a
    /// `pcx.blocks.v1.ToolImage`).
    ///
    /// # Errors
    /// `InvalidArgument` for input that does not read as the request; the
    /// call's status; `Internal` for an answer that is not the response.
    pub async fn call(
        &self,
        channel: GrpcChannel,
        scope: &Scope,
        input: Value,
    ) -> Result<ToolOutput, ModuleError> {
        let name = &self.spec.name;
        let mut input = match input {
            Value::Null => Value::Object(serde_json::Map::new()),
            input => input,
        };
        // The call's workspace: its scope's, else the one its input names,
        // else the one its reach holds; the argument leaves the input when
        // the request has no field for it.
        let named = input
            .get(WORKSPACE)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if self.request.get_field_by_name(WORKSPACE).is_none()
            && let Value::Object(fields) = &mut input
        {
            fields.remove(WORKSPACE);
        }
        let scope = &scope.for_tool(&named);
        let message = DynamicMessage::deserialize(self.request.clone(), &input).map_err(|e| {
            // The decoder names a key it does not know, not where it is.
            let reason =
                schema::unknown_field(&self.request, &input).unwrap_or_else(|| e.to_string());
            invalid(format!(
                "{name}: the input is not a {}: {reason}",
                self.request.full_name()
            ))
        })?;
        let mut response = self.call_message(channel, scope, &message, None).await?;
        let images = take_images(&mut response)?;
        let options = SerializeOptions::new()
            .use_proto_field_name(true)
            .skip_default_fields(false);
        let data = response
            .serialize_with_options(serde_json::value::Serializer, &options)
            .map_err(|e| {
                ModuleError::new(
                    ModuleErrorKind::Internal,
                    format!("{name}: its answer does not map to JSON: {e}"),
                )
            })?;
        Ok(ToolOutput {
            images,
            ..ToolOutput::answer(String::new(), data)
        })
    }
}

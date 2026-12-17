// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The MCP seam (ADR-0003): everything beyond the core four is an
//! opt-in MCP server, mounted through the same [`Tool`] trait.
//!
//! ## Where the real client plugs in
//!
//! [`McpBridge`] is a **deterministic, scripted stub**. It exists to
//! prove the shape: an MCP-mounted capability is just another registry
//! entry — same `name()`, same `schema()`, same async `invoke()` — so
//! the registry and the worker loop never learn whether a tool is
//! core or bridged.
//!
//! A real implementation replaces the script table with a **stdio MCP
//! client**:
//!
//! 1. spawn the server process named in the deployment config;
//! 2. speak JSON-RPC 2.0 over its stdin/stdout (`initialize`, then
//!    `tools/list`);
//! 3. mount one [`BridgedTool`] per discovered tool, whose `invoke`
//!    forwards a `tools/call` and maps the response onto
//!    [`ToolResult`] / [`ToolError`];
//! 4. re-list on server restart so the registry mirrors the server.
//!
//! None of that changes the seam: the worker loop keeps seeing a flat
//! list of named tools.

use async_trait::async_trait;
use serde_json::Value;

use crate::{Tool, ToolError, ToolResult};

/// One scripted capability a bridged server would expose: a name, a
/// schema, and the fixed result its `invoke` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedTool {
    name: String,
    schema: Value,
    result: String,
}

impl ScriptedTool {
    /// Define a scripted tool. The schema must be a JSON object (the
    /// shape `tools/list` returns per tool).
    pub fn new(
        name: impl Into<String>,
        schema: Value,
        result: impl Into<String>,
    ) -> Result<Self, ToolError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(ToolError::BadArgs("empty tool name".into()));
        }
        if !schema.is_object() {
            return Err(ToolError::BadArgs(format!(
                "schema for {name:?} must be a JSON object"
            )));
        }
        Ok(ScriptedTool {
            name,
            schema,
            result: result.into(),
        })
    }

    /// The tool's name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// One scripted capability mounted as a registry entry.
struct BridgedTool {
    script: ScriptedTool,
}

#[async_trait]
impl Tool for BridgedTool {
    fn name(&self) -> &str {
        self.script.name()
    }

    fn schema(&self) -> Value {
        self.script.schema.clone()
    }

    async fn invoke(&self, _args: Value) -> Result<ToolResult, ToolError> {
        // The real client forwards a `tools/call` here and maps the
        // JSON-RPC response; the stub replays its scripted result.
        Ok(ToolResult::ok(self.script.result.clone()))
    }
}

/// The MCP seam, proven with a deterministic script.
///
/// Build one with [`McpBridge::new`], define capabilities with
/// [`McpBridge::script`], then mount them with [`McpBridge::mount`] —
/// each becomes a [`Tool`] entry indistinguishable from a core tool.
#[derive(Debug, Default)]
pub struct McpBridge {
    script: Vec<ScriptedTool>,
}

impl McpBridge {
    /// An empty bridge.
    pub fn new() -> Self {
        McpBridge::default()
    }

    /// Record a scripted capability. Returns the bridge for chaining.
    pub fn script(&mut self, tool: ScriptedTool) -> Result<&mut Self, ToolError> {
        if self.script.iter().any(|t| t.name() == tool.name()) {
            return Err(ToolError::DuplicateTool(tool.name().to_string()));
        }
        self.script.push(tool);
        Ok(self)
    }

    /// How many capabilities are scripted.
    pub fn len(&self) -> usize {
        self.script.len()
    }

    /// Whether nothing is scripted.
    pub fn is_empty(&self) -> bool {
        self.script.is_empty()
    }

    /// The scripted capability names, in order.
    pub fn names(&self) -> Vec<&str> {
        self.script.iter().map(|t| t.name()).collect()
    }

    /// Mount every scripted capability as a [`Tool`].
    pub fn mount(&self, registry: &mut crate::ToolRegistry) -> Result<(), ToolError> {
        for script in &self.script {
            registry.mount(Box::new(BridgedTool {
                script: script.clone(),
            }))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolRegistry;
    use serde_json::json;

    fn weather_tool() -> ScriptedTool {
        ScriptedTool::new(
            "weather",
            json!({
                "type": "object",
                "properties": {"city": {"type": "string"}},
                "required": ["city"]
            }),
            "sunny, 21c",
        )
        .expect("valid script")
    }

    #[test]
    fn script_rejects_duplicate_names() {
        let mut bridge = McpBridge::new();
        bridge.script(weather_tool()).expect("first script");
        let err = bridge
            .script(weather_tool())
            .expect_err("duplicate name must fail");
        assert_eq!(err, ToolError::DuplicateTool("weather".into()));
    }

    #[test]
    fn script_rejects_non_object_schema() {
        let err = ScriptedTool::new("bad", json!("not an object"), "x")
            .expect_err("schema must be an object");
        assert!(matches!(err, ToolError::BadArgs(_)));
    }

    #[test]
    fn bridge_tracks_scripted_names() {
        let mut bridge = McpBridge::new();
        bridge.script(weather_tool()).expect("first script");
        assert_eq!(bridge.len(), 1);
        assert!(!bridge.is_empty());
        assert_eq!(bridge.names(), vec!["weather"]);
    }

    #[tokio::test]
    async fn bridged_tool_mounts_and_invokes_like_a_core_tool() {
        // The load-bearing assertion of ADR-0003: a bridged MCP
        // capability is indistinguishable from a core tool at the
        // registry seam.
        let mut registry = ToolRegistry::new();
        let mut bridge = McpBridge::new();
        bridge.script(weather_tool()).expect("script weather");
        bridge.mount(&mut registry).expect("mount bridge");

        let result = registry
            .invoke("weather", json!({"city": "Reykjavik"}))
            .await
            .expect("bridged invoke should succeed");
        assert_eq!(result.output, "sunny, 21c");

        let listing = registry.listing();
        assert_eq!(listing[0].0, "weather");
        assert_eq!(listing[0].1["type"], "object");
    }

    #[tokio::test]
    async fn bridge_coexists_with_core_tools() {
        let mode = crate::mode::temp_confined("bridge-mix");
        let mut registry = ToolRegistry::new();
        registry.mount_barest(mode).expect("mount core four");
        let mut bridge = McpBridge::new();
        bridge.script(weather_tool()).expect("script weather");
        bridge.mount(&mut registry).expect("mount bridge");

        // Five mounted: the bare four plus one bridged capability.
        assert_eq!(registry.len(), 5);
        for name in ["read", "write", "edit", "exec", "weather"] {
            assert!(registry.get(name).is_some(), "{name} must be mounted");
        }
    }
}

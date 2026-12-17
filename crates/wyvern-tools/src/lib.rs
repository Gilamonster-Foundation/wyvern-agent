// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The barest tool surface — and MCP for everything else (ADR-0003).
//!
//! A wyvern-mounted agent gets **exactly four built-in tools**:
//! [`read`](fs_read), [`write`](fs_write), [`edit`](fs_edit), and
//! [`exec`](shell_exec). Everything else — search, planning, memory,
//! reporting — is an **opt-in MCP server** mounted through the same
//! [`Tool`] seam. The built-in surface is a floor, not a menu.
//!
//! ## One seam
//!
//! Core tools and MCP-bridged tools implement the same [`Tool`] trait:
//! a name, a JSON-schema parameter description, and an async invoke.
//! The [`ToolRegistry`] mounts any mix; a worker loop sees one flat list
//! of named tools and nothing else. [`McpBridge`] is the deterministic
//! scripted stub that proves the shape a real stdio MCP client will
//! fill later.
//!
//! ## Posture (ADR-0004)
//!
//! The lexical sandbox of ADR-0003 is gone. Core tools run in a
//! [`Mode`]: [`Mode::Yolo`] performs **no checks at all** — containment
//! is the deployment's job (a container, OpenShell or equivalent);
//! [`Mode::Confined`] keeps a minimal lexical root check as *hygiene*
//! only, explicitly not a security boundary. When `agent-bridle` lands,
//! a sound enforcement home for real caveats lives there — the seam is
//! this crate's [`Tool`] trait itself.

use async_trait::async_trait;

mod core_tools;
mod mcp;
mod mode;

pub use core_tools::{EditTool, ExecTool, ReadTool, WriteTool};
pub use mcp::{McpBridge, ScriptedTool};
pub use mode::Mode;

/// The result of one tool invocation.
///
/// Deliberately plain: a success carries text output, a failure carries
/// a message. Tools never panic at the caller — confinement violations,
/// missing files, and bad arguments all surface as `Err(ToolError)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// Human/model-readable output on success.
    pub output: String,
}

impl ToolResult {
    /// Build a successful result.
    pub fn ok(output: impl Into<String>) -> Self {
        ToolResult {
            output: output.into(),
        }
    }
}

/// Errors a tool can surface. Every variant is a *policy or input*
/// failure, never an ambient crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// The tool was invoked with arguments that do not satisfy its
    /// schema (missing key, wrong type, unknown key).
    BadArgs(String),
    /// A path argument escaped the confinement root (`Confined` mode
    /// only — hygiene, not a security boundary; ADR-0004).
    OutsideSandbox(String),
    /// The referenced file does not exist (for tools that require one).
    NotFound(String),
    /// The underlying I/O or subprocess failed.
    Io(String),
    /// A tool with this name is not mounted in the registry.
    UnknownTool(String),
    /// Two tools were mounted under the same name.
    DuplicateTool(String),
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolError::BadArgs(m) => write!(f, "bad args: {m}"),
            ToolError::OutsideSandbox(m) => write!(f, "outside sandbox: {m}"),
            ToolError::NotFound(m) => write!(f, "not found: {m}"),
            ToolError::Io(m) => write!(f, "io: {m}"),
            ToolError::UnknownTool(name) => write!(f, "unknown tool: {name:?}"),
            ToolError::DuplicateTool(name) => write!(f, "duplicate tool: {name:?}"),
        }
    }
}

impl std::error::Error for ToolError {}

/// One tool: a name, a JSON-schema parameter description, and an
/// async invoke.
///
/// This is the *only* tool abstraction in wyvern. Core tools
/// (`read`/`write`/`edit`/`exec`) and MCP-bridged tools implement the
/// same trait, so the registry, the worker loop, and the grading path
/// stay uniform no matter how rich the mounted set gets.
#[async_trait]
pub trait Tool: Send + Sync {
    /// The tool's unique name within a [`ToolRegistry`].
    fn name(&self) -> &str;

    /// A JSON-schema object describing this tool's parameters. Kept as
    /// a parsed `serde_json::Value` so the registry can list schemas
    /// without re-parsing and MCP-bridged tools can pass theirs
    /// through untouched.
    fn schema(&self) -> serde_json::Value;

    /// Invoke the tool with JSON arguments.
    ///
    /// Implementations must validate arguments against their schema and
    /// return [`ToolError::BadArgs`] rather than panicking; hygiene
    /// failures in `Confined` mode return [`ToolError::OutsideSandbox`]
    /// before any I/O (ADR-0004).
    async fn invoke(&self, args: serde_json::Value) -> Result<ToolResult, ToolError>;
}

/// A flat mount of named tools: the four core tools, any MCP-bridged
/// tools, and nothing else a worker loop can see.
#[derive(Default)]
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        ToolRegistry::default()
    }

    /// Mount a tool. Fails with [`ToolError::DuplicateTool`] if the
    /// name is already taken — the registry never silently shadows.
    pub fn mount(&mut self, tool: Box<dyn Tool>) -> Result<(), ToolError> {
        if self.tools.iter().any(|t| t.name() == tool.name()) {
            return Err(ToolError::DuplicateTool(tool.name().to_string()));
        }
        self.tools.push(tool);
        Ok(())
    }

    /// Look up a mounted tool by name.
    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .map(|t| t.as_ref())
            .find(|t| t.name() == name)
    }

    /// Every mounted tool's `(name, schema)` — the listing a worker
    /// loop hands to its model.
    pub fn listing(&self) -> Vec<(&str, serde_json::Value)> {
        self.tools.iter().map(|t| (t.name(), t.schema())).collect()
    }

    /// How many tools are mounted.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Whether nothing is mounted.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Invoke a mounted tool by name, or fail with
    /// [`ToolError::UnknownTool`].
    pub async fn invoke(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let tool = self
            .get(name)
            .ok_or_else(|| ToolError::UnknownTool(name.to_string()))?;
        tool.invoke(args).await
    }

    /// Mount the barest surface (ADR-0003) in the given posture
    /// (ADR-0004): exactly `read`, `write`, `edit`, and `exec`, running
    /// in `mode` — `Yolo` (no checks, container-supplied containment)
    /// or `Confined` (lexical hygiene).
    pub fn mount_barest(&mut self, mode: Mode) -> Result<(), ToolError> {
        self.mount(Box::new(ReadTool::new(mode.clone())))?;
        self.mount(Box::new(WriteTool::new(mode.clone())))?;
        self.mount(Box::new(EditTool::new(mode.clone())))?;
        self.mount(Box::new(ExecTool::new(mode)))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EchoTool;

    #[async_trait]
    impl Tool for EchoTool {
        fn name(&self) -> &str {
            "echo"
        }
        fn schema(&self) -> serde_json::Value {
            serde_json::json!({"type": "object", "properties": {"text": {"type": "string"}}})
        }
        async fn invoke(&self, args: serde_json::Value) -> Result<ToolResult, ToolError> {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::BadArgs("missing 'text'".into()))?;
            Ok(ToolResult::ok(text.to_string()))
        }
    }

    fn registry_with_echo() -> ToolRegistry {
        let mut reg = ToolRegistry::new();
        reg.mount(Box::new(EchoTool)).expect("mount echo");
        reg
    }

    #[tokio::test]
    async fn registry_dispatches_to_mounted_tool() {
        let reg = registry_with_echo();
        let result = reg
            .invoke("echo", serde_json::json!({"text": "hello"}))
            .await
            .expect("invoke echo");
        assert_eq!(result.output, "hello");
    }

    #[tokio::test]
    async fn registry_rejects_unknown_tool() {
        let reg = registry_with_echo();
        let err = reg
            .invoke("nope", serde_json::json!({}))
            .await
            .expect_err("unknown tool must fail");
        assert_eq!(err, ToolError::UnknownTool("nope".into()));
    }

    #[test]
    fn registry_rejects_duplicate_names() {
        let mut reg = registry_with_echo();
        let err = reg
            .mount(Box::new(EchoTool))
            .expect_err("duplicate name must fail");
        assert_eq!(err, ToolError::DuplicateTool("echo".into()));
        assert_eq!(reg.len(), 1, "failed mount must not change the registry");
    }

    #[test]
    fn registry_lists_name_and_schema() {
        let reg = registry_with_echo();
        let listing = reg.listing();
        assert_eq!(listing.len(), 1);
        assert_eq!(listing[0].0, "echo");
        assert_eq!(listing[0].1["type"], "object");
    }

    #[tokio::test]
    async fn tool_errors_are_displayable() {
        // Display strings are part of the model-facing contract: they
        // must be stable and free of paths beyond what the caller passed.
        let e = ToolError::BadArgs("missing 'path'".into());
        assert_eq!(e.to_string(), "bad args: missing 'path'");
        let e = ToolError::UnknownTool("grep".into());
        assert_eq!(e.to_string(), "unknown tool: \"grep\"");
    }

    #[test]
    fn empty_registry_is_empty() {
        let reg = ToolRegistry::new();
        assert!(reg.is_empty());
        assert_eq!(reg.len(), 0);
    }
}

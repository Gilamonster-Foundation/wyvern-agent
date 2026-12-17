# wyvern-tools

The **barest tool surface** (ADR-0003) — and MCP for everything else.

A wyvern-mounted agent gets exactly four built-in tools:

| Tool | Name | Contract |
|------|------|----------|
| `ReadTool` | `read` | Read a bounded text file, confined to the sandbox root. |
| `WriteTool` | `write` | Write a whole file (parents created), confined. |
| `EditTool` | `edit` | Replace exactly one occurrence of an exact string; confined. |
| `ExecTool` | `exec` | Run an argv (never shell-interpolated), confined, with a timeout. |

Everything else — search, planning, memory, reporting — is an **opt-in
MCP server** mounted through the same [`Tool`] seam.

## One seam

```rust
use wyvern_tools::{McpBridge, Sandbox, ToolRegistry};
use serde_json::json;

let mut registry = ToolRegistry::new();
registry.mount_barest(Sandbox::new("/work/repo"))?;

let mut bridge = McpBridge::new();
bridge.script(ScriptedTool::new("weather", json!({...}), "sunny"))?;
bridge.mount(&mut registry)?;

let result = registry.invoke("read", json!({"path": "README.md"})).await?;
```

A worker loop sees one flat list of named tools and nothing else.

## Confinement

Every path-taking tool resolves through a `Sandbox` *before any I/O*:
relative paths join onto the root, and traversal or absolute escapes are
rejected with `OutsideSandbox`. `exec` takes an argv and runs with the
sandbox root as its working directory and a hard timeout.

When `agent-bridle` lands, these checks map onto `Caveats` (filesystem
root, argv policy, timeout). The enforcement points stay in this crate,
so the swap is local. Symlink escapes are a known limitation of the
lexical resolver; a canonicalizing resolver (or a bridle caveat) is the
future hardening path.

## The MCP seam

`McpBridge` is a deterministic, scripted stub that proves the shape:
a bridged capability is indistinguishable from a core tool at the
registry seam. A real stdio MCP client (spawn the server, `initialize`,
`tools/list`, mount a `BridgedTool` per discovery, forward `tools/call`)
plugs into the same seam without touching the worker loop.
# wyvern-tools

The **barest tool surface** (ADR-0003) — and MCP for everything else. This
is the worker-chassis half of wyvern (ADR-0006).

A wyvern-mounted agent gets exactly four built-in tools:

| Tool | Name | Contract |
|------|------|----------|
| `ReadTool` | `read` | Read a bounded text file. |
| `WriteTool` | `write` | Write a whole file (parents created). |
| `EditTool` | `edit` | Replace exactly one occurrence of an exact string. |
| `ExecTool` | `exec` | Run an argv (never shell-interpolated), with a timeout. |

Path handling follows the `Mode` the tools are mounted in (see below).

Everything else — search, planning, memory, reporting — is an **opt-in
MCP server** mounted through the same [`Tool`] seam.

## One seam

```rust
use wyvern_tools::{McpBridge, Mode, ToolRegistry};
use serde_json::json;

let mut registry = ToolRegistry::new();
registry.mount_barest(Mode::confined("/work/repo"))?;

let mut bridge = McpBridge::new();
bridge.script(ScriptedTool::new("weather", json!({...}), "sunny"))?;
bridge.mount(&mut registry)?;

let result = registry.invoke("read", json!({"path": "README.md"})).await?;
```

A worker loop sees one flat list of named tools and nothing else.

## Modes (ADR-0004)

The tools run in one of two postures:

- `Mode::Yolo` does no path checks at all. Paths are used as given.
  Containment is the deployment's job: a container, a VM, or a cage.
- `Mode::Confined(root)` keeps a lexical root check as *hygiene*. Relative
  paths join onto the root, and traversal or absolute escapes are rejected
  with `OutsideSandbox` before any I/O. It does not close symlink escapes
  and it is not a security control.

When `agent-bridle` lands, a sound check belongs there, as `Caveats` on the
tools.

## The MCP seam

`McpBridge` is a deterministic, scripted stub that proves the shape:
a bridged capability is indistinguishable from a core tool at the
registry seam. A real stdio MCP client (spawn the server, `initialize`,
`tools/list`, mount a `BridgedTool` per discovery, forward `tools/call`)
plugs into the same seam without touching the worker loop.
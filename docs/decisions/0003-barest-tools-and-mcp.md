# ADR-0003: The Barest Tool Surface and MCP for Everything Else

> **Status:** Accepted
> **Amended by:** [ADR-0004](0004-yolo-mode-container-containment.md) —
> confinement is hygiene (`Confined` mode) or absent (`--yolo`); the
> container is the boundary.
> **Date:** 2026-12-16
> **Repo:** `Gilamonster-Foundation/wyvern-agent`
> **Supersedes:** the rich built-in tool surface carried by the sibling
> agent (`newt-agent`) as a chassis responsibility. Under the flipped
> absorption direction (see the charter's supersession notice), wyvern is
> the small base chassis; anything beyond the four core tools is opt-in.

## TL;DR

A wyvern-mounted agent gets **exactly four built-in tools**:

1. **read** — read a file (bounded, text)
2. **write** — write a whole file
3. **edit** — replace one exact string in an existing file
4. **exec** — run a shell command, confined

Everything else — search, planning, memory, recall, reporting, and any
future capability — arrives as an **opt-in MCP server** mounted through the
same `Tool` seam. The built-in surface is a floor, not a menu.

## Motivation

The sibling agent carries 30+ harness-native tools. That surface works, but
it is load-bearing in the wrong place: every tool is prompt surface, a
maintenance burden, and a capability that is baked in whether the operator
wants it or not.

The charter's flipped absorption direction — wyvern becomes the small base
chassis that richer agents are rebuilt on — makes the question structural:
what is the *irreducible* set of things an agent must be able to do that
cannot be delegated?

The answer is: observe (read), mutate (write/edit), and act on the world
(exec). Search is "read many files + string match" — a model with grep-level
competence and these four primitives does not lose capability, it loses
*convenience*. Convenience belongs in pluggable servers, not in the chassis.

## Decision

### 1. The core four

`wyvern-tools` ships exactly these built-in tools:

| Tool | Name | Contract |
|------|------|----------|
| `fs_read` | `read` | Read a text file, bounded by a byte cap; confined to the sandbox root. |
| `fs_write` | `write` | Write a whole file (parents created); confined to the sandbox root. |
| `fs_edit` | `edit` | Replace one exact string in an existing file; fails on zero or multi-match; confined. |
| `shell_exec` | `exec` | Run a command with argv (never shell-interpolated by default), confined to the sandbox root, with a timeout. |

"Confined to the sandbox root" means every path argument is resolved and
required to stay under a configured root directory; traversal (`..`) and
absolute escapes are rejected before any I/O.

### 2. Everything else is MCP

Search, plan ledgers, memory, recall, experience, reporting, and any future
capability are **MCP servers** mounted at configuration time through the
same `Tool` trait as the core four. The chassis does not know they exist;
it only knows how to list and invoke tools.

This inverts the current arrangement:

- **Before:** the harness owns a rich tool surface; MCP is an extension.
- **After:** the harness owns four tools; MCP is the *only* extension
  mechanism, and rich surfaces are opt-in per deployment.

### 3. One seam: the `Tool` trait

Core tools and MCP-bridged tools implement the same trait
(`wyvern_tools::Tool`): a name, a JSON-schema parameter description, and an
async invoke. The `ToolRegistry` mounts any mix. A worker loop sees one flat
list of named tools and nothing else.

The MCP seam ships as `McpBridge`: a deterministic, scripted stub in this
crate that proves the shape (name/schema/invoke round-trips through the
same registry as core tools). A real stdio MCP client plugs into the same
seam later without touching the worker loop.

### 4. Capabilities ride bridle when bridle is present

The scaffold does not yet depend on `agent-bridle`. Where it lands, the
confinement checks of the core four (sandbox root, argv policy, timeouts)
map onto bridle `Caveats`: the four tools request the minimum caveats they
need, and a worker is selectable by the caveats it satisfies. The seam is
the `Tool` trait itself — a bridled tool is just another registry entry.

## Consequences

- **Positive:** the chassis is genuinely small; every capability beyond the
  four is opt-in, replaceable, and testable in isolation; the worker loop
  has one tool abstraction instead of thirty.
- **Positive:** newt-on-wyvern composes wyvern plus its own MCP servers;
  the rich surface returns as *choice*, not as a chassis tax.
- **Negative:** a bare deployment loses harness-native search/planning
  convenience until the corresponding MCP servers are mounted. This is
  accepted: it is the point.
- **Neutral:** the twelve-crate map (ADR-0002) gains `wyvern-tools`; the
  crate-map reconciliation ADR (already flagged in the charter's
  supersession notice) should absorb it.

## Alternatives considered

- **Keep the rich surface in the chassis.** Rejected: it is the exact
  weight wyvern refuses, and it forecloses the base-chassis direction.
- **Ship search as a fifth built-in.** Rejected: grep is one `exec` call
  away for any competent model, and a built-in search tool is a
  convenience, not an irreducible. It mounts as MCP if wanted.
- **Hard-fork the tool protocol per capability.** Rejected: one `Tool`
  trait keeps the registry, the worker loop, and the grading path uniform.
# ADR-0006: Roles are composable. wyvern is both the worker chassis and the sortie engine

> **Status:** Proposed. Records the operator's decision of 2026-12-17 and is
> accepted when the PR that adds it merges.
> **Date:** 2026-12-17
> **Repo:** `Gilamonster-Foundation/wyvern-agent`
> **Amends:** the charter's 2026-08-17 amendment (the "roles invert" row and
> the crate-map row) and the banner on [ADR-0002](0002-crate-map.md).
> **Leaves standing:** the absorption direction, the crate dependency rule,
> [ADR-0003](0003-barest-tools-and-mcp.md) and
> [ADR-0004](0004-yolo-mode-container-containment.md).

## TL;DR

wyvern is one small airframe with two halves:

1. **The worker chassis.** A headless agent with four tools (ADR-0003) that
   runs inside a container (ADR-0004) and flies a sortie when a richer agent
   dispatches one to it.
2. **The sortie engine.** The Dragon-Rider loop that scrambles a sortie to a
   worker, parks the patch, has it graded and advances the flight.

Dispatcher and worker are roles a process takes. They are not binaries and
they are not repositories. The 2026-08-17 amendment said the roles invert.
This ADR withdraws that one sentence and keeps everything else the amendment
decided.

## Context

By 2026-12-17 the repository pointed three ways at once.

| Document | Date | Says |
|---|---|---|
| Charter | 2026-06-04 | wyvern is the Desk. The worker is a `newt worker` process. |
| Charter amendment | 2026-08-17 | The roles invert: wyvern is the dispatched worker. wyvern must not depend on newt or gilamonster. |
| ADR-0003, ADR-0004 | 2026-12-16, 2026-12-17 | Build the worker chassis the amendment asked for: four tools, container containment. |
| ADR-0005 (PR #61) | 2026-12-17 | Proves the Walk gate by dispatching a sortie from wyvern to a real `newt worker` over ACP/stdio. |

The code never took a side. Five of the six shipped crates are engine
(`wyvern-wire`, `wyvern-flight`, `wyvern-hangar`, `wyvern-dispatch`,
`wyvern-agent`) and one is chassis (`wyvern-tools`). The engine scaffold
(PR #41) merged on 2026-06-08, four days after the charter, and stayed in
place after the amendment.

Review of PR #61 raised the conflict: an accepted ADR and shipping code in
which wyvern dispatches to `newt worker`, under a charter that said wyvern is
the dispatched worker. The operator settled it. The dispatcher stays, and the
charter and the rest of the project are brought in line with what is being
built.

## Decision

### 1. Dispatcher and worker are roles, not binaries

Any chassis in the line that composes the engine crates can hold the
Dragon-Rider role: wyvern-agent itself, newt, gilamonster. Any process behind
the `SortieDispatcher` seam can hold the pilot role. Issue #39 made the same
argument for the wing-commander: "commander is a role, not a binary".

### 2. wyvern keeps both halves

The 2026-08-17 target stands: newt or gilamonster dispatch caveats to a wyvern
worker running in a container. That is the chassis half, and ADR-0003 and
ADR-0004 build it.

The engine half stands too. wyvern's own Dragon-Rider may scramble sorties to
workers, grade the patches and advance a flight. ADR-0005 is the first proof
of that loop against a real worker.

### 3. The dependency rule is a rule about crates, and it is unchanged

No wyvern crate takes a dependency on newt, gilamonster or their published
crates. A lower layer never depends on a richer one.

The engine reaches a worker as a process behind `SortieDispatcher`, by
protocol. `newt worker` over ACP/stdio is the first real worker. It is named
by binary at run time and never linked. A worker that announces the sortie
capability over agent-mesh is the target (issue #46).

`newt-agent:docs/decisions/agent_line_architecture.md` already separates the
compile-time graph from the runtime graph. This ADR adds one edge to the
runtime graph (wyvern engine to worker process) and none to the compile-time
graph.

### 4. What the 2026-08-17 amendment still decides

- The capability ordering `wyvern ≤ newt ≤ gilamonster`.
- The absorption direction: wyvern is the smaller base and newt is rebuilt on
  it.
- No crate dependency on newt or gilamonster.
- wyvern stays light, and is no longer a separate line from newt.

### 5. What it no longer decides

- "The roles invert." Replaced by section 1.
- "Crate map entries for the dispatch engine are superseded with the Roles
  table." The dispatch engine is not superseded. ADR-0002's map is still
  inaccurate against what ships, and the reconciliation ADR it calls for is
  still owed.

### 6. Vocabulary

The orchestrator role is the **Dragon-Rider**, the name the code has used
since the engine scaffold (PR #41). The original charter's "Desk" is retired.
`crates/wyvern-agent/README.md` already says never "the desk".

## Consequences

- The charter is rewritten as current text with an amendment log at the end,
  in place of strike-throughs and "SUPERSEDED" blocks.
- ADR-0005 stands. PR #61 adds a note to it that points here.
- `newt-agent:docs/decisions/agent_line_architecture.md` still says the roles
  invert, and the charter used to defer to it wherever the two disagreed. On
  runtime roles this ADR is newer. That document needs a matching amendment
  in newt-agent. This PR does not make it.
- Open issues predate this ADR. Read their role language through section 1.
- Still owed: the crate-map reconciliation ADR. `wyvern-dispatch`,
  `wyvern-agent` and `wyvern-tools` ship and are not in ADR-0002's map.

## What the operator decided and what the drafter inferred

Decided by the operator on 2026-12-17: the dispatcher of issue #24 stays, and
the charter and the rest of the project are to match the direction being
built.

Inferred by the drafter: the wording of sections 1 to 6, including the reading
of the dependency rule as a rule about crates and the retirement of "the
Desk". Merging the PR ratifies that wording. If the reading is wrong, change
it here before merge.

## Alternatives considered

- **Keep the strict inversion and drop the dispatcher.** The Walk gate would
  have no worker to fly until a richer agent can dispatch into wyvern, and
  five shipped crates would lose their purpose. The operator chose to keep
  the dispatcher.
- **Revert the 2026-08-17 amendment whole.** ADR-0003 and ADR-0004 are built
  on the smaller-base direction. Reverting it would orphan both.
- **Leave the charter alone and note an exception in ADR-0005.** That keeps
  two accepted documents pointing opposite ways, which is the state this ADR
  exists to end.

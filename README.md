# wyvern-agent

> A minimalist, **headless** airframe and the smallest chassis of the agent
> line — the drake-swarm lessons, decomposed into small reusable crates on an
> open substrate.

**Status:** chartered (2026-06-04), amended 2026-08-17 and 2026-12-17. See
[`docs/CHARTER.md`](docs/CHARTER.md) and its amendment log.

## What this is

`drake` proved out an agentic swarm: a desk dispatches sorties to worker models,
captures their patches, and a wing-commander arbiter grades the work. Those
lessons are real, but they live in a private monolith (`drake-foreman`) that is
too entrenched to evolve cleanly. Sibling agent `newt-agent` is thriving but
carries a rich TUI. wyvern is the deliberately light member of the line, built
for one job: coordinated sorties.

**wyvern-agent** is the rewrite: the same flight-ops lessons, restated in the
open. It is one small airframe with two halves:

- **The worker chassis.** A headless agent with four tools (read, write, edit,
  exec) that runs inside a container and flies a sortie when a richer agent
  dispatches one to it.
- **The sortie engine.** The Dragon-Rider loop: scramble a sortie to a worker,
  park the returned patch, have it graded, then advance or retry the flight.

Dispatcher and worker are roles a process takes, not binaries (ADR-0006).

## What "lightweight" means here

Many small crates *and* a full persistent-actor lifecycle is not a contradiction
with lightweight — it is what lightweight means here:

- **Light ≠ few crates.** Each crate is small, sharp, single-purpose, and
  independently useful; a consumer depends only on what it needs.
- **Headless.** No TUI, ever — a ratatui dependency is exactly the weight wyvern
  refuses. Wyvern is a CLI + libraries; rich dashboards belong to a richer
  agent.
- **Barest tools.** Four built-in tools. Everything else is an opt-in MCP
  server behind the same `Tool` seam.
- **Reuse, don't rebuild.** The reuse contract names `agent-mesh` and
  `agent-bridle-core` as the dependencies to build on, not around — see
  Positioning below for what's actually wired today versus contracted.
- **No vendor code.** Pilots are chosen by capability + scorecard, never by
  provider; `grep` for provider names in non-test source returns zero.

## Positioning in the Gilamonster constellation

- **Supersedes** the private `drake` swarm (no vendor pilots; the
  `drake-arbiter` vendor slots are obsolete).
- **Capability ordering:** `wyvern-agent ≤ newt-agent ≤ gilamonster-agent`.
  wyvern is the smallest chassis; newt is rebuilt on top of it, not the other
  way around (amended 2026-08-17, see [`docs/CHARTER.md`](docs/CHARTER.md));
  `gilamonster-agent` assembles newt +
  wyvern + [`agent-mesh`](https://github.com/Gilamonster-Foundation/agent-mesh)
  + [`agent-bridle`](https://github.com/Gilamonster-Foundation/agent-bridle).
- **Reuse contract, not yet wired:** `agent-mesh` (coordination/airspace) and
  `agent-bridle-core` (capability leash) are the intended dependencies; neither
  is wired into the code today.
- **Workers by protocol, never by crate:** no wyvern crate depends on
  `newt-agent` or `gilamonster-agent`. The engine reaches a worker as a process
  behind the `SortieDispatcher` seam; a `newt worker` over ACP/stdio is the
  first real one (ADR-0005).

## What ships today

| Crate | Half | What it is |
|-------|------|------------|
| `wyvern-wire` | engine | sortie request, debrief and verdict payload types |
| `wyvern-flight` | engine | deterministic phase state machine for a flight |
| `wyvern-hangar` | engine | the `CandidateStore` seam for candidate patches |
| `wyvern-dispatch` | engine | the `SortieDispatcher` seam and a deterministic stub |
| `wyvern-agent` | engine | the headless daemon and reference Dragon-Rider |
| `wyvern-tools` | chassis | the four core tools, the `Tool` seam, the MCP bridge stub |

## Documentation

- [`docs/CHARTER.md`](docs/CHARTER.md) — mission, roles, the seven tenets, the
  crate map (shipped and target), the reuse contract, the build gates, and the
  amendment log.
- [`docs/decisions/`](docs/decisions/) — ADRs (ADR-0001 persistent context,
  ADR-0002 crate map, ADR-0003 barest tools + MCP, ADR-0004 yolo/container
  containment, ADR-0005 the Walk gate, ADR-0006 composable roles).
- [`docs/MIGRATION_BACKLOG.md`](docs/MIGRATION_BACKLOG.md) — drake-era design
  docs feeding the rewrite (revise-don't-copy; go-public scrub before public).

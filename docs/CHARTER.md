# wyvern-agent Charter

> A minimalist, **headless** airframe for agent-to-agent coordinated **sorties**.

**Status:** Charter ratified 2026-06-04. Amended 2026-08-17 (absorption
direction, dependency rule) and 2026-12-17 (composable roles, barest tools,
container containment). The text below is the current charter. The
[Amendment log](#amendment-log) at the end records what changed and why.

## Core thesis — identity is preserved context (non-negotiable)

Won through this work since October 2025: **an identity is a context and a
record of decisions and perceptions.** That record of *being* is what makes an
agent more than a bare LLM or a bare harness — it is continuity, and the
continuity is itself the value.

Therefore **preservation of context is not negotiable.** It is a load-bearing
component of the design, not a feature added later. wyvern's persistence layer
(ADR-0001) exists *because* of this thesis: a context's journal **is** the
worker. The Fly gate is a build-order decision about *when* durability lands —
never a statement that context is lower priority. A sortie that cannot preserve
its record of being is not done.

## Why wyvern exists

`drake` proved out an agentic swarm: a desk dispatches sorties to worker models,
captures their patches, and a wing-commander arbiter grades the work. The
lessons are real, but they live in a private monolith (`drake-foreman`) that is
too entrenched to evolve cleanly.

`newt-agent` is a sibling agent that is thriving, but its weight is
concentrated in a rich UX layer (a ratatui TUI). wyvern is the deliberately
light member of the line: the smallest chassis, the one richer agents are
rebuilt on. It has one job, **coordinated sorties**, and it does that job from
both seats. It flies a sortie when one is dispatched to it, and it can run the
loop that dispatches and grades them.

## What "lightweight" means here

Wyvern is decomposed into many small crates *and* carries a full persistent-actor
lifecycle. That is not a contradiction with "lightweight" — it is what
lightweight means here:

- **Light ≠ few crates.** Light = each crate is small, sharp, single-purpose,
  and independently useful. Fine-grained crates mean a consumer depends only on
  what it needs — the opposite of a monolith.
- **Headless.** No TUI, ever. A ratatui dependency is exactly the weight wyvern
  refuses. Wyvern is a CLI + libraries; observability is structured logs /
  ndjson. Any rich dashboard belongs to a richer agent (newt or gilamonster),
  not wyvern.
- **Barest tools.** A wyvern-mounted agent gets four built-in tools: read,
  write, edit, exec. Everything else is an opt-in MCP server behind the same
  `Tool` seam (ADR-0003).
- **Reuse, don't rebuild.** Wyvern's own line count stays thin by standing on
  published substrate: `agent-mesh-bus` and `agent-bridle-core`. Wyvern writes
  orchestration glue and a tool floor, not transport, crypto, capability
  enforcement, or inference. Neither dependency is wired yet (see
  [State of the code](#state-of-the-code)).
- **No vendor code.** `grep -ri "claude\|openai\|anthropic" wyvern-*/src/`
  (non-test) returns zero. A pilot is chosen by capability + scorecard, never by
  API provider.

## Mission

Fly coordinated sorties, one worker × one round, on local-model agents. Capture
the work as **patches**, grade the patches, and return winners to the operator.

wyvern does this as one small airframe with two halves:

- **The worker chassis.** A headless agent with four tools that runs inside a
  container and flies a sortie when a richer agent (newt or gilamonster)
  dispatches one to it.
- **The sortie engine.** The Dragon-Rider loop: scramble a sortie to a worker,
  park the returned patch, have it graded, then advance or retry the flight.

The hard-won drake lessons, decomposed into small reusable crates on an open
substrate.

## Roles (privilege = context scope, never capability)

Roles are taken by processes. They are not binaries and they are not
repositories (ADR-0006).

| Role | Flight-ops term | Who can hold it | Scope | Limit |
|------|-----------------|-----------------|-------|-------|
| Orchestrator | **Dragon-Rider** | any chassis that composes the engine crates: wyvern-agent, newt, gilamonster | current flight + rung state | no final authority |
| Worker | **Pilot / Bird** | any process behind the `SortieDispatcher` seam: a wyvern worker, or a `newt worker` over ACP/stdio | one clean worktree | no git, no push, no memory, no external APIs |
| Grader | **Wing Commander / Debrief** | a voter behind the `Grader` seam | the patch (never prose) | no merge to main |
| Human | **Operator** | the operator | full system + intent | irreducible authority; decides RTB |

Each layer can only promote work *upward* (draft → graded → operator), never
inject trust *downward*.

The original charter called the orchestrator "the Desk". The code retired that
name for Dragon-Rider, and the charter now follows the code.

## Seven load-bearing tenets

1. **Capabilities, not vendor identities.** A pilot is selected by `Caveats`
   match + scorecard, never by provider.
2. **Patch, not prose.** Workers only edit files; the Dragon-Rider captures
   `git diff base..work`; the arbiter grades the diff. Prose is never input to
   judgment.
3. **Empty diff is a crash, not a candidate.** Disqualified pre-arbiter and
   counted against that pilot's scorecard (`EmptyDiff`, distinct from errors).
   The arbiter never grades vapor.
4. **Bare repo, not forge.** Swarm-internal storage is a bare git repo on shared
   storage (`refs/heads/wyvern/rung/<round>/<pilot>`). Forges are
   operator-chosen export targets, post-review — never in the bake-off critical
   path.
5. **No wall-clock in decisions.** Use `Caveats.valid_for_generation:
   Scope<u64>` as the causal primitive. No `Instant::now()` in dispatch-decision
   or public-API paths. Time is observed, never compared.
6. **Workers are persistent actors; context preservation is non-negotiable.**
   Per the core thesis, a context's journal *is* the worker — its identity is
   its record of decisions and perceptions. Preserving that continuity is
   load-bearing, not optional. (See ADR-0001; durability lands at the Fly gate,
   but is never treated as lower priority.)
7. **Flight-ops vocabulary** in docstrings, logs, and UI strings: sortie,
   scramble, splash, RTB, debrief, wing-commander, bingo, scrubbed, hull, bird.

## Security stance: the container is the boundary

Privilege is context scope, not capability (the drake principle). wyvern takes
that literally: a worker's blast radius is bounded by its **environment**, not
by an in-process leash (ADR-0004).

- **`--yolo` is the production posture.** The four core tools do no path
  checking. Containment is the deployment's job: a container (OpenShell or
  equivalent), a VM, or a network-policy cage, with zero ambient authority (no
  mounted secrets or kubeconfig, no network egress, no forge credentials).
  Because workers are patch-not-prose, the worst a yolo pilot can do inside
  that box is write a garbage diff to a throwaway worktree, which
  empty-diff-is-a-crash and the arbiter already catch.
- **Hard invariant: `yolo ⇒ hermetic`.** Yolo is permitted *only* when the
  environment is hermetic. The invariant is the operator's to keep. The chassis
  does not check it and does not pretend to. A sortie that needs real authority
  (network, credentials, a non-throwaway filesystem) is **not** eligible for
  yolo.
- **`Confined` is hygiene, not security.** Without `--yolo` the tools keep a
  lexical root check that stops a model wandering into the wrong directory by
  accident. It does not close symlink escapes and it is not a control.
- **The leash is a seam, and it is not wired yet.** The `agent-bridle` `Gate` /
  `ToolContext` plumbing is where a sound in-process check belongs. The intent
  is unchanged: default on for any sortie carrying real authority, once the
  brush `CommandInterceptor` hook (track C1) lands.

This keeps wyvern light and able to fly today, unblocked from the external C1
dependency, without abandoning the object-capability thesis: the leash is
relocated to the edge.

## Crate map

### What ships today (six crates)

| Crate | Half | What it is |
|-------|------|------------|
| `wyvern-wire` | engine | sortie request, debrief (patch-not-prose) and verdict payload types |
| `wyvern-flight` | engine | deterministic phase state machine: ordered phases of sorties, the phase walker, resumable `FlightState`, the `CalibrationLog` |
| `wyvern-hangar` | engine | the `CandidateStore` seam: candidate patches keyed by sortie (in-memory stub; the bare git repo is deferred) |
| `wyvern-dispatch` | engine | the `SortieDispatcher` seam and a deterministic stub |
| `wyvern-agent` | engine | the headless daemon and reference Dragon-Rider that drives a flight end to end |
| `wyvern-tools` | chassis | the four core tools, the `Tool` seam, `Mode::{Confined, Yolo}`, the MCP bridge stub |

### Target (twelve crates, two layers)

The target decomposition, built incrementally through the gates below. See
[`docs/decisions/0002-crate-map.md`](decisions/0002-crate-map.md).

**Dispatch / orchestration**

- `wyvern-wire` — `TaskRequest` / `TaskReply` types + payload codec, carried
  inside agent-mesh `SignedEnvelope`s.
- `wyvern-airspace` — agent-mesh integration: bind a `Bus`, route by
  `Recipient::{Direct, Anycast{capability}}`, verify certs.
- `wyvern-hangar` — pilot/aircraft management: launch + supervise worker
  processes, match pilots to a sortie's required `Caveats`.
- `wyvern-flight` — a flight = one dispatch cycle; sortie types; the `Arbiter`
  trait (debrief seam; the concrete arbiter is a voter behind the seam).
- `wyvern-scramble` — the Dragon-Rider's dispatch engine: fan out sorties,
  capture patches from the bare repo, enforce empty-diff-is-a-crash.
- `wyvern-scorecard` — `model_id`-keyed durable stats
  (dispatches / crashes / splashes / cost).
- `wyvern-cli` — the `wyvern` binary (scramble, debrief, status). Headless.

**Worker lifecycle (persistence — the Fly layer)**

- `wyvern-context` — `ContextId` + content-addressable (BLAKE3) journal.
- `wyvern-supervisor` — embodies a context; pause/resume; hosts the inner
  worker; journals before acting.
- `wyvern-mailbox` — asynchronous surface over agent-mesh (`Bus` topics).
- `wyvern-attach` — synchronous "tmux for agents" surface (headless multiplex).
- `wyvern-registry` — index of live contexts, keyed by `ContextId` (never host).

The two lists do not line up yet. `wyvern-dispatch`, `wyvern-agent` and
`wyvern-tools` ship and are not in the target map. `wyvern-hangar` ships as the
candidate store, not as pilot management. `wyvern-airspace`, `wyvern-scramble`,
`wyvern-scorecard`, `wyvern-cli` and the five lifecycle crates do not exist.
Reconciling the map is a future ADR. Until then the table is the truth about
the code and the list is intent.

## Reuse contract (depend on, do NOT rebuild)

- **agent-mesh** (`"0.6"`, published): `Bus` (request / handle_requests /
  publish / subscribe), `SignedEnvelope`, `Recipient`, `UserKey` / `AgentKey` /
  `CertChain` / `AgentMetadata`, `Caveats` / `Scope` / `CountBound`.
- **agent-bridle-core** (`0.1.0`, **published**): `Tool` / `Gate` /
  `ToolContext` / `Registry` — the capability leash around worker tooling. The
  confined *shell* tool (`agent-bridle-tool-shell`) is blocked on the brush
  `CommandInterceptor` upstream hook; wyvern's worker-shell leash rides that same
  unlock chain (knowledge `BRIDLE_NEWT_ROADMAP.md`, track C1). Intended as a
  **seam** (see Security stance): absent under `--yolo`, default-on for any
  sortie with real authority.
- **Workers by protocol, never by crate.** No wyvern crate depends on newt,
  gilamonster or their published crates. A lower layer never depends on a
  richer one. The engine reaches a worker as a process behind the
  `SortieDispatcher` seam. `newt worker` over ACP/stdio is the first real
  worker (ADR-0005). A worker that announces the sortie capability over
  agent-mesh is the target (issue #46).
- **gix / git2**: bare-repo patch capture.

## Build gates (definition of done = the Fly gate)

The airframe flies early; persistence lands last.

- **Crawl** — charter + crate-map ADR + workspace scaffold; `cargo check` green.
- **Walk** — wire/airspace/hangar/flight scaffolds + `Arbiter` trait; one
  `TaskRequest` over agent-mesh → one real worker → one `TaskReply` → a single
  voter grades the patch. ADR-0005 flies this loop over ACP/stdio to a
  `newt worker`. The agent-mesh leg is issue #46.
- **Run** — scramble/scorecard/cli + multi-voter quorum; three pilots compete,
  quorum reaches consensus, scorecard records it; empty-diff scrubbed; bare repo
  holds all rungs.
- **Fly** — the lifecycle layer (context/supervisor/mailbox/attach/registry),
  multi-round refinement, splash policy, durable scorecard.

## State of the code

Accurate as of 2026-12-17, and stated plainly because the charter reads as
though more were already true:

- wyvern depends on none of agent-mesh, agent-bridle, newt or gilamonster.
- Six crates ship. Three of them (`wire`, `flight`, `hangar`) appear in the
  twelve-crate target map.
- The `agent-bridle` `Gate` seam described under Security stance is not wired.
- The reuse contract names `agent-bridle-core 0.1.0`. The agent-bridle
  workspace is at 0.8.0-rc.5.

Those are gaps to close, not facts to cite.

## Relationship to the Gilamonster agent line

wyvern is the base **chassis** for coordinated sorties — the smallest thing that
flies. It is a floor others build on, not an end state. "Lightweight" means
*sharp and headless*, never *simple*:

- **newt-agent ⊇ wyvern-agent.** The ordering is about capability:
  `wyvern ≤ newt ≤ gilamonster`. wyvern is the smaller base and newt is rebuilt
  on it. Most of wyvern's own implementation is expected to be flown by
  `newt worker` sorties — wyvern building wyvern, dogfood all the way down.
- **gilamonster-agent** is the full monster chassis — larger and more complex
  than hermes-agent — assembled from the published crates of newt + wyvern +
  agent-mesh + agent-bridle.
- **Other agents are specializations** of the monster chassis, trimmed and tuned
  for one job (e.g. monitor-agent).

`newt-agent:docs/decisions/agent_line_architecture.md` is the canonical
statement of how the three agents relate, including the compile-time dependency
graph. On runtime roles ADR-0006 is newer than that document, and a matching
amendment there is owed.

Because the implementation is meant to be flown by smaller local models, the
work is decomposed into **small, single-goal issues** — ideally one focused Rust
source file per issue — each linked back to this charter.

## The strange loop — our unique contribution

`SOUL.md → system prompt → prompt → action` is just enough to be useful. The
real value appears when we close it into a **strange loop** (a term of art): the
action feeds back into an artifact — the journal, and ultimately the SOUL — and
that altered artifact changes the next action. The agent's record of being edits
the agent. Recursive self-alteration, grounded in preserved context, is the
selfhood we are after.

This is our distinct spin. Most open-source agents are stateless harnesses over
an LLM — they do not accumulate a self. wyvern's persistence layer exists to
*close this loop*: the journal is not merely durability, it is the substrate of
a self that changes over time. Follows directly from the core thesis.

## How we'll know we're on the right track

North star: stand up **k8s wings and flights** of wyvern whose pilots carry
**roles and mission histories**, where the Dragon-Rider selects a pilot for a
sortie **based on what that pilot has proven good at** — never its provider,
never a static config (tenet 1). When the scorecard (proven competence) and the
mission history (the record of being) together drive selection, the *fleet* is
running the strange loop: histories shape selection, selection shapes outcomes,
outcomes update histories. That is the signal the core thesis has become
operational at fleet scale.

## Decision record

- **ADR-0001** — [worker as persistent conversational context](decisions/0001-worker-as-persistent-conversational-context.md)
  (the persistence lifecycle this charter's Fly layer realizes).
- **ADR-0002** — [crate map](decisions/0002-crate-map.md).
- **ADR-0003** — [the barest tool surface and MCP for everything else](decisions/0003-barest-tools-and-mcp.md).
- **ADR-0004** — [`--yolo` delegates containment to the container](decisions/0004-yolo-mode-container-containment.md).
- **ADR-0005** — [the Walk gate: one graded sortie, end to end](decisions/0005-walk-gate.md)
  (lands with PR #61).
- **ADR-0006** — [roles are composable](decisions/0006-roles-are-composable.md).

## Amendment log

### 2026-08-17: absorption direction and the dependency rule

Source: `newt-agent:docs/decisions/agent_line_architecture.md` (newt-agent PR
#1753, merged 2026-08-18).

| Original (2026-06-04) | Amended to | In force? |
|---|---|---|
| "newt is a superset of wyvern by default: as newt grows it builds the wyvern airframe *into itself*." | The capability ordering `wyvern ≤ newt ≤ gilamonster` stands. Absorption runs the other way: wyvern is the smaller base and newt is rebuilt on it. | Yes |
| Reuse contract: the worker is `newt worker`; reuse `newt-eval` and `newt-core`. | wyvern takes no dependency on newt or gilamonster. | Yes, as a rule about crates. See 2026-12-17. |
| "we do **not** want to slow newt down; we want a *separate*, deliberately light agent." | wyvern stays light. It is no longer separate, since newt is rebuilt on it. | Yes |
| Roles table: the Desk (dispatcher) is wyvern and the Pilot (worker) is a `newt worker` process. | The roles invert. wyvern is the dispatched worker. | No. Replaced 2026-12-17. |
| Crate map: `wyvern-hangar` launches and supervises `newt worker` processes; `wyvern-scramble` is "the Desk's dispatch engine". | Superseded with the Roles table. | No. Replaced 2026-12-17. |

### 2026-12-17: composable roles, barest tools, container containment

| Change | Record |
|---|---|
| Dispatcher and worker are roles, not binaries. wyvern is both the worker chassis and the sortie engine. | ADR-0006 |
| The dependency rule is a rule about crates. Workers are reached by protocol behind `SortieDispatcher`. | ADR-0006 |
| "The Desk" is retired for Dragon-Rider, the name the code uses. | ADR-0006 |
| Four built-in tools. Everything else is MCP. | ADR-0003 |
| `--yolo` does no path checks. The container is the boundary. `Confined` is hygiene. | ADR-0004 |
| The Walk gate flies a real `newt worker` over ACP/stdio. | ADR-0005 |

Unchanged since ratification and still binding: headless-only, patch-not-prose,
no vendor code, `yolo ⇒ hermetic`, capabilities over vendor identity, and the
seven tenets.

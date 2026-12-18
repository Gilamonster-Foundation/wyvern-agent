# ADR-0005 — The Walk gate: one graded sortie, end to end

**Status:** accepted · 2026-12-17
**Issue:** [#24](https://github.com/Gilamonster-Foundation/wyvern-agent/issues/24)
**Build gate:** Walk

## Decision by operator: the dispatcher stays (Road A)

The 2026-08-17 charter amendment (supersession notice) inverts the role
direction — wyvern as the dispatched worker, no dependency on newt or
gilamonster — which on a literal reading supersedes the dispatcher direction
of issue #24 that this ADR proves.

**By operator decision of 2026-12-17, this ADR proceeds with the #24
dispatcher.** The reconciliation:

- Wyvern takes **no crate dependency** on newt or gilamonster (this work adds
  none, and must keep it that way).
- The worker is reached through the **`SortieDispatcher`/`AcpClient` seam**.
  `newt worker` over ACP/stdio is **one runtime worker** behind that seam —
  named by binary, never linked.
- The charter, README and ADR-0002 are amended to match in the companion
  docs PR ([#62](https://github.com/Gilamonster-Foundation/wyvern-agent/pull/62)),
  which also lands [ADR-0006 — roles are composable](0006-roles-are-composable.md):
  the dispatcher/worker roles compose at runtime and do not require the
  crate-level dependency the supersession notice barred.

This ADR therefore stands as the Walk-gate proof for the #24 direction, with
the seam discipline above as the boundary condition.

## Context

The charter's build gates walk Crawl → Walk → Run → Fly. The **Walk** gate is
the first gate that requires a *real* loop: one `TaskRequest` over the wire to a
worker, one reply back, and a single voter grading the worker's **patch** — not
prose. Until now the dispatch and grading seams shipped only deterministic stubs
(`StubDispatcher`, `ScriptedGrader`), so the engine could be driven end-to-end
but no real worker had ever flown a sortie through it.

This ADR records the Walk-gate proof: the seams, the real worker path, and the
tests that close the gate.

## Decision

### The two load-bearing seams

1. **`WorkerDispatcher`** (`crates/wyvern-agent/src/walk.rs`) implements the
   `SortieDispatcher` trait over a **real `newt worker`** subprocess. It speaks
   the Agent Client Protocol (ACP) over stdio — newline-delimited JSON-RPC 2.0:

   ```text
   initialize        → handshake (protocolVersion, capabilities)
   new_session       → bind a session to the sortie workspace
   set_session_model → (optional) model override
   prompt            → one inference turn; worker edits files, server
                       captures the post-turn git diff
   ```

   The worker **only edits files**; it never `git add`/`commit`/`push`. The
   captured diff is the candidate. The ACP client is itself a seam
   (`AcpClient`), so the dispatcher can be driven by a scripted fake in tests
   (no worker process, no inference backend) while `StdioAcpClient` drives a
   real `newt worker`.

2. **`SingleVoterArbiter`** (`crates/wyvern-agent/src/walk.rs`) grades a
   debrief's **patch** into a `Verdict`. The grading policy is injectable
   (`GradingPolicy`): `AdditivePatchPolicy` is the deterministic reference
   (passes when the diff contains an added line); a real model voter or
   patch-linter drops in behind the same seam. The voter is **patch-first** —
   it inspects the diff, never the context prose.

### Patch, not prose; empty diff is a crash

Per the charter tenets:

- The arbiter grades the **diff**, never a summary. `SingleVoterArbiter::verdict`
  reads `debrief.diff()` only.
- **An empty diff is a crash, not a candidate.** `SortieDebrief::new` rejects
  empty/whitespace-only diffs at construction (`WireError::EmptyDiff`), and
  `WorkerDispatcher::scramble` surfaces an empty worker reply as
  `DispatchError::Empty` — the ride aborts, nothing is parked or graded.
- The single voter refuses to grade vapor: a whitespace-only diff would be a
  `BingoAbort` (defense-in-depth; construction already rejects it).

### Vendor-free

The dispatcher names the worker binary (`newt`), never a model or provider. The
`GradingPolicy` seam names no vendor. Workers are reached by capability (the
`agent-bridle` `Caveats` they satisfy), never by API provider — the charter's
clean test (`no_vendor` guard) passes on this code.

### Confinement posture (ADR-0004)

The worker edits inside a workspace the dispatcher owns. Real deployments supply
containment (a container — OpenShell or equivalent — a VM, or a cage). The
dispatcher does not pretend to enforce what the container enforces.

## The proof (tests)

`crates/wyvern-agent/tests/walk_gate.rs` — the integration proof:

| Test | What it proves |
|---|---|
| `walk_gate_one_graded_sortie_end_to_end` | One request → one worker → one graded debrief → a **splashed** flight; the candidate is parked in the hangar and retrievable by its content-addressed sortie id. |
| `walk_gate_empty_diff_is_a_crash` | A worker returning no candidate is surfaced as `RideError::Dispatch(DispatchError::Empty(EmptyDiff))`; nothing is parked or graded. |
| `walk_gate_arbiter_refuses_vapor` | The single voter grades a real patch and never bingoes a valid candidate. |

`crates/wyvern-agent/src/walk.rs` — unit proofs of the seams:

- `worker_dispatcher_produces_a_debrief` — the dispatcher turns a worker reply
  into a debrief.
- `empty_diff_worker_is_a_crash` — an empty worker reply is a crash.
- `single_voter_passes_an_additive_patch` / `..._fails_a_patch_without_additions`
  — the patch-first grading policy.
- `scripted_policy_drives_a_full_walk` — one graded round advances a
  single-phase flight to splash.

## Real-worker note

The integration test drives the dispatcher through the `AcpClient` seam with a
deterministic fake, proving the **engine** path (request → debrief → verdict →
splash) end to end without a built `newt` binary or a configured inference
backend. The real-worker path is the same code with `StdioAcpClient` plugged in;
the seam is what makes that swap mechanical. Running a real `newt worker` sortie
end-to-end is the operator's deployment step (it needs the `newt` binary and a
local inference backend on `PATH`).

## Acceptance (issue #24)

- [ ] end-to-end test runs a **real `newt worker`**: one `TaskRequest` → one
      worker → one `TaskReply`, graded → splashed.
      (The engine path is proved end to end through the `AcpClient` seam with
      a deterministic fake; the real-`newt-worker` run needs the binary + a
      local inference backend and is the operator's deployment step. Tracked
      as a follow-up on #24.)
- [x] produces a verdict from a patch (`SingleVoterArbiter`, patch-first)
- [x] documented as the Walk-gate proof (this ADR)
- [x] workers edit files only (patch, not prose); empty diff is a crash
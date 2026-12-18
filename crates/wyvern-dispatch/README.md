# wyvern-dispatch

The **dispatch seam**: how the Dragon-Rider scrambles a sortie to a
worker and collects its debrief.

- `SortieDispatcher` (async trait) — `scramble(&SortieRequest) ->
  Result<SortieDebrief, DispatchError>`. The load-bearing seam.
- `StubDispatcher` — a deterministic, offline stand-in. Synthesizes a
  debrief from the request (same request → same debrief); `::empty()`
  emits an empty diff to exercise the empty-diff-is-a-crash path.

## The real implementation (deferred)

Behind this trait, the real dispatcher:

- reaches workers as **processes, by protocol**, never as linked crates
  (ADR-0006). Over `agent-mesh`, the `SortieRequest`/`SortieDebrief`
  payloads ride inside a `SignedEnvelope` (wyvern invents no wire-crypto).
  A `newt worker` over ACP/stdio is the first real worker (ADR-0005);
- leashes each worker with **`agent-bridle` `Caveats`** — only the
  capabilities the sortie needs, never ambient authority. Pilots are
  selected by the `Caveats` they satisfy, **never** by API provider.

Neither dependency is wired in the scaffold (no network in tests, lean
build) — trait + stub only.

# ADR-0004: The Sandbox Is Not a Boundary — `--yolo` Delegates Containment to the Container

> **Status:** Accepted
> **Date:** 2026-12-17
> **Repo:** `Gilamonster-Foundation/wyvern-agent`
> **Amends:** [ADR-0003](0003-barest-tools-and-mcp.md) — the confinement
> section of the core four. The four-tool surface is unchanged; what
> changes is what confinement *is*.

## TL;DR

In-process path confinement is **not a security boundary**. Wyvern's
lexical sandbox never claimed to be one (it does not close symlink
escapes), and treating it as one was false comfort. From now on:

- **`--yolo` mode** (the intended production posture): the core four do
  *zero* path checking. Tools act on the ambient filesystem and shell.
  Containment is the deployment's job — run the agent inside a container
  (OpenShell or equivalent), a VM, or a network-policy cage. The chassis
  refuses to pretend it enforces what the container enforces better.
- **`Confined` mode** (the default when no container is present): the
  lexical root check stays, but it is reframed as *hygiene* — a guard
  against a model wandering into the wrong directory by accident — not
  as a security control. It is deliberately the simplest possible
  implementation: join, normalize, `starts_with`. That is all.

## Motivation

The operator's framing, verbatim: *"a `--yolo` mode in this agent means
NO sandbox … and we rely on the OpenShell or other container."*

Three facts make the lexical sandbox the wrong thing to own:

1. **It was never sound.** Lexical resolution does not close symlink
   escapes (ADR-0003 documented this). A control that is bypassable by
   one `ln -s` is not a control; it is a speed bump that invites
   overtrust.
2. **The real boundary is external.** A container runtime, VM, or
   namespace cage is a kernel-enforced boundary. An in-process path
   check cannot be stronger than that, and duplicating it in userspace
   only creates a second, weaker, unenforced copy of it.
3. **Every check is prompt and maintenance surface.** The wyvern
   charter's whole thesis is refusing weight. A confinement layer that
   is neither sound nor load-bearing is pure weight.

## Decision

### 1. Two modes, one enum

`wyvern-tools` replaces `Sandbox` with `Mode`:

| Mode | Path handling | Containment |
|------|---------------|-------------|
| `Mode::Confined(root)` | Paths resolve against `root`; lexical escapes rejected before I/O. Hygiene only. | None (or whatever the deployment adds). |
| `Mode::Yolo` | No checks. Paths are used as given; the OS resolves them against the process context. | The deployment's: container, VM, cage. |

`wyvern-agent` exposes the choice as `--yolo`. Without the flag the
agent runs `Confined` (hygiene default); with it, every core tool runs
bare.

### 2. The confined check is deliberately minimal

`Confined` mode keeps exactly one rule — a path, normalized lexically,
must start with the root — and nothing else. No canonicalization, no
caveat machinery, no policy layer. When `agent-bridle` lands and a real
enforcement home exists, that is where a *sound* check would go, if a
sound check is wanted at all; until then this crate does not pretend.

### 3. ADR-0003 is amended, not overturned

The core four, the `Tool` seam, and "everything else is MCP" all stand.
ADR-0003's confinement language ("confined to the sandbox root") is
re-read as *hygiene in Confined mode, absent in Yolo mode*. ADR-0003's
known-limitation note is superseded by this ADR.

## Consequences

- **Positive:** the chassis gets lighter; the security story becomes
  honest ("the container is the boundary"); `--yolo` is one flag with
  one meaning.
- **Positive:** deployments that want real confinement get it from
  kernel-enforced runtimes instead of a userspace imitation.
- **Negative:** a `--yolo` deployment *must* provide its own boundary;
  running it on a bare host is the operator's choice, and the agent will
  not warn them twice. This is accepted and stated in the ADR.
- **Neutral:** `Mode::Confined` remains available for dev and for
  operators without a container runtime, clearly labeled as hygiene.

## Alternatives considered

- **Keep and harden the lexical sandbox** (canonicalize, follow symlinks
  safely). Rejected: hardening a userspace imitation of a container is
  the wrong investment; the container is already there.
- **Remove confinement entirely, no modes.** Rejected: the hygiene check
  is three lines and catches honest model mistakes; keeping it costs
  nothing and keeps `cargo run` demos safe by default.
- **Make `--yolo` the default.** Rejected for now: the default should be
  the safe-by-accident posture; flipping the default is a deployment
  decision, not a chassis one.
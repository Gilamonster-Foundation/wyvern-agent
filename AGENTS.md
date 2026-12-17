# AGENTS.md — guidance for future agents working in this repo

## Commit attribution is mandatory

Every commit made by an agent in this repository **must** carry attribution
trailers. Do not compose them from memory — copy the exact block from the
harness's commit review output (the lines it prints, plus the `Harness:` line),
which for the current harness looks like:

```text
Co-authored-by: <model-name> (v<version> <12-char-build>) <309460085+newt-agent@users.noreply.github.com>
Co-authored-by: <operator-name> <operator-email>
Harness: newt-agent v<version> (<12-char-build>) | Model: <model-name> | Operator: <operator>
```

Rules:

- **Never invent an author identity.** The model line's version and build hash
  come verbatim from the review's `Harness:` line (e.g. `newt-agent v0.9.0
  (b7092db2ab77)` → `(v0.9.0 b7092db2ab77)`). No harness name inside the
  parentheses, no bare short hash.
- If the commit lands **unstamped** (attribution broker disabled, e.g.
  `--yolo`/`--disable-ocap` sessions), append the block above as the final
  lines of the commit message before pushing.
- Brokered commits are stamped automatically; verify the stamped trailer block
  matches the ledger rather than hand-editing it.
- **Check before you push**: `git log --format='%B' -1` on each new commit
  should end with the `Co-authored-by:` model line, the operator line, and the
  `Harness:` line. If it doesn't, amend before force-pushing or pushing.

## Why this matters

This repo hosts multi-agent work where provenance is the audit trail. A commit
without attribution is indistinguishable from human work and breaks the
ledger that tracks which model/harness/operator pair produced which change.
Historical commits merged without trailers are a known gap; do not repeat it.

## Conventions reminder

- One cohesive change per commit; commit, then move on. Never accumulate
  uncommitted edits across steps.
- Feature branches + PRs, titled per the change (see ADRs in
  `docs/decisions/` for the decision record of each direction change).
- Force-pushes require operator approval; they rewrite PR commits and
  diverge from the remote.
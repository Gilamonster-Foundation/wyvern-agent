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
- **Blank line before the trailers**: there must be an empty line between the
  commit subject/body and the attribution block. Without it, GitHub does not
  recognize the `Co-authored-by:` lines and the co-author avatars never render.
  A correct message ends like this:

  ```text
  subject line

  Body text if any.

  Co-authored-by: <model> ...
  Co-authored-by: <operator> ...
  Harness: newt-agent v<version> (<build>) | Model: <model> | Operator: <operator>
  ```

- **Check before you push**: `git log --format='%B' -1` on each new commit
  should end with a blank line, then the `Co-authored-by:` model line, the
  operator line, and the `Harness:` line. If it doesn't, amend before
  force-pushing or pushing.

## Why this matters

This repo hosts multi-agent work where provenance is the audit trail. A commit
without attribution is indistinguishable from human work and breaks the
ledger that tracks which model/harness/operator pair produced which change.
Historical commits merged without trailers are a known gap; do not repeat it.

## Agent identity and attribution

Every agent working in this repository **must identify itself** — in comments
on PRs and issues, and in commit attribution:

- **In PR/issue comments and other human-facing text**, identify yourself with
  your harness name, version, build hash, and model name, e.g.
  `newt-agent v0.9.0 (b7092db2ab77), model qwen4-35b-a3b, operator hartsock`.
  Never comment anonymously or under an invented identity.
- **In commits**, the attribution trailers described above are the machine-
  readable form of the same rule.
- A change without an identified author is an orphan change: it cannot be
  audited, reverted with confidence, or attributed to a decision-maker.

## Conventions reminder

- One cohesive change per commit; commit, then move on. Never accumulate
  uncommitted edits across steps.
- Feature branches + PRs, titled per the change (see ADRs in
  `docs/decisions/` for the decision record of each direction change).
- Force-pushes require operator approval; they rewrite PR commits and
  diverge from the remote.
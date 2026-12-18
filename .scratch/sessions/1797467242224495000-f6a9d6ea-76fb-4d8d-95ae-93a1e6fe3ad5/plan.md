# Session plan: yolo mode, sandbox removed (feat/yolo-no-sandbox)

- [x] Branch feat/yolo-no-sandbox from 8ebaf75 (merge of #55; note: #55 merged onto docs/supersede-roles-and-absorption tip, main NOT fast-forwarded)
- [x] 1. ADR-0004 docs/decisions/0004-yolo-mode-container-containment.md + ADR-0003 amended (commit 6a6cb9d)
- [x] 2. wyvern-tools: Sandbox deleted -> Mode::Confined(root)/Mode::Yolo in src/mode.rs; core tools take Mode; 34 tests green (commit ec792c7)
- [x] 3. wyvern-agent: --yolo flag in main.rs, Mode::confined default; lib.rs test updated (commit 8e8c546)
- [x] 4. Gate: cargo check --workspace --all-targets green; cargo test --workspace green; demo flies both postures
- [x] 5. Pushed; PR #56 opened against docs/supersede-roles-and-absorption (base note in PR body)

## Notes
- Selected source crates/wyvern-tools/src/sandbox.rs: DELETED by this task per operator instruction
  (replaced by src/mode.rs). Reconciliation: diff intentionally removes the pinned source.
- ToolError::OutsideSandbox kept as the hygiene-error name (Confined mode only).
- exec cwd: Confined resolves through mode; Yolo uses path as given; None = process cwd.
- Operator steer verbatim: "--yolo mode in this agent means NO sandbox ... rely on the OpenShell or other container."
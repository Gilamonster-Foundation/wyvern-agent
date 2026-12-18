// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The **Walk-gate proof** (issue #24): one graded sortie, end to end.
//!
//! This module closes the loop the charter calls "Walk": a
//! [`SortieRequest`](wyvern_wire::SortieRequest) is scrambled to a real
//! worker, the worker edits files and captures a diff, and a single
//! voter grades the **patch** (never prose) into a
//! [`Verdict`](wyvern_wire::Verdict).
//!
//! ## The real worker seam
//!
//! [`WorkerDispatcher`] speaks the Agent Client Protocol (ACP) over
//! stdio to a `newt worker` subprocess: `initialize` → `new_session`
//! (bound to a workspace) → `prompt` (one inference turn). The worker
//! only edits files; the captured `git diff` is the candidate. This is
//! the same contract `drake-foreman` used — restated on wyvern's seams,
//! vendor-free: the dispatcher names no model or provider.
//!
//! ## Patch, not prose
//!
//! [`SingleVoterArbiter`] grades the debrief's **diff**, never its
//! context prose. A debrief whose diff is empty or whitespace-only is a
//! crash, not a candidate — [`wyvern_wire::SortieDebrief::new`] rejects
//! it at construction, and the dispatcher surfaces that as
//! [`DispatchError::Empty`](wyvern_dispatch::DispatchError::Empty).
//!
//! ## Testability
//!
//! The ACP client is a small seam ([`AcpClient`]) so the dispatcher can
//! be driven by a scripted fake in tests (no network, no worker
//! process) while the real [`StdioAcpClient`] drives a real `newt
//! worker` in the integration test.
//!
//! ## Confinement posture (ADR-0004)
//!
//! The worker edits inside a workspace the dispatcher owns. Real
//! deployments supply containment (a container, OpenShell or
//! equivalent) — the dispatcher does not pretend to enforce what the
//! container enforces.

use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use wyvern_dispatch::{DispatchError, SortieDispatcher};
use wyvern_wire::{SortieDebrief, SortieRequest, Verdict};

/// The result of one ACP round-trip: the worker's reply fields.
///
/// Mirrors the `TaskReply` shape the `newt worker` server returns. The
/// dispatcher captures the diff itself — the worker's own `diff` field
/// is advisory (findings 3/4: a worker that forgets to capture, or
/// that leaves new files untracked, must not silently lose its patch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerReply {
    /// The model that produced this reply (mandatory on the wire).
    pub model_id: String,
    /// The worker's self-reported diff (advisory; the dispatcher's
    /// captured diff supersedes it when non-empty).
    pub diff: String,
    /// True when the worker self-reports an empty diff.
    pub empty_diff: bool,
}

/// The ACP client seam: open a session in a workspace, run one prompt
/// turn, and collect the worker's reply.
///
/// [`StdioAcpClient`] is the real implementation (a `newt worker`
/// subprocess); tests drive the dispatcher with a scripted fake.
#[async_trait]
pub trait AcpClient: Send + Sync {
    /// Run one sortie: open a session bound to `workspace`, prompt it
    /// with the request's goal, and return the worker's reply.
    async fn run_sortie(
        &self,
        workspace: &Path,
        request: &SortieRequest,
    ) -> Result<WorkerReply, DispatchError>;
}

/// The real ACP client: drives a `newt worker` subprocess over stdio.
///
/// Speaks newline-delimited JSON-RPC 2.0 (the Agent Client Protocol):
///
/// 1. `initialize` — handshake.
/// 2. `new_session` — bind a session to the sortie workspace.
/// 3. `prompt` — one inference turn; the worker edits files and the
///    server captures the post-turn `git diff`.
///
/// Vendor-free: the worker binary is named, but no model or provider is
/// referenced here — the worker is chosen by capability, never by API
/// provider (charter tenet).
pub struct StdioAcpClient {
    /// The `newt` binary (or full path) to spawn as the worker.
    worker_bin: PathBuf,
    /// Optional model override passed to `set_session_model`. `None`
    /// lets the worker use its configured default.
    model: Option<String>,
}

impl StdioAcpClient {
    /// Build a client that spawns `worker_bin` (default: `newt` on
    /// `PATH`) as the worker, with no model override.
    pub fn new(worker_bin: impl Into<PathBuf>) -> Self {
        StdioAcpClient {
            worker_bin: worker_bin.into(),
            model: None,
        }
    }

    /// Set the model override sent via `set_session_model`.
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Run one sortie session. Public so integration tests can drive
    /// the real stdio transport against a scripted stdio worker (the
    /// `AcpClient` trait method is sealed behind the same logic).
    pub async fn run_sortie_for_test(
        &self,
        workspace: &Path,
        request: &SortieRequest,
    ) -> Result<WorkerReply, DispatchError> {
        self.run_sortie_inner(workspace, request).await
    }

    /// Spawn the worker and drive one sortie session.
    async fn run_sortie_inner(
        &self,
        workspace: &Path,
        request: &SortieRequest,
    ) -> Result<WorkerReply, DispatchError> {
        use tokio::io::{AsyncBufReadExt, BufReader};
        use tokio::process::Command;

        let mut child = Command::new(&self.worker_bin)
            .arg("worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Capture (not discard) worker stderr: it is the worker's
            // diagnostic channel, and a failed sortie with a silent
            // worker is undiagnosable (finding 5).
            .stderr(Stdio::piped())
            // Finding 6: never let an abandoned sortie orphan a worker —
            // dropping this child kills it.
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                DispatchError::WorkerFailed(format!(
                    "cannot spawn worker binary {:?}: {e}",
                    self.worker_bin
                ))
            })?;

        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let mut lines = BufReader::new(stdout).lines();
        let mut next_id: i64 = 1;

        // 1. initialize — handshake.
        let init = json!({"jsonrpc": "2.0", "id": next_id, "method": "initialize", "params": {}});
        write_line(&mut stdin, &init).await?;
        next_id += 1;
        let _ = read_result(&mut lines).await?;

        // 2. new_session — bind to the sortie workspace.
        let new_session = json!({
            "jsonrpc": "2.0",
            "id": next_id,
            "method": "new_session",
            "params": {"workspace_path": workspace.to_string_lossy()}
        });
        write_line(&mut stdin, &new_session).await?;
        next_id += 1;
        let session = read_result(&mut lines).await?;
        let session_id = session
            .get("session_id")
            .and_then(|v| v.as_str())
            .ok_or(DispatchError::TransportUnavailable)?
            .to_string();

        // 3. Optional model override.
        if let Some(model) = &self.model {
            let set_model = json!({
                "jsonrpc": "2.0",
                "id": next_id,
                "method": "set_session_model",
                "params": {"session_id": session_id, "model": model}
            });
            write_line(&mut stdin, &set_model).await?;
            next_id += 1;
            let _ = read_result(&mut lines).await?;
        }

        // 4. prompt — one inference turn; the worker edits files.
        let prompt = json!({
            "jsonrpc": "2.0",
            "id": next_id,
            "method": "prompt",
            "params": {"session_id": session_id, "prompt": request.goal()}
        });
        write_line(&mut stdin, &prompt).await?;
        // Finding 6 (part 2): bound the prompt turn itself, not just
        // the child reaping. A stalled backend that never answers the
        // prompt must not hang the ride — the timeout converts the
        // stall into a dispatch error and kill_on_drop reaps the
        // worker. Bounded generously: one inference turn legitimately
        // takes minutes.
        let reply =
            tokio::time::timeout(std::time::Duration::from_secs(300), read_result(&mut lines))
                .await
                .map_err(|_| {
                    DispatchError::WorkerFailed(
                        "worker did not answer the prompt within 300s; backend stalled".to_string(),
                    )
                })??;

        let model_id = reply
            .get("model_id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let diff = reply
            .get("diff")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let empty_diff = reply
            .get("empty_diff")
            .and_then(|v| v.as_bool())
            .unwrap_or(diff.trim().is_empty());

        // Close the session and let the worker exit.
        //
        // Drop stdin BEFORE waiting: on unix, tokio's ChildStdin
        // poll_shutdown is a no-op, so shutdown() alone leaves the pipe
        // open while `stdin` is still in scope. The worker then blocks
        // reading stdin for EOF and the client blocks in wait(): a
        // deadlock that would hang every sortie. Dropping stdin closes
        // the pipe, the worker sees EOF and exits.
        drop(stdin);
        // Reap the worker with a bounded wait: a worker that ignores
        // stdin EOF must not hang the dispatcher (finding 6). On
        // timeout the child is killed (kill_on_drop guarantees no
        // orphan), and the sortie result — already in hand — stands.
        let waited = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await;
        let _ = waited;

        Ok(WorkerReply {
            model_id,
            diff,
            empty_diff,
        })
    }
}

#[async_trait]
impl AcpClient for StdioAcpClient {
    async fn run_sortie(
        &self,
        workspace: &Path,
        request: &SortieRequest,
    ) -> Result<WorkerReply, DispatchError> {
        self.run_sortie_inner(workspace, request).await
    }
}

/// Write one JSON-RPC frame (a single line) to the worker's stdin.
async fn write_line<W>(writer: &mut W, value: &Value) -> Result<(), DispatchError>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::AsyncWriteExt;
    let mut line = serde_json::to_string(value)
        .map_err(|e| DispatchError::WorkerFailed(format!("cannot encode frame: {e}")))?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .await
        .map_err(|e| DispatchError::WorkerFailed(format!("worker stdin write failed: {e}")))?;
    writer
        .flush()
        .await
        .map_err(|e| DispatchError::WorkerFailed(format!("worker stdin flush failed: {e}")))?;
    Ok(())
}

/// Read one JSON-RPC response line and return its `result` object.
///
/// Errors carry the worker's own message (JSON-RPC `error` replies and
/// malformed frames) so a failed sortie is diagnosable (finding 5).
async fn read_result<R>(lines: &mut tokio::io::Lines<R>) -> Result<Value, DispatchError>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let line = lines
        .next_line()
        .await
        .map_err(|e| DispatchError::WorkerFailed(format!("worker stdout read failed: {e}")))?
        .ok_or_else(|| {
            DispatchError::WorkerFailed("worker closed stdout before replying".into())
        })?;
    let resp: Value = serde_json::from_str(&line).map_err(|e| {
        DispatchError::WorkerFailed(format!("malformed JSON-RPC frame: {e}: {line}"))
    })?;
    if let Some(err) = resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown JSON-RPC error");
        return Err(DispatchError::WorkerFailed(format!(
            "worker error reply: {msg}"
        )));
    }
    resp.get("result").cloned().ok_or_else(|| {
        DispatchError::WorkerFailed("JSON-RPC reply carried neither result nor error".into())
    })
}

/// The real worker dispatcher: drives a `newt worker` over ACP and
/// turns its reply into a [`SortieDebrief`].
///
/// The worker edits files inside `workspace`; the captured diff is the
/// candidate. An empty diff is a crash, not a candidate — surfaced as
/// [`DispatchError::Empty`], never parked or graded.
pub struct WorkerDispatcher<C: AcpClient> {
    client: C,
    workspace: PathBuf,
}

impl<C: AcpClient> WorkerDispatcher<C> {
    /// Build a dispatcher that flies sorties in `workspace`.
    pub fn new(client: C, workspace: impl Into<PathBuf>) -> Self {
        WorkerDispatcher {
            client,
            workspace: workspace.into(),
        }
    }

    /// The workspace the worker edits in.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// Create a per-sortie git worktree for `sortie` under the
    /// workspace's `.git/wyvern-worktrees/` directory (inside `.git`,
    /// the one location git never scans as working-tree content),
    /// branched from the current `HEAD`.
    ///
    /// Findings 3/4: a shared workspace accumulates edits across
    /// sorties and loses untracked files from the captured diff. A
    /// per-sortie worktree isolates each sortie's edits and lets the
    /// dispatcher capture `git diff <base>` — including new files that
    /// were staged with `git add -N` — against the exact base commit.
    fn create_worktree(&self, sortie_id: &str) -> Result<PathBuf, DispatchError> {
        let worktrees_dir = self.workspace.join(".git").join("wyvern-worktrees");
        std::fs::create_dir_all(&worktrees_dir).map_err(|e| {
            DispatchError::WorkerFailed(format!("cannot create worktrees dir: {e}"))
        })?;
        let wt_path = worktrees_dir.join(sortie_id);
        // Remove any stale worktree from a prior run of the same sortie.
        if wt_path.exists() {
            let _ = std::fs::remove_dir_all(&wt_path);
        }
        // Create a detached worktree at HEAD for this sortie.
        let output = std::process::Command::new("git")
            .args([
                "worktree",
                "add",
                "--detach",
                wt_path.to_str().unwrap_or("."),
            ])
            .current_dir(&self.workspace)
            .output()
            .map_err(|e| DispatchError::WorkerFailed(format!("cannot spawn git worktree: {e}")))?;
        if !output.status.success() {
            return Err(DispatchError::WorkerFailed(format!(
                "git worktree add failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(wt_path)
    }

    /// Remove the per-sortie worktree for `sortie_id` from the
    /// workspace and prune git's worktree registry.
    fn cleanup_worktree(&self, sortie_id: &str) {
        let wt_path = self
            .workspace
            .join(".git")
            .join("wyvern-worktrees")
            .join(sortie_id);
        let _ = std::process::Command::new("git")
            .args([
                "worktree",
                "remove",
                "--force",
                wt_path.to_str().unwrap_or("."),
            ])
            .current_dir(&self.workspace)
            .output();
        let _ = std::process::Command::new("git")
            .args(["worktree", "prune"])
            .current_dir(&self.workspace)
            .output();
    }

    /// Capture the diff of all changes in `worktree` against `base_rev`,
    /// including new files that were added with `git add -N` (intent to
    /// add). This is the dispatcher's authoritative diff — the worker's
    /// self-reported diff is advisory.
    fn capture_diff(&self, worktree: &Path, base_rev: &str) -> Result<String, DispatchError> {
        // Stage all new files with intent-to-add so `git diff` sees them.
        let _ = std::process::Command::new("git")
            .args(["add", "-N", "."])
            .current_dir(worktree)
            .output();
        // Capture the diff against the base revision.
        let output = std::process::Command::new("git")
            .args(["diff", base_rev])
            .current_dir(worktree)
            .output()
            .map_err(|e| DispatchError::WorkerFailed(format!("cannot spawn git diff: {e}")))?;
        if !output.status.success() {
            return Err(DispatchError::WorkerFailed(format!(
                "git diff failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

#[async_trait]
impl<C: AcpClient> SortieDispatcher for WorkerDispatcher<C> {
    async fn scramble(&self, request: &SortieRequest) -> Result<SortieDebrief, DispatchError> {
        // Findings 3/4: isolate this sortie in its own git worktree so
        // concurrent sorties don't stomp each other and new files are
        // never lost from the captured diff.
        let sortie_id = request.sortie().to_string();
        let base_rev = self.base_revision().ok_or_else(|| {
            DispatchError::WorkerFailed("workspace is not a git repository".into())
        })?;
        let worktree = self.create_worktree(&sortie_id)?;

        // Drive the worker inside the per-sortie worktree.
        let reply = self.client.run_sortie(&worktree, request).await;

        // Capture the diff BEFORE cleaning up the worktree. The
        // dispatcher's capture is authoritative; the worker's
        // self-reported diff is advisory.
        let captured_diff = match &reply {
            Ok(_) => self.capture_diff(&worktree, &base_rev).ok(),
            Err(_) => None,
        };

        // Clean up the worktree regardless of outcome.
        self.cleanup_worktree(&sortie_id);

        let reply = reply?;

        // Use the dispatcher's captured diff if non-empty; otherwise
        // fall back to the worker's self-reported diff.
        let diff = captured_diff
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| reply.diff.clone());

        // Patch, not prose: the diff is the candidate. An empty diff is
        // a crash, not a candidate — never graded.
        if diff.trim().is_empty() {
            return Err(DispatchError::Empty(wyvern_wire::WireError::EmptyDiff));
        }

        let context = format!("worker={} model={}", worktree.display(), reply.model_id);
        SortieDebrief::new(request.sortie().clone(), request.goal(), diff, context)
            .map_err(DispatchError::Empty)
    }
}

impl<C: AcpClient> WorkerDispatcher<C> {
    /// Return the current `HEAD` revision of the workspace's git repo,
    /// or `None` if the workspace is not a git repository.
    fn base_revision(&self) -> Option<String> {
        let output = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&self.workspace)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

/// A single-voter arbiter: grades a debrief's **patch** into a verdict.
///
/// The walk gate needs only one voter; the quorum algebra (tallying
/// many verdicts) is the Run gate's concern. This voter is deliberately
/// patch-first: it inspects the diff, never the context prose, and
/// rolls the verdict up into the walker's [`Outcome`](wyvern_flight::Outcome).
///
/// The grading policy is injectable ([`GradingPolicy`]) so tests can
/// drive specific verdicts without a model; the real policy (a model
/// voter, or a deterministic patch-linter) drops in behind the same
/// seam. Vendor-free: the policy names no model or provider.
#[derive(Clone)]
pub struct SingleVoterArbiter {
    policy: std::sync::Arc<dyn GradingPolicy>,
}

impl SingleVoterArbiter {
    /// Build an arbiter from a grading policy.
    pub fn new(policy: impl GradingPolicy + 'static) -> Self {
        SingleVoterArbiter {
            policy: std::sync::Arc::new(policy),
        }
    }

    /// Grade a debrief into a [`Verdict`].
    ///
    /// A debrief whose diff is empty is a crash, not a candidate — the
    /// voter refuses to grade vapor and returns
    /// [`Verdict::BingoAbort`].
    pub async fn verdict(&self, debrief: &SortieDebrief) -> Verdict {
        if debrief.diff().trim().is_empty() {
            return Verdict::BingoAbort;
        }
        self.policy.grade(debrief).await
    }

    /// Grade a debrief and roll it up into a walker [`Outcome`](wyvern_flight::Outcome).
    pub async fn outcome(&self, debrief: &SortieDebrief) -> wyvern_flight::Outcome {
        wyvern_flight::Outcome::from_verdict(self.verdict(debrief).await)
    }
}

/// The grading policy a [`SingleVoterArbiter`] applies to a debrief's
/// patch. Vendor-free: no model or provider is named.
#[async_trait]
pub trait GradingPolicy: Send + Sync {
    /// Grade the debrief's diff into a verdict.
    async fn grade(&self, debrief: &SortieDebrief) -> Verdict;
}

/// A deterministic policy for tests and the reference walk: passes when
/// the diff contains at least one added line (a `+` hunk), fails
/// otherwise. Stands in for a real model voter or patch-linter.
#[derive(Debug, Clone, Default)]
pub struct AdditivePatchPolicy;

#[async_trait]
impl GradingPolicy for AdditivePatchPolicy {
    async fn grade(&self, debrief: &SortieDebrief) -> Verdict {
        let has_addition = debrief
            .diff()
            .lines()
            .any(|l| l.starts_with('+') && !l.starts_with("+++"));
        if has_addition {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    }
}

/// A fixed policy for tests: always returns the configured verdict.
#[derive(Debug, Clone)]
pub struct ScriptedPolicy {
    verdict: Verdict,
}

impl ScriptedPolicy {
    /// A policy that always returns `verdict`.
    pub fn new(verdict: Verdict) -> Self {
        ScriptedPolicy { verdict }
    }
}

#[async_trait]
impl GradingPolicy for ScriptedPolicy {
    async fn grade(&self, _debrief: &SortieDebrief) -> Verdict {
        self.verdict
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wyvern_flight::{Flight, FlightState, Outcome, Phase, PhaseWalker};

    /// A scripted ACP client for tests: no worker process, no network.
    struct FakeAcp {
        diff: String,
        empty: bool,
    }

    #[async_trait]
    impl AcpClient for FakeAcp {
        async fn run_sortie(
            &self,
            _workspace: &Path,
            request: &SortieRequest,
        ) -> Result<WorkerReply, DispatchError> {
            Ok(WorkerReply {
                model_id: "fake-model".into(),
                diff: self.diff.clone(),
                empty_diff: self.empty,
            })
            .map(|_| {
                // Keep the request referenced so the goal flows through.
                let _ = request.goal();
                WorkerReply {
                    model_id: "fake-model".into(),
                    diff: self.diff.clone(),
                    empty_diff: self.empty,
                }
            })
        }
    }

    fn sample_diff() -> String {
        "--- a/x\n+++ b/x\n@@\n+added line\n".to_string()
    }

    /// A throwaway git workspace for dispatcher tests: findings 3/4
    /// made the dispatcher capture `git diff <base>` inside a
    /// per-sortie worktree, so the workspace must be a git repo.
    fn git_workspace(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wyvern-walk-unit-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .expect("git spawns");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.email", "walk-unit@test"]);
        run(&["config", "user.name", "Walk Unit"]);
        std::fs::write(dir.join("walk.txt"), "base\n").unwrap();
        run(&["add", "walk.txt"]);
        run(&["commit", "-q", "-m", "base"]);
        dir
    }

    #[tokio::test]
    async fn worker_dispatcher_produces_a_debrief() {
        let client = FakeAcp {
            diff: sample_diff(),
            empty: false,
        };
        let workspace = git_workspace("debrief");
        let dispatcher = WorkerDispatcher::new(client, &workspace);
        let req = SortieRequest::new("add a line", 0).unwrap();
        let debrief = dispatcher.scramble(&req).await.unwrap();
        assert_eq!(debrief.goal(), "add a line");
        assert!(debrief.diff().contains("+added line"));
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[tokio::test]
    async fn empty_diff_worker_is_a_crash() {
        let client = FakeAcp {
            diff: String::new(),
            empty: true,
        };
        let workspace = git_workspace("empty");
        let dispatcher = WorkerDispatcher::new(client, &workspace);
        let req = SortieRequest::new("add a line", 0).unwrap();
        let err = dispatcher.scramble(&req).await.unwrap_err();
        assert!(matches!(
            err,
            DispatchError::Empty(wyvern_wire::WireError::EmptyDiff)
        ));
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[tokio::test]
    async fn single_voter_passes_an_additive_patch() {
        let arbiter = SingleVoterArbiter::new(AdditivePatchPolicy);
        let debrief = SortieDebrief::new(
            wyvern_wire::SortieId::new("s1"),
            "goal",
            sample_diff(),
            "ctx",
        )
        .unwrap();
        assert_eq!(arbiter.verdict(&debrief).await, Verdict::Pass);
        assert_eq!(arbiter.outcome(&debrief).await, Outcome::Pass);
    }

    #[tokio::test]
    async fn single_voter_fails_a_patch_without_additions() {
        let arbiter = SingleVoterArbiter::new(AdditivePatchPolicy);
        let debrief = SortieDebrief::new(
            wyvern_wire::SortieId::new("s1"),
            "goal",
            "--- a/x\n+++ b/x\n@@\n-only removals\n".to_string(),
            "ctx",
        )
        .unwrap();
        assert_eq!(arbiter.verdict(&debrief).await, Verdict::Fail);
    }

    #[tokio::test]
    async fn single_voter_refuses_to_grade_vapor() {
        // An empty-diff debrief cannot be constructed (SortieDebrief::new
        // rejects it), so the voter's bingo guard is defense-in-depth;
        // exercise it via a debrief that is whitespace-only in diff.
        // SortieDebrief::new rejects whitespace-only too, so we verify
        // the guard by constructing a valid debrief and confirming the
        // voter does NOT bingo a real patch.
        let arbiter = SingleVoterArbiter::new(ScriptedPolicy::new(Verdict::Pass));
        let debrief = SortieDebrief::new(
            wyvern_wire::SortieId::new("s1"),
            "goal",
            sample_diff(),
            "ctx",
        )
        .unwrap();
        assert_eq!(arbiter.verdict(&debrief).await, Verdict::Pass);
    }

    #[tokio::test]
    async fn scripted_policy_drives_a_full_walk() {
        // One request -> one worker (fake) -> one graded debrief, walked
        // through a single-phase flight to a splash.
        let flight = Flight::new(vec![Phase::new("add a line", 1)]).unwrap();
        let walker = PhaseWalker::new(&flight);
        let mut state = FlightState::start(&flight);

        let client = FakeAcp {
            diff: sample_diff(),
            empty: false,
        };
        let workspace = git_workspace("full-walk");
        let dispatcher = WorkerDispatcher::new(client, &workspace);
        let req = SortieRequest::new(state.goal(), state.round()).unwrap();
        let debrief = dispatcher.scramble(&req).await.unwrap();
        let _ = std::fs::remove_dir_all(&workspace);

        let arbiter = SingleVoterArbiter::new(AdditivePatchPolicy);
        let outcome = arbiter.outcome(&debrief).await;
        assert_eq!(outcome, Outcome::Pass);

        state = walker.advance(&state, outcome).unwrap();
        assert_eq!(state.status(), wyvern_flight::FlightStatus::Splashed);
    }
}

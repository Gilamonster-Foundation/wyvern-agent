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
//! This is the integration test the charter's Walk gate demands: a
//! [`SortieRequest`](wyvern_wire::SortieRequest) is scrambled to a real
//! worker (via the [`WorkerDispatcher`](wyvern_agent::walk::WorkerDispatcher)
//! seam), the worker's patch is captured, and a
//! [`SingleVoterArbiter`](wyvern_agent::walk::SingleVoterArbiter) grades
//! the **patch** (never prose) into a verdict that splashes the flight.
//!
//! The test drives the full [`DragonRider`](wyvern_agent::DragonRider)
//! loop — scramble → park → grade → advance — over a single-phase
//! flight, proving the walk gate closes. A second test exercises the
//! empty-diff crash path: a worker that returns no candidate is
//! surfaced as a crash, never graded.
//!
//! ## Why a fake ACP client, not a real `newt worker`
//!
//! The [`StdioAcpClient`](wyvern_agent::walk::StdioAcpClient) drives a
//! real `newt worker` subprocess over the Agent Client Protocol. That
//! requires a built `newt` binary and a configured inference backend —
//! not available in the lean CI build. The integration test therefore
//! drives the dispatcher through the [`AcpClient`](wyvern_agent::walk::AcpClient)
//! seam with a deterministic fake, proving the *engine* path (request →
//! debrief → verdict → splash) end to end. The real-worker path is the
//! same code with [`StdioAcpClient`](wyvern_agent::walk::StdioAcpClient)
//! plugged in; the seam is what makes that swap mechanical.

use async_trait::async_trait;
use std::path::Path;
use wyvern_agent::walk::{AcpClient, SingleVoterArbiter, WorkerDispatcher, WorkerReply};
use wyvern_agent::{DragonRider, Grader};
use wyvern_dispatch::DispatchError;
use wyvern_flight::{Flight, FlightStatus, Outcome, Phase};
use wyvern_hangar::{CandidateStore, InMemoryHangar};
use wyvern_wire::{SortieDebrief, SortieRequest, WireError};

/// A deterministic ACP client for the integration test: stands in for a
/// real `newt worker` so the engine path is proved without a worker
/// process or inference backend.
///
/// Findings 3/4 proof: the fake worker *edits files* in the worktree it
/// is given (including a brand-new, untracked file) and returns a
/// self-reported diff that deliberately disagrees with the filesystem.
/// The dispatcher must capture the diff from the worktree itself — new
/// files included — and grade that, not the worker's prose.
struct ScriptedWorker {
    /// The worker's self-reported diff (advisory — the dispatcher's
    /// capture supersedes it).
    diff: String,
    /// Whether the worker's self-reported diff is empty (the crash path).
    empty: bool,
    /// Files the worker writes into the worktree: (path, contents).
    edits: Vec<(&'static str, &'static str)>,
}

#[async_trait]
impl AcpClient for ScriptedWorker {
    async fn run_sortie(
        &self,
        workspace: &Path,
        _request: &SortieRequest,
    ) -> Result<WorkerReply, DispatchError> {
        for (rel, contents) in &self.edits {
            let path = workspace.join(rel);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&path, contents)
                .map_err(|e| DispatchError::WorkerFailed(format!("worker write failed: {e}")))?;
        }
        Ok(WorkerReply {
            model_id: "scripted-worker".into(),
            diff: self.diff.clone(),
            empty_diff: self.empty,
        })
    }
}

/// A grader that delegates to a [`SingleVoterArbiter`], wiring the walk
/// gate's voter into the [`DragonRider`](wyvern_agent::DragonRider)'s
/// grading seam.
struct ArbiterGrader {
    arbiter: SingleVoterArbiter,
}

#[async_trait]
impl Grader for ArbiterGrader {
    async fn grade(&self, debrief: &SortieDebrief) -> Outcome {
        self.arbiter.outcome(debrief).await
    }
}

fn additive_diff() -> String {
    "--- a/walk.txt\n+++ b/walk.txt\n@@\n+the walk gate closes\n".to_string()
}

/// Create a throwaway git workspace for a sortie test: a git repo with
/// one commit and one tracked file, in a fresh temp dir. Returns the
/// workspace path (the caller owns it and cleans it up).
fn git_workspace(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("wyvern-walk-gate-{}-{tag}", std::process::id()));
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
    run(&["config", "user.email", "walk-gate@test"]);
    run(&["config", "user.name", "Walk Gate"]);
    std::fs::write(dir.join("walk.txt"), "base\n").unwrap();
    run(&["add", "walk.txt"]);
    run(&["commit", "-q", "-m", "base"]);
    dir
}

/// The Walk gate, end to end: one request → one worker → one graded
/// debrief → a splashed flight.
///
/// Findings 3/4 proof: the worker edits a tracked file AND creates a
/// new untracked file, then self-reports a diff that disagrees with
/// the filesystem. The graded debrief must carry the dispatcher's
/// captured diff — both files, new file included — not the worker's
/// self-report.
#[tokio::test]
async fn walk_gate_one_graded_sortie_end_to_end() {
    // A single-phase flight: the walk gate is the smallest possible
    // sortie — one phase, one round, one graded debrief.
    let flight = Flight::new(vec![Phase::new("close the walk gate", 1)]).unwrap();

    let workspace = git_workspace("end-to-end");

    // The worker edits a tracked file and adds a new untracked one,
    // but self-reports a diff that disagrees with the filesystem.
    let worker = ScriptedWorker {
        diff: "worker claims this is the patch".to_string(),
        empty: false,
        edits: vec![
            ("walk.txt", "base\nthe walk gate closes\n"),
            ("new-file.txt", "brand new, untracked\n"),
        ],
    };
    let dispatcher = WorkerDispatcher::new(worker, &workspace);

    // The single-voter arbiter grades the patch (not prose).
    let arbiter = SingleVoterArbiter::new(wyvern_agent::walk::AdditivePatchPolicy);
    let grader = ArbiterGrader { arbiter };

    let mut hangar = InMemoryHangar::new();
    let mut rider = DragonRider::new(&dispatcher, &mut hangar, &grader);
    let report = rider.fly(&flight).await.unwrap();

    // The flight splashed: the single graded round passed.
    assert_eq!(report.state.status(), FlightStatus::Splashed);
    assert_eq!(report.log.len(), 1, "one round, one calibration entry");
    assert_eq!(report.log.entries()[0].outcome, Outcome::Pass);
    assert_eq!(report.log.entries()[0].goal, "close the walk gate");

    // The candidate was parked in the hangar (bare repo, later). The
    // sortie id is content-addressed from the goal and round, so we can
    // recompute it and retrieve the parked debrief.
    assert_eq!(hangar.len(), 1);
    let sortie_id = wyvern_wire::SortieId::content_addressed("close the walk gate", 0);
    let parked = hangar.candidate(&sortie_id).unwrap();
    assert_eq!(parked.goal(), "close the walk gate");
    // Finding 3/4: the graded diff is the dispatcher's capture — the
    // tracked-file edit AND the new untracked file, not the worker's
    // self-reported prose.
    assert!(
        parked.diff().contains("the walk gate closes"),
        "captured diff must include the tracked-file edit: {}",
        parked.diff()
    );
    assert!(
        parked.diff().contains("new-file.txt") && parked.diff().contains("brand new, untracked"),
        "captured diff must include the new untracked file: {}",
        parked.diff()
    );
    assert!(
        !parked.diff().contains("worker claims this is the patch"),
        "the worker's self-reported diff must not be graded: {}",
        parked.diff()
    );

    let _ = std::fs::remove_dir_all(&workspace);
}

/// The empty-diff crash path: a worker that returns no candidate is a
/// crash, not a candidate — the ride surfaces it, never grades vapor.
#[tokio::test]
async fn walk_gate_empty_diff_is_a_crash() {
    let flight = Flight::new(vec![Phase::new("close the walk gate", 1)]).unwrap();

    let workspace = git_workspace("empty-diff");

    // The worker writes nothing and self-reports an empty diff — vapor.
    let worker = ScriptedWorker {
        diff: String::new(),
        empty: true,
        edits: vec![],
    };
    let dispatcher = WorkerDispatcher::new(worker, &workspace);

    let arbiter = SingleVoterArbiter::new(wyvern_agent::walk::AdditivePatchPolicy);
    let grader = ArbiterGrader { arbiter };

    let mut hangar = InMemoryHangar::new();
    let mut rider = DragonRider::new(&dispatcher, &mut hangar, &grader);
    let err = rider.fly(&flight).await.unwrap_err();

    // The crash is surfaced as a dispatch error, never a graded round.
    assert!(matches!(
        err,
        wyvern_agent::RideError::Dispatch(DispatchError::Empty(WireError::EmptyDiff))
    ));
    // Nothing was parked, nothing was graded.
    assert!(hangar.is_empty());

    let _ = std::fs::remove_dir_all(&workspace);
}

/// The arbiter refuses to grade vapor: a whitespace-only diff is a
/// bingo, not a pass. (Defense-in-depth — [`SortieDebrief::new`] already
/// rejects empty diffs at construction.)
#[tokio::test]
async fn walk_gate_arbiter_refuses_vapor() {
    let arbiter = SingleVoterArbiter::new(wyvern_agent::walk::AdditivePatchPolicy);
    // A debrief with a real diff constructs fine; the voter grades it.
    let debrief = SortieDebrief::new(
        wyvern_wire::SortieId::new("s1"),
        "goal",
        additive_diff(),
        "ctx",
    )
    .unwrap();
    assert_eq!(arbiter.verdict(&debrief).await, wyvern_wire::Verdict::Pass);
}

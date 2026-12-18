// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! Findings-2 proof: the real [`StdioAcpClient`] transport is exercised
//! over a real stdio pipe against a **scripted stdio worker** — the
//! `wyvern-scripted-worker` binary, a deterministic JSON-RPC 2.0 peer
//! that speaks the same ACP handshake the `newt worker` server does
//! (`initialize` → `new_session` → `prompt`).
//!
//! This closes the gap the walk-gate review flagged: the in-process
//! fake proved the engine path, but nothing exercised the stdio wire
//! format the client actually writes and parses. These tests drive the
//! real client (spawn a real subprocess, newline-delimited JSON-RPC on
//! its stdio) with a deterministic script, so the transport is covered
//! without a `newt` binary or an inference backend.

use wyvern_agent::walk::StdioAcpClient;
use wyvern_dispatch::DispatchError;
use wyvern_wire::SortieRequest;

/// Locate the scripted-worker binary built alongside the tests.
///
/// The scripted worker is an example of the `wyvern-agent` package, which
/// lives at `<target>/debug/examples/scripted_worker`. The test executable
/// itself is not always directly under `target/debug` (CI runs it from
/// `target/debug/build/wyvern-agent/<hash>/out/`), so walk up from the
/// executable dir until an `examples/scripted_worker` sibling exists.
fn scripted_worker_bin() -> std::path::PathBuf {
    let test_exe = std::env::current_exe().expect("test binary path");
    let mut dir = test_exe.parent().expect("test binary dir");
    loop {
        let bin = dir.join(format!(
            "examples/scripted_worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        if bin.exists() {
            return bin;
        }
        dir = dir.parent().expect("walk up to filesystem root");
    }
}

#[tokio::test]
async fn stdio_acp_client_drives_a_scripted_stdio_worker() {
    let client = StdioAcpClient::new(scripted_worker_bin());
    let request = SortieRequest::new("add a scripted line", 0).unwrap();

    let reply = client
        .run_sortie_for_test(std::path::Path::new("/tmp"), &request)
        .await
        .expect("scripted worker should answer the full handshake");

    assert_eq!(reply.model_id, "scripted-model");
    assert!(reply.diff.contains("+scripted line"));
    assert!(!reply.empty_diff);
}

#[tokio::test]
async fn stdio_acp_client_reports_a_missing_worker_binary() {
    let client = StdioAcpClient::new("/nonexistent/wyvern-worker-binary");
    let request = SortieRequest::new("never flies", 0).unwrap();

    let err = client
        .run_sortie_for_test(std::path::Path::new("/tmp"), &request)
        .await
        .expect_err("spawning a missing binary must fail");

    assert!(
        matches!(err, DispatchError::WorkerFailed(_)),
        "expected WorkerFailed with the spawn diagnostic, got {err:?}"
    );
}

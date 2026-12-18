// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! A **scripted ACP stdio worker**: a deterministic JSON-RPC 2.0 peer
//! that speaks the Agent Client Protocol handshake over stdio —
//! `initialize` → `new_session` → `prompt` — without a model or an
//! inference backend.
//!
//! This exists solely for the wyvern-agent Walk-gate transport tests:
//! it lets `StdioAcpClient` be exercised over a real stdio pipe against
//! a real subprocess, proving the wire format the client writes and
//! parses. It is `publish = false` and never shipped as a worker.
//!
//! Protocol (newline-delimited JSON-RPC 2.0, one frame per line):
//!
//! - `initialize` → `{protocolVersion, capabilities}`
//! - `new_session` → `{session_id: "scripted-session"}`
//! - `set_session_model` → `{}`
//! - `prompt` → `{model_id, diff, empty_diff}` with a canned diff
//! - anything else → `{}`

use std::io::{BufRead, Write};

/// The canned diff the scripted worker returns for every prompt.
const SCRIPTED_DIFF: &str = "--- a/x\n+++ b/x\n@@\n+scripted line\n";

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let id = msg.get("id").cloned().unwrap_or(serde_json::Value::Null);
        let result = match msg.get("method").and_then(|m| m.as_str()) {
            Some("initialize") => serde_json::json!({
                "protocolVersion": 1,
                "capabilities": {}
            }),
            Some("new_session") => serde_json::json!({
                "session_id": "scripted-session"
            }),
            Some("prompt") => serde_json::json!({
                "model_id": "scripted-model",
                "diff": SCRIPTED_DIFF,
                "empty_diff": false
            }),
            _ => serde_json::json!({}),
        };
        let reply = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        });
        if writeln!(out, "{reply}").is_err() {
            break;
        }
        let _ = out.flush();
    }
}

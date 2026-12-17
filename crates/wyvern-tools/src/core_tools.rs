// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The core four (ADR-0003): `read`, `write`, `edit`, `exec`.
//!
//! Every path-taking tool resolves through the [`Sandbox`] *before any
//! I/O*; `exec` takes an argv (never a shell-interpolated string) and
//! runs confined to the sandbox root with a timeout.

use std::process::Command;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::{Sandbox, Tool, ToolError, ToolResult};

/// Default read cap: 256 KiB. Bounded so a stray huge file cannot flood
/// the context window.
const DEFAULT_MAX_BYTES: u64 = 256 * 1024;

/// Default `exec` timeout: 30 s.
const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// Hard ceiling on `exec` timeouts: 5 minutes.
const MAX_TIMEOUT_MS: u64 = 300_000;

/// Poll interval while waiting on an `exec` child (std-only scaffold;
/// a real async wait rides tokio once the daemon needs it).
const EXEC_POLL: Duration = Duration::from_millis(20);

/// Pull a required string argument out of the invoke payload.
fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::BadArgs(format!("missing or non-string '{key}'")))
}

/// Pull an optional integer argument, applying a default.
fn opt_u64(args: &Value, key: &str, default: u64) -> Result<u64, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| ToolError::BadArgs(format!("'{key}' must be an integer"))),
    }
}

/// `read` — read a bounded text file inside the sandbox.
pub struct ReadTool {
    sandbox: Sandbox,
}

impl ReadTool {
    /// Mount a read tool confined to `sandbox`.
    pub fn new(sandbox: Sandbox) -> Self {
        ReadTool { sandbox }
    }
}

#[async_trait]
impl Tool for ReadTool {
    fn name(&self) -> &str {
        "read"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File to read, relative to the sandbox root."},
                "max_bytes": {"type": "integer", "description": "Byte cap (default 262144)."}
            },
            "required": ["path"]
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let path = require_str(&args, "path")?.to_string();
        let max_bytes = opt_u64(&args, "max_bytes", DEFAULT_MAX_BYTES)?;
        let resolved = self.sandbox.resolve(&path)?;
        let bytes = std::fs::read(&resolved).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ToolError::NotFound(path.clone()),
            _ => ToolError::Io(format!("{path}: {e}")),
        })?;
        if bytes.len() as u64 > max_bytes {
            return Err(ToolError::Io(format!(
                "{path}: file is {} bytes, exceeds the {max_bytes} byte cap",
                bytes.len()
            )));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| ToolError::Io(format!("{path}: not valid utf-8")))?;
        Ok(ToolResult::ok(text))
    }
}

/// `write` — write (or overwrite) a whole file inside the sandbox.
pub struct WriteTool {
    sandbox: Sandbox,
}

impl WriteTool {
    /// Mount a write tool confined to `sandbox`.
    pub fn new(sandbox: Sandbox) -> Self {
        WriteTool { sandbox }
    }
}

#[async_trait]
impl Tool for WriteTool {
    fn name(&self) -> &str {
        "write"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File to write, relative to the sandbox root; parents are created."},
                "content": {"type": "string", "description": "Full file contents."}
            },
            "required": ["path", "content"]
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let path = require_str(&args, "path")?.to_string();
        let content = require_str(&args, "content")?;
        let resolved = self.sandbox.resolve(&path)?;
        if let Some(parent) = resolved.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ToolError::Io(format!("{}: {e}", parent.display())))?;
        }
        std::fs::write(&resolved, content)
            .map_err(|e| ToolError::Io(format!("{path}: {e}")))?;
        Ok(ToolResult::ok(format!(
            "wrote {} bytes to {path}",
            content.len()
        )))
    }
}

/// `edit` — replace exactly one occurrence of an exact string in a
/// file inside the sandbox.
pub struct EditTool {
    sandbox: Sandbox,
}

impl EditTool {
    /// Mount an edit tool confined to `sandbox`.
    pub fn new(sandbox: Sandbox) -> Self {
        EditTool { sandbox }
    }
}

/// Count non-overlapping occurrences of `needle` in `haystack`.
fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut count = 0;
    let mut start = 0;
    while let Some(idx) = haystack[start..].find(needle) {
        count += 1;
        start += idx + needle.len();
    }
    count
}

#[async_trait]
impl Tool for EditTool {
    fn name(&self) -> &str {
        "edit"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Existing file to edit, relative to the sandbox root."},
                "old_string": {"type": "string", "description": "Exact text to replace; must occur exactly once."},
                "new_string": {"type": "string", "description": "Replacement text."}
            },
            "required": ["path", "old_string", "new_string"]
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let path = require_str(&args, "path")?.to_string();
        let old = require_str(&args, "old_string")?.to_string();
        let new = require_str(&args, "new_string")?;
        if old.is_empty() {
            return Err(ToolError::BadArgs(
                "'old_string' must be non-empty".into(),
            ));
        }
        let resolved = self.sandbox.resolve(&path)?;
        let current = std::fs::read_to_string(&resolved)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => ToolError::NotFound(path.clone()),
                _ => ToolError::Io(format!("{path}: {e}")),
            })?;
        let hits = count_occurrences(&current, &old);
        if hits != 1 {
            return Err(ToolError::BadArgs(format!(
                "'old_string' occurs {hits} times in {path}; it must occur exactly once"
            )));
        }
        let updated = current.replacen(&old, new, 1);
        std::fs::write(&resolved, updated)
            .map_err(|e| ToolError::Io(format!("{path}: {e}")))?;
        Ok(ToolResult::ok(format!(
            "edited {path}: replaced 1 occurrence"
        )))
    }
}

/// `exec` — run a command (argv, never shell-interpolated) confined to
/// the sandbox root, with a timeout.
pub struct ExecTool {
    sandbox: Sandbox,
}

impl ExecTool {
    /// Mount an exec tool confined to `sandbox`.
    pub fn new(sandbox: Sandbox) -> Self {
        ExecTool { sandbox }
    }
}

#[async_trait]
impl Tool for ExecTool {
    fn name(&self) -> &str {
        "exec"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "argv": {"type": "array", "items": {"type": "string"}, "description": "Command and arguments (no shell interpolation)."},
                "cwd": {"type": "string", "description": "Working directory inside the sandbox (default: the sandbox root)."},
                "timeout_ms": {"type": "integer", "description": "Timeout in milliseconds (default 30000, max 300000)."}
            },
            "required": ["argv"]
        })
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let argv = args
            .get("argv")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ToolError::BadArgs("missing or non-array 'argv'".into()))?;
        let program = argv
            .first()
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::BadArgs("'argv' must not be empty".to_string()))?;
        let mut cmd = Command::new(program);
        for arg in &argv[1..] {
            let s = arg
                .as_str()
                .ok_or_else(|| ToolError::BadArgs("'argv' entries must be strings".into()))?;
            cmd.arg(s);
        }

        let cwd = match args.get("cwd") {
            None | Some(Value::Null) => None,
            Some(v) => Some(self.sandbox.resolve(v.as_str().ok_or_else(|| {
                ToolError::BadArgs("'cwd' must be a string".into())
            })?)?),
        };
        cmd.current_dir(cwd.as_deref().unwrap_or_else(|| self.sandbox.root()));

        let timeout_ms = opt_u64(&args, "timeout_ms", DEFAULT_TIMEOUT_MS)?;
        if timeout_ms > MAX_TIMEOUT_MS {
            return Err(ToolError::BadArgs(format!(
                "'timeout_ms' exceeds the {MAX_TIMEOUT_MS} ms ceiling"
            )));
        }

        let mut child = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| ToolError::Io(format!("spawn failed: {e}")))?;

        // std-only poll-wait (the daemon later rides tokio's native
        // process supervision). The deadline bounds every exec.
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| ToolError::Io(format!("wait failed: {e}")))?
            {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ToolError::Io(format!(
                    "command timed out after {timeout_ms} ms"
                )));
            }
            std::thread::sleep(EXEC_POLL);
        };

        let mut out = String::new();
        use std::io::Read;
        if let Some(mut stdout) = child.stdout.take() {
            let mut buf = Vec::new();
            stdout
                .read_to_end(&mut buf)
                .map_err(|e| ToolError::Io(format!("read stdout: {e}")))?;
            out.push_str(&String::from_utf8_lossy(&buf));
        }
        if let Some(mut stderr) = child.stderr.take() {
            let mut buf = Vec::new();
            stderr
                .read_to_end(&mut buf)
                .map_err(|e| ToolError::Io(format!("read stderr: {e}")))?;
            if !buf.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str("[stderr]\n");
                out.push_str(&String::from_utf8_lossy(&buf));
            }
        }
        if !status.success() {
            out.insert_str(0, &format!("exit status: {status}\n"));
        }
        Ok(ToolResult::ok(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::temp_sandbox;
    use std::path::Path;

    fn args(v: Value) -> Value {
        v
    }

    #[tokio::test]
    async fn read_returns_file_contents() {
        let sb = temp_sandbox("read-ok");
        std::fs::write(sb.root().join("a.txt"), "hello").unwrap();
        let tool = ReadTool::new(sb.clone());
        let result = tool
            .invoke(args(json!({"path": "a.txt"})))
            .await
            .expect("read should succeed");
        assert_eq!(result.output, "hello");
    }

    #[tokio::test]
    async fn read_missing_file_is_not_found() {
        let sb = temp_sandbox("read-missing");
        let tool = ReadTool::new(sb);
        let err = tool
            .invoke(args(json!({"path": "ghost.txt"})))
            .await
            .expect_err("missing file must fail");
        assert_eq!(err, ToolError::NotFound("ghost.txt".into()));
    }

    #[tokio::test]
    async fn read_escape_is_rejected_before_io() {
        let sb = temp_sandbox("read-escape");
        let tool = ReadTool::new(sb);
        let err = tool
            .invoke(args(json!({"path": "../outside.txt"})))
            .await
            .expect_err("escape must fail");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[tokio::test]
    async fn read_enforces_byte_cap() {
        let sb = temp_sandbox("read-cap");
        std::fs::write(sb.root().join("big.txt"), "x".repeat(100)).unwrap();
        let tool = ReadTool::new(sb);
        let err = tool
            .invoke(args(json!({"path": "big.txt", "max_bytes": 10})))
            .await
            .expect_err("oversize file must fail");
        assert!(matches!(err, ToolError::Io(_)));
    }

    #[tokio::test]
    async fn write_creates_parents_and_reports_bytes() {
        let sb = temp_sandbox("write-ok");
        let tool = WriteTool::new(sb.clone());
        let result = tool
            .invoke(args(json!({"path": "deep/dir/f.txt", "content": "payload"})))
            .await
            .expect("write should succeed");
        assert!(result.output.contains("7 bytes"));
        assert_eq!(
            std::fs::read_to_string(sb.root().join("deep/dir/f.txt")).unwrap(),
            "payload"
        );
    }

    #[tokio::test]
    async fn write_escape_is_rejected() {
        let sb = temp_sandbox("write-escape");
        let tool = WriteTool::new(sb);
        let err = tool
            .invoke(args(json!({"path": "/tmp/evil.txt", "content": "x"})))
            .await
            .expect_err("absolute escape must fail");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[tokio::test]
    async fn edit_replaces_single_occurrence() {
        let sb = temp_sandbox("edit-ok");
        std::fs::write(sb.root().join("f.txt"), "alpha beta gamma").unwrap();
        let tool = EditTool::new(sb.clone());
        let result = tool
            .invoke(args(json!({
                "path": "f.txt",
                "old_string": "beta",
                "new_string": "BETA"
            })))
            .await
            .expect("edit should succeed");
        assert!(result.output.contains("replaced 1 occurrence"));
        assert_eq!(
            std::fs::read_to_string(sb.root().join("f.txt")).unwrap(),
            "alpha BETA gamma"
        );
    }

    #[tokio::test]
    async fn edit_rejects_ambiguous_match() {
        let sb = temp_sandbox("edit-ambiguous");
        std::fs::write(sb.root().join("f.txt"), "ha ha").unwrap();
        let tool = EditTool::new(sb.clone());
        let err = tool
            .invoke(args(json!({
                "path": "f.txt",
                "old_string": "ha",
                "new_string": "HA"
            })))
            .await
            .expect_err("two occurrences must fail");
        assert!(matches!(err, ToolError::BadArgs(_)));
        // File untouched.
        assert_eq!(
            std::fs::read_to_string(sb.root().join("f.txt")).unwrap(),
            "ha ha"
        );
    }

    #[tokio::test]
    async fn edit_missing_file_is_not_found() {
        let sb = temp_sandbox("edit-missing");
        let tool = EditTool::new(sb);
        let err = tool
            .invoke(args(json!({
                "path": "ghost.txt",
                "old_string": "a",
                "new_string": "b"
            })))
            .await
            .expect_err("missing file must fail");
        assert_eq!(err, ToolError::NotFound("ghost.txt".into()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exec_runs_argv_without_shell() {
        let sb = temp_sandbox("exec-ok");
        let tool = ExecTool::new(sb);
        // `echo` receives its argument as one argv entry; a shell would
        // have split it, but we never invoke a shell.
        let result = tool
            .invoke(args(json!({"argv": ["/bin/echo", "hello world"] })))
            .await
            .expect("exec should succeed");
        assert_eq!(result.output.trim(), "hello world");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exec_reports_nonzero_exit() {
        let sb = temp_sandbox("exec-exit");
        let tool = ExecTool::new(sb);
        let result = tool
            .invoke(args(json!({"argv": ["/bin/sh", "-c", "exit 3"] })))
            .await
            .expect("nonzero exit is a result, not a tool error");
        assert!(result.output.starts_with("exit status: "));
        assert!(result.output.contains('3'));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exec_runs_with_sandbox_as_cwd() {
        let sb = temp_sandbox("exec-cwd");
        let tool = ExecTool::new(sb.clone());
        let result = tool
            .invoke(args(json!({"argv": ["/bin/pwd"] })))
            .await
            .expect("exec should succeed");
        // Canonicalize: on macOS the temp dir resolves through the
        // /var -> /private/var symlink, and `pwd` reports the physical
        // path.
        let canonical = |p: &Path| {
            std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
        };
        assert_eq!(
            Path::new(result.output.trim()),
            canonical(sb.root()).as_path()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exec_times_out() {
        let sb = temp_sandbox("exec-timeout");
        let tool = ExecTool::new(sb);
        let err = tool
            .invoke(args(json!({"argv": ["/bin/sleep", "30"], "timeout_ms": 200 })))
            .await
            .expect_err("timeout must fail");
        match err {
            ToolError::Io(msg) => assert!(msg.contains("timed out"), "{msg}"),
            other => panic!("expected Io timeout, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn exec_rejects_empty_argv() {
        let sb = temp_sandbox("exec-empty");
        let tool = ExecTool::new(sb);
        let err = tool
            .invoke(args(json!({"argv": [] })))
            .await
            .expect_err("empty argv must fail");
        assert!(matches!(err, ToolError::BadArgs(_)));
    }

    #[tokio::test]
    async fn exec_rejects_oversized_timeout() {
        let sb = temp_sandbox("exec-timeout-cap");
        let tool = ExecTool::new(sb);
        let err = tool
            .invoke(args(json!({"argv": ["/bin/true"], "timeout_ms": 999_999 })))
            .await
            .expect_err("oversized timeout must fail");
        assert!(matches!(err, ToolError::BadArgs(_)));
    }

    #[test]
    fn occurrence_count_is_non_overlapping() {
        assert_eq!(count_occurrences("aaa", "aa"), 1);
        assert_eq!(count_occurrences("abcabc", "abc"), 2);
        assert_eq!(count_occurrences("xyz", ""), 0);
    }
}
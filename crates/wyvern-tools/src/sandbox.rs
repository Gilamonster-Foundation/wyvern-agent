// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The confinement root every core tool checks against (ADR-0003).
//!
//! A [`Sandbox`] is a directory plus one rule: every path argument a
//! tool receives is resolved against the root and **must stay under
//! it**, checked lexically *before any I/O happens*. Absolute paths and
//! `..` traversal that escape the root are rejected with
//! [`ToolError::OutsideSandbox`](crate::ToolError::OutsideSandbox).
//!
//! ## The bridle seam
//!
//! When `agent-bridle` lands, these checks map onto `Caveats` (a
//! filesystem caveat naming the root, an argv policy, a timeout). The
//! `Sandbox` is the std-only stand-in that keeps the scaffold lean; the
//! enforcement points stay exactly here so the swap is local.
//!
//! ## Known limitation
//!
//! Resolution is *lexical* (`.`/`..` components are normalized without
//! touching the filesystem). Symlink escapes are therefore not yet
//! closed; a canonicalizing resolver is a future hardening step, and a
//! bridle caveat is the natural home for it.

use std::path::{Component, Path, PathBuf};

use crate::ToolError;

/// A directory root that confines every core tool's paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// Build a sandbox rooted at `root` (normalized lexically).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Sandbox {
            root: normalize(&root.into()),
        }
    }

    /// The sandbox root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a caller-supplied path against the root, rejecting any
    /// escape.
    ///
    /// Relative paths join onto the root; absolute paths are accepted
    /// only if they resolve under the root. Traversal (`..`) that would
    /// leave the root — or any other escape — fails with
    /// [`ToolError::OutsideSandbox`] *before any I/O*.
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ToolError> {
        if path.trim().is_empty() {
            return Err(ToolError::BadArgs("empty path".into()));
        }
        let candidate = Path::new(path);
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.root.join(candidate)
        };
        let resolved = normalize(&joined);
        if resolved.starts_with(&self.root) {
            Ok(resolved)
        } else {
            Err(ToolError::OutsideSandbox(path.to_string()))
        }
    }
}

/// Lexically normalize a path: drop `.` components, apply `..`
/// against the accumulated prefix, never touch the filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn temp_sandbox(tag: &str) -> Sandbox {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "wyvern-tools-{}-{}-{}",
        tag,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("create temp sandbox");
    Sandbox::new(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_join_onto_the_root() {
        let sb = temp_sandbox("resolve-rel");
        let resolved = sb.resolve("src/lib.rs").expect("inside root");
        assert!(resolved.starts_with(sb.root()));
        assert!(resolved.ends_with("src/lib.rs"));
    }

    #[test]
    fn dot_segments_collapse() {
        let sb = temp_sandbox("resolve-dot");
        let resolved = sb.resolve("./a/./b").expect("inside root");
        assert!(resolved.ends_with("a/b"));
    }

    #[test]
    fn traversal_inside_root_is_allowed() {
        let sb = temp_sandbox("resolve-inside-dotdot");
        let resolved = sb.resolve("a/../b").expect("stays inside root");
        assert!(resolved.ends_with("b"));
    }

    #[test]
    fn traversal_escaping_root_is_rejected() {
        let sb = temp_sandbox("resolve-escape");
        let err = sb
            .resolve("../../etc/passwd")
            .expect_err("escape must be rejected");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[test]
    fn absolute_paths_outside_root_are_rejected() {
        let sb = temp_sandbox("resolve-abs");
        let err = sb
            .resolve("/etc/passwd")
            .expect_err("absolute escape must be rejected");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[test]
    fn absolute_paths_under_root_are_allowed() {
        let sb = temp_sandbox("resolve-abs-inside");
        let inside = sb.root().join("x.txt");
        let resolved = sb
            .resolve(inside.to_str().expect("utf-8 temp path"))
            .expect("under root");
        assert_eq!(resolved, inside);
    }

    #[test]
    fn empty_path_is_bad_args() {
        let sb = temp_sandbox("resolve-empty");
        let err = sb.resolve("   ").expect_err("blank path rejected");
        assert!(matches!(err, ToolError::BadArgs(_)));
    }
}